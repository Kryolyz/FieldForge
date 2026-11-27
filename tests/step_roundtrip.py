"""Run with Python from the environment that provides cadquery-ocp-novtk."""

from math import cos, isclose, sin
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from OCP.Bnd import Bnd_Box
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepBndLib import BRepBndLib
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.GeomAbs import GeomAbs_Cylinder
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_FACE, TopAbs_SOLID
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


if __name__ == "__main__":
    repo = Path(__file__).resolve().parents[1]
    with TemporaryDirectory() as directory:
        output = Path(directory) / "fieldforge-demo.step"
        subprocess.run(
            ["cargo", "run", "--", "--export-step-demo", str(output), "20"],
            cwd=repo,
            env={**os.environ, "FIELDFORGE_STEP_PYTHON": sys.executable},
            check=True,
        )
        check_demo(output)
    print("STEP AP242 round trip passed")
