"""Open Cascade backend for FieldForge's experimental STEP export."""

import json
import os
from pathlib import Path
import sys
import tempfile

try:
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Common, BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
    from OCP.BRepBuilderAPI import BRepBuilderAPI_Transform
    from OCP.BRepCheck import BRepCheck_Analyzer
    from OCP.BRepPrimAPI import (
        BRepPrimAPI_MakeBox,
        BRepPrimAPI_MakeCylinder,
        BRepPrimAPI_MakeSphere,
    )
    from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt, gp_Quaternion, gp_Trsf, gp_Vec
    from OCP.IFSelect import IFSelect_RetDone
    from OCP.Interface import Interface_Static
    from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
    from OCP.TopAbs import TopAbs_SOLID
    from OCP.TopExp import TopExp_Explorer
except ImportError as error:
    sys.exit(f"Could not import OCP ({error}). Install cadquery-ocp-novtk in the selected Python environment.")


def primitive_shape(primitive, scale):
    kind = primitive["kind"]
    if kind == "sphere":
        return BRepPrimAPI_MakeSphere(primitive["radius"] * scale).Shape()
    if kind == "cuboid":
        x, y, z = (dimension * scale for dimension in primitive["dimensions"])
        return BRepPrimAPI_MakeBox(gp_Pnt(-x / 2, -y / 2, -z / 2), x, y, z).Shape()
    if kind == "cylinder":
        height = primitive["height"] * scale
        axis = gp_Ax2(gp_Pnt(0, -height / 2, 0), gp_Dir(0, 1, 0))
        return BRepPrimAPI_MakeCylinder(axis, primitive["radius"] * scale, height).Shape()
    raise ValueError(f"Unknown primitive {kind!r}")


def combine(left, right, operation, node_name):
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
    if not boolean.IsDone() or boolean.Shape().IsNull():
        raise ValueError(f"{operation} failed at node {node_name!r}")
    result = boolean.Shape()
    return result if TopExp_Explorer(result, TopAbs_SOLID).More() else None


def build_shape(node, scale):
    operands = (build_shape(child, scale) for child in node["children"])
    primitive = node["primitive"]
    result = primitive_shape(primitive, scale) if primitive else next(operands)
    for operand in operands:
        result = combine(result, operand, node["operation"], node["name"])
    if result is None:
        return None

    transform = gp_Trsf()
    transform.SetRotation(gp_Quaternion(*node["rotation_xyzw"]))
    transform.SetTranslationPart(gp_Vec(*(value * scale for value in node["translation"])))
    return BRepBuilderAPI_Transform(result, transform, True).Shape()


def write_step(scene, destination):
    shape = build_shape(scene["root"], scene["millimetres_per_unit"])
    if shape is None:
        raise ValueError("The scene evaluates to an empty solid")
    if not BRepCheck_Analyzer(shape).IsValid():
        raise ValueError("Open Cascade produced an invalid solid")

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
        os.replace(temporary, destination)


if __name__ == "__main__":
    try:
        write_step(json.load(sys.stdin.buffer), Path(sys.argv[1]).resolve())
    except Exception as error:
        sys.exit(str(error))
