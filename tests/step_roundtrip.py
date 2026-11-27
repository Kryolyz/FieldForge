"""Run with Python from the environment that provides cadquery-ocp-novtk."""

from math import cos, isclose, sin, pi, sqrt
import os
import json
from itertools import product
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from OCP.Bnd import Bnd_Box
from OCP.BRepAdaptor import BRepAdaptor_Surface, BRepAdaptor_Curve
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GeomAbs import GeomAbs_Cylinder, GeomAbs_Plane, GeomAbs_Sphere, GeomAbs_Circle
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE, TopAbs_EDGE, TopAbs_SOLID, TopAbs_IN, TopAbs_OUT
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.gp import gp_Pnt
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS


def check_demo(path):
    data = path.read_bytes()
    assert b"AP242_MANAGED_MODEL_BASED" in data
    assert b"SI_UNIT(.MILLI.,.METRE.)" in data
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone
    assert reader.TransferRoots() == 1
    shape = reader.OneShape()
    assert BRepCheck_Analyzer(shape).IsValid()
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    assert solids.More()
    solids.Next()
    assert not solids.More()

    bounds = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, bounds, False, False)
    coordinates = bounds.Get()
    dimensions = tuple(coordinates[i + 3] - coordinates[i] for i in range(3))
    assert all(isclose(length, 20.0, abs_tol=1e-5) for length in dimensions), dimensions

    cylinders = []
    faces = TopExp_Explorer(shape, TopAbs_FACE)
    while faces.More():
        surface = BRepAdaptor_Surface(TopoDS.Face_s(faces.Current()))
        if surface.GetType() == GeomAbs_Cylinder:
            cylinders.append(surface.Cylinder())
        faces.Next()
    assert cylinders, "Expected at least one analytic cylindrical face"
    for cylinder in cylinders:
        direction = cylinder.Axis().Direction()
        assert isclose(cylinder.Radius(), 10.0, abs_tol=1e-6)
        assert isclose(abs(direction.Y()), cos(0.35), abs_tol=1e-6)
        assert isclose(abs(direction.Z()), sin(0.35), abs_tol=1e-6)

    volume = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, volume)
    assert isclose(volume.Mass(), 3769.664, abs_tol=0.01), volume.Mass()




_next_id = 0


def node(kind="None", size=(1, 1, 1), position=(0, 0, 0), rotation=(0, 0, 0, 1),
         operation="Union", children=(), radius=1, height=2, blend=0.5):
    global _next_id
    _next_id += 1
    return {
        "id": _next_id, "name": f"{kind} {_next_id}", "primitive_type": kind,
        "children": list(children), "collapsed": False,
        "transform": [list(position), list(rotation)],
        "dimensions": {"size": list(size), "sphere_radius": radius,
                       "cylinder_radius": radius, "cylinder_height": height},
        "operation": operation, "blend_radius": blend,
    }


def document(root, scale=1, relations=()):
    return {"version": 1, "tree": {"root": root}, "relations": list(relations),
            "grid": {"enabled": True, "automatic": True, "step": 0.5},
            "millimetres_per_unit": scale}


def import_step(path):
    data = path.read_bytes()
    assert b"AP242_MANAGED_MODEL_BASED" in data
    assert b"SI_UNIT(.MILLI.,.METRE.)" in data
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(path)) == IFSelect_RetDone
    assert reader.TransferRoots() > 0
    shape = reader.OneShape()
    assert BRepCheck_Analyzer(shape).IsValid()
    return shape


def count(shape, kind):
    explorer = TopExp_Explorer(shape, kind)
    result = 0
    while explorer.More():
        result += 1
        explorer.Next()
    return result


def shape_volume(shape):
    properties = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, properties)
    return properties.Mass()


def shape_bounds(shape):
    bounds = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, bounds, False, False)
    return bounds.Get()


def assert_volume(shape, expected):
    actual = shape_volume(shape)
    assert isclose(actual, expected, rel_tol=2e-7, abs_tol=1e-10), (actual, expected)


def assert_bounds(shape, expected):
    actual = shape_bounds(shape)
    assert all(isclose(a, b, rel_tol=1e-6, abs_tol=1e-6) for a, b in zip(actual, expected)), (actual, expected)


def surfaces(shape):
    faces = TopExp_Explorer(shape, TopAbs_FACE)
    result = []
    while faces.More():
        result.append(BRepAdaptor_Surface(TopoDS.Face_s(faces.Current())))
        faces.Next()
    return result


def export_project(executable, folder, model, label, expected_error=None):
    project = folder / f"{label}.fforge.json"
    output = folder / f"{label}.step"
    project.write_text(json.dumps(model), encoding="utf-8")
    if expected_error:
        output.write_bytes(b"existing destination must survive")
    result = subprocess.run([str(executable), "--export-step", str(project), str(output)],
                            env={**os.environ, "FIELDFORGE_STEP_PYTHON": sys.executable},
                            capture_output=True, text=True, timeout=90)
    if expected_error:
        assert result.returncode != 0, (label, result.stdout)
        assert expected_error in result.stderr, (label, result.stderr)
        assert output.read_bytes() == b"existing destination must survive"
        return None
    assert result.returncode == 0, (label, result.stdout, result.stderr)
    return import_step(output)


def test_primitives(executable, folder):
    scale = 2.5
    cases = [
        (node("Sphere", radius=1.7), 4/3*pi*1.7**3, (-1.7,)*3+(1.7,)*3, GeomAbs_Sphere, 1),
        (node("Cylinder", radius=1.2, height=4), pi*1.2**2*4, (-1.2, -2, -1.2, 1.2, 2, 1.2), None, 3),
        (node("Cuboid", size=(2, 4, 6)), 48, (-1, -2, -3, 1, 2, 3), GeomAbs_Plane, 6),
        (node("Wedge", size=(2, 4, 6)), 24, (-1, -2, -3, 1, 2, 3), GeomAbs_Plane, 5),
        (node("Pyramid", size=(3, 5, 3)), 15, (-1.5, 0, -1.5, 1.5, 5, 1.5), GeomAbs_Plane, 5),
    ]
    for n, v, bounds, surface_type, face_count in cases:
        shape = export_project(executable, folder, document(n, scale), n["primitive_type"])
        assert count(shape, TopAbs_SOLID) == 1
        assert_volume(shape, v*scale**3)
        assert_bounds(shape, tuple(v*scale for v in bounds))
        faces = surfaces(shape)
        assert len(faces) == face_count
        if surface_type is not None:
            assert all(f.GetType() == surface_type for f in faces)
        else:
            cylinders = [f.Cylinder() for f in faces if f.GetType() == GeomAbs_Cylinder]
            assert len(cylinders) == 1 and isclose(cylinders[0].Radius(), 1.2*scale, abs_tol=1e-6)
            edges = TopExp_Explorer(shape, TopAbs_EDGE)
            circles = []
            while edges.More():
                curve = BRepAdaptor_Curve(TopoDS.Edge_s(edges.Current()))
                if curve.GetType() == GeomAbs_Circle:
                    circles.append(curve.Circle())
                edges.Next()
            assert circles and all(isclose(c.Radius(), 1.2*scale, abs_tol=1e-6) for c in circles)
        if n["primitive_type"] in ("Wedge", "Pyramid"):
            # Test the interior against the actual field equations, not just a
            # bounding box: a reversed slope would have identical box/volume.
            for x, y, z in product((-1.1, -0.4, 0.2, 0.9, 1.4), (-1.7, -0.3, 0.7, 2.1, 4.1), (-2.7, -0.6, 0.4, 1.2, 2.6)):
                if n["primitive_type"] == "Wedge":
                    field = max(abs(x)-1, abs(y)-2, abs(z)-3, (y-4/6*z)/sqrt(1+(4/6)**2))
                else:
                    slope = 5/1.5
                    field = max(-y, (y+slope*abs(x)-5)/sqrt(1+slope*slope), (y+slope*abs(z)-5)/sqrt(1+slope*slope))
                if abs(field) < 1e-5:
                    continue
                state = BRepClass3d_SolidClassifier(shape, gp_Pnt(x*scale, y*scale, z*scale), 1e-7).State()
                assert state == (TopAbs_IN if field < 0 else TopAbs_OUT), (n["primitive_type"], x, y, z, field, state)


def test_booleans(executable, folder):
    for operation, volume, solids in [("Union", 12, 1), ("Intersection", 4, 1), ("Difference", 4, 1), ("ExclusiveOr", 8, 2)]:
        root = node("Cuboid", size=(2, 2, 2), operation=operation,
                    children=[node("Cuboid", size=(2, 2, 2), position=(1, 0, 0))])
        shape = export_project(executable, folder, document(root), operation)
        assert_volume(shape, volume)
        assert count(shape, TopAbs_SOLID) == solids
        assert all(s.GetType() == GeomAbs_Plane for s in surfaces(shape))
        if operation == "Union":
            assert count(shape, TopAbs_FACE) == 6, "Coplanar split faces should be unified"
    shape = export_project(executable, folder, document(node(children=[
        node("Sphere", radius=1), node("Sphere", radius=1, position=(5, 0, 0))])), "disconnected")
    assert count(shape, TopAbs_SOLID) == 2
    assert_volume(shape, 8/3*pi)
    # A fully removed intermediate branch must not abort a later union.
    empty = node("Cuboid", operation="Difference", children=[node("Cuboid", size=(3, 3, 3))])
    shape = export_project(executable, folder, document(node(children=[empty, node("Pyramid", size=(2, 3, 2))])), "empty_branch")
    assert_volume(shape, 4)
    # Ordered subtraction of both sides of a box leaves the center slab.
    root = node("Cuboid", size=(6, 2, 2), operation="Difference", children=[
        node("Cuboid", size=(2, 4, 4), position=(-2, 0, 0)),
        node("Cuboid", size=(2, 4, 4), position=(2, 0, 0))])
    assert_volume(export_project(executable, folder, document(root), "ordered_cut"), 8)
    # Zero blend radius is the exact hard Boolean; a single-operand blend is a no-op.
    root = node("Cuboid", size=(2, 2, 2), operation="SmoothUnion", blend=0, children=[node("Cuboid", size=(2, 2, 2), position=(1, 0, 0))])
    assert_volume(export_project(executable, folder, document(root), "zero_blend"), 12)
    assert_volume(export_project(executable, folder, document(node("Pyramid", size=(2, 3, 2), operation="SmoothUnion")), "single_blend"), 4)


def test_transforms_and_constraints(executable, folder):
    # Parent rotates local +Y into world -X, then translates.
    root = node(position=(10, 0, 0), rotation=(0, 0, sin(pi/4), cos(pi/4)), children=[
        node("Cuboid", size=(2, 4, 6), position=(0, 3, 0))])
    shape = export_project(executable, folder, document(root, 2), "nested_transform")
    assert_bounds(shape, (10, -2, -6, 18, 2, 6))
    assert_volume(shape, 48*8)
    base = node("Cuboid", size=(4, 6, 8))
    follower = node("Cylinder", radius=0.5, height=1, position=(99, 99, 99))
    relations = [{"object": follower["id"], "reference": base["id"], "kind": {"Position": {
        "axis": a, "own": "Center", "target": "Max" if a == 1 else "Center", "offset": 2 if a == 1 else 0}}} for a in range(3)]
    root = node(children=[base, follower])
    shape = export_project(executable, folder, document(root, relations=relations), "resolved_constraints")
    assert_bounds(shape, (-2, -3, -4, 2, 5.5, 4))
    assert_volume(shape, 4*6*8+pi*0.5**2)
    assert count(shape, TopAbs_SOLID) == 2


def test_rejections(executable, folder):
    smooth = node("Sphere", operation="SmoothUnion", children=[node("Sphere", position=(1, 0, 0))])
    export_project(executable, folder, document(smooth), "smooth_rejected", "SDF blends")
    empty = node("Cuboid", operation="Difference", children=[node("Cuboid", size=(3, 3, 3))])
    export_project(executable, folder, document(empty), "empty_rejected", "empty solid")
    touch = node("Cuboid", size=(2, 2, 2), operation="Intersection", children=[node("Cuboid", size=(2, 2, 2), position=(2, 0, 0))])
    export_project(executable, folder, document(touch), "face_contact_rejected", "empty solid")
    export_project(executable, folder, document(node("Sphere"), 1e-8), "below_tolerance", "after unit conversion")
    export_project(executable, folder, document(node("Sphere", radius=-1)), "invalid_radius", "Invalid object dimensions")
    export_project(executable, folder, document(node("Sphere", rotation=(0, 0, 0, 0))), "invalid_rotation", "Invalid object transform")


if __name__ == "__main__":
    repo = Path(__file__).resolve().parents[1]
    subprocess.run(["cargo", "build", "--offline"], cwd=repo, check=True)
    executable = repo / "target" / "debug" / ("fieldforge.exe" if os.name == "nt" else "fieldforge")
    with TemporaryDirectory() as directory:
        folder = Path(directory)
        output = folder / "fieldforge-demo.step"
        subprocess.run([str(executable), "--export-step-demo", str(output), "20"],
                       cwd=repo, env={**os.environ, "FIELDFORGE_STEP_PYTHON": sys.executable}, check=True)
        check_demo(output)
        sample = json.loads((repo / "examples" / "analytic-mount.fforge.json").read_text())
        mount = export_project(executable, folder, sample, "mounting_plate")
        assert_volume(mount, 20*6*12-2*pi*1.5**2*6)
        assert_bounds(mount, (-10, 0, -6, 10, 6, 6))
        assert sum(f.GetType() == GeomAbs_Cylinder for f in surfaces(mount)) == 2
        test_primitives(executable, folder)
        test_booleans(executable, folder)
        test_transforms_and_constraints(executable, folder)
        test_rejections(executable, folder)
    print("STEP AP242 round trips passed: all primitives, analytic faces, field agreement, Booleans, transforms, constraints, and rejection/overwrite safety")
