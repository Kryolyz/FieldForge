"""Analytic STEP AP242 backend. The input is the operation graph, never a mesh."""

import json
from math import isclose, isfinite, sqrt
import os
from pathlib import Path
import sys
import tempfile

try:
    from OCP.BRep import BRep_Builder, BRep_Tool
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Common, BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
    from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.BRepGProp import BRepGProp
    from OCP.BRepPrimAPI import (
        BRepPrimAPI_MakeBox,
        BRepPrimAPI_MakeCylinder,
        BRepPrimAPI_MakeSphere,
        BRepPrimAPI_MakeWedge,
    )
    from OCP.GProp import GProp_GProps
    from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt, gp_Quaternion, gp_Trsf, gp_Vec
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.Interface import Interface_Static
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Reader, STEPControl_Writer
    from OCP.TopAbs import TopAbs_SHELL, TopAbs_SOLID
    from OCP.TopExp import TopExp_Explorer
    from OCP.TopoDS import TopoDS_Compound
except ImportError as error:
    sys.exit(f"Could not import OCP ({error}). Install cadquery-ocp-novtk in the selected Python environment.")

# Millimetres, ten times the kernel's usual linear confusion tolerance.
MIN_DIMENSION_MM = 1e-6


def finite_number(value, label):
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not isfinite(value):
        raise ValueError(f"{label} must be a finite number")
    return float(value)


def scaled_dimension(value, scale, label):
    result = finite_number(value, label) * scale
    if not isfinite(result) or result <= MIN_DIMENSION_MM:
        raise ValueError(f"{label} must be finite and greater than {MIN_DIMENSION_MM} mm after unit conversion")
    return result


def primitive_shape(primitive, scale):
    kind = primitive["kind"]
    if kind == "curved_spheres":
        return build_curved_spheres(primitive)
    if kind == "curved_boss":
        return build_curved_boss(primitive)
    if kind == "curved_rounded_hole":
        return build_rounded_hole(primitive)
    if kind == "sphere":
        return BRepPrimAPI_MakeSphere(scaled_dimension(primitive["radius"], scale, "radius")).Shape()
    if kind in ("cuboid", "wedge"):
        if len(primitive["dimensions"]) != 3:
            raise ValueError("Expected width, height, and depth")
        x, y, z = (scaled_dimension(dimension, scale, "dimension") for dimension in primitive["dimensions"])
        origin = gp_Pnt(-x / 2, -y / 2, -z / 2)
        if kind == "cuboid":
            return BRepPrimAPI_MakeBox(origin, x, y, z).Shape()
        # At the bottom the wedge spans the complete XZ rectangle. At the top
        # it collapses to the +Z edge: local y <= (height / depth) * z.
        axes = gp_Ax2(origin, gp_Dir(0, 0, 1), gp_Dir(1, 0, 0))
        return BRepPrimAPI_MakeWedge(axes, x, y, z, 0.0, z, x, z).Shape()
    if kind == "pyramid":
        width = scaled_dimension(primitive["base_width"], scale, "base width")
        height = scaled_dimension(primitive["height"], scale, "height")
        # Square base centered at Y=0, apex at (0,height,0), matching the field.
        axes = gp_Ax2(gp_Pnt(-width / 2, 0, -width / 2), gp_Dir(0, 0, 1), gp_Dir(1, 0, 0))
        half = width / 2
        return BRepPrimAPI_MakeWedge(axes, width, height, width, half, half, half, half).Shape()
    if kind == "cylinder":
        height = scaled_dimension(primitive["height"], scale, "height")
        radius = scaled_dimension(primitive["radius"], scale, "radius")
        axis = gp_Ax2(gp_Pnt(0, -height / 2, 0), gp_Dir(0, 1, 0))
        return BRepPrimAPI_MakeCylinder(axis, radius, height).Shape()
    raise ValueError(f"Unsupported analytic STEP primitive {kind!r}")


def subshapes(shape, kind):
    explorer = TopExp_Explorer(shape, kind)
    while explorer.More():
        yield explorer.Current()
        explorer.Next()


def volume(shape):
    properties = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, properties)
    return properties.Mass()


def validate_solid(shape, context):
    if shape is None or shape.IsNull():
        raise ValueError(f"{context}: empty solid")
    if not BRepCheck_Analyzer(shape).IsValid():
        raise ValueError(f"{context}: invalid CAD topology")
    solids = list(subshapes(shape, TopAbs_SOLID))
    if not solids:
        raise ValueError(f"{context}: no volumetric solids")
    for solid in solids:
        for shell in subshapes(solid, TopAbs_SHELL):
            if not BRep_Tool.IsClosed_s(shell):
                raise ValueError(f"{context}: open shell")
        mass = volume(solid)
        if not isfinite(mass) or mass <= 0:
            raise ValueError(f"{context}: solid has invalid volume or orientation")
    return len(solids), volume(shape)


def regularized_result(shape):
    """Solid Booleans discard zero-volume contacts (isolated faces/edges)."""
    if shape.IsNull():
        return None
    solids = list(subshapes(shape, TopAbs_SOLID))
    if not solids:
        return None
    if len(solids) == 1:
        return solids[0]
    builder = BRep_Builder()
    compound = TopoDS_Compound()
    builder.MakeCompound(compound)
    for solid in solids:
        builder.Add(compound, solid)
    return compound


def combine(left, right, operation, node_name):
    if operation not in ("union", "difference", "intersection", "xor"):
        raise ValueError(f"node {node_name!r}: unsupported analytic STEP operation {operation!r}")
    if left is None:
        return right if operation in ("union", "xor") else None
    if right is None:
        return None if operation == "intersection" else left
    if operation == "xor":
        return combine(
            combine(left, right, "difference", node_name),
            combine(right, left, "difference", node_name),
            "union",
            node_name,
        )
    boolean = {
        "union": BRepAlgoAPI_Fuse,
        "intersection": BRepAlgoAPI_Common,
        "difference": BRepAlgoAPI_Cut,
    }[operation](left, right)
    if not boolean.IsDone():
        raise ValueError(f"node {node_name!r}: {operation} failed")
    # Merge redundant coplanar faces/collinear edges while keeping analytic
    # surfaces. Never approximate a curved face with a triangular patch.
    boolean.SimplifyResult(True, True)
    result = regularized_result(boolean.Shape())
    if result is None and operation == "union":
        raise ValueError(f"node {node_name!r}: CAD union produced no solids; this contact configuration is unsupported")
    if result is not None:
        validate_solid(result, f"node {node_name!r}, {operation}")
    return result


def build_shape(node, scale):
    operands = (build_shape(child, scale) for child in node["children"])
    primitive = node["primitive"]
    if primitive:
        try:
            result = primitive_shape(primitive, scale)
            if primitive['kind']=='curved_spheres': validate_curved_readback(result,primitive)
            elif primitive['kind']=='curved_boss': validate_boss_readback(result,primitive)
            elif primitive['kind']=='curved_rounded_hole': validate_rounded_hole_readback(result,primitive)
            validate_solid(result, "primitive")
        except Exception as error:
            raise ValueError(f"node {node['name']!r}: {error}") from error
    else:
        result = next(operands, None)
    for operand in operands:
        result = combine(result, operand, node["operation"], node["name"])
    if result is None:
        return None

    translation = node["translation"]
    rotation = node["rotation_xyzw"]
    if len(translation) != 3 or len(rotation) != 4:
        raise ValueError(f"node {node['name']!r}: invalid transform dimensions")
    translation = [finite_number(v, "translation") * scale for v in translation]
    rotation = [finite_number(v, "rotation") for v in rotation]
    length = sqrt(sum(v * v for v in rotation))
    if not all(isfinite(v) for v in translation) or not isfinite(length) or length == 0:
        raise ValueError(f"node {node['name']!r}: invalid rigid transform")
    transform = gp_Trsf()
    transform.SetRotation(gp_Quaternion(*(v / length for v in rotation)))
    transform.SetTranslationPart(gp_Vec(*translation))
    result = BRepBuilderAPI_Transform(result, transform, True).Shape()
    validate_solid(result, f"node {node['name']!r}")
    return result


def write_step(scene, destination):
    scale = finite_number(scene["millimetres_per_unit"], "Millimetres per scene unit")
    if scale <= 0:
        raise ValueError("Millimetres per scene unit must be positive")
    shape = build_shape(scene["root"], scale)
    if shape is None:
        raise ValueError("The scene evaluates to an empty solid")
    expected_count, expected_volume = validate_solid(shape, "Export")

    writer = STEPControl_Writer()
    for key, value in (("write.step.schema", "AP242DIS"), ("write.step.unit", "MM")):
        if not Interface_Static.SetCVal_s(key, value):
            raise ValueError(f"Open Cascade rejected {key}={value}")
    writer.Model(True)
    if writer.Transfer(shape, STEPControl_AsIs) != IFSelect_RetDone:
        raise ValueError("Could not transfer the solid to the STEP model")

    with tempfile.TemporaryDirectory(dir=destination.parent) as directory:
        temporary = Path(directory) / "export.step"
        if writer.Write(str(temporary)) != IFSelect_RetDone:
            raise ValueError("Could not write the STEP model")
        reader = STEPControl_Reader()
        if reader.ReadFile(str(temporary)) != IFSelect_RetDone or reader.TransferRoots() == 0:
            raise ValueError("Could not read the generated STEP file back")
        actual_count, actual_volume = validate_solid(reader.OneShape(), "STEP read-back")
        if actual_count != expected_count or not isclose(actual_volume, expected_volume, rel_tol=1e-7, abs_tol=1e-18):
            raise ValueError("STEP read-back changed the solid count or volume")
        primitive = scene["root"]["primitive"]
        report = None
        if 'composition' in scene:
            report=validate_composed_readback(reader.OneShape(),scene)
        elif primitive and primitive["kind"] == "curved_spheres":
            report = validate_curved_readback(reader.OneShape(), primitive)
        elif primitive and primitive["kind"] == "curved_boss":
            report = validate_boss_readback(reader.OneShape(), primitive)
        elif primitive and primitive["kind"] == "curved_rounded_hole":
            report = validate_rounded_hole_readback(reader.OneShape(), primitive)
        if report is not None:
            report["model_name"] = scene["root"]["name"]
        # A failed construction, write, or read-back leaves the destination intact.
        os.replace(temporary, destination)
        return report


if __name__ == "__main__":
    try:
        report = write_step(json.load(sys.stdin), Path(sys.argv[1]).resolve())
        if report is not None:
            print("FIELDFORGE_STEP_REPORT=" + json.dumps(report))
    except Exception as error:
        sys.exit(str(error))
