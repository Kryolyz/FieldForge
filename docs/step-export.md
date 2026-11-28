# Analytic STEP export

FieldForge exports the operation graph as CAD boundary geometry through Open
Cascade. It does not triangulate the viewport and wrap those triangles in STEP.
The file is STEP AP242 with millimetre units.

## Supported geometry

| Feature | Representation |
| --- | --- |
| Box | Six planar faces |
| Sphere | Spherical surface |
| Cylinder | Cylindrical surface, planar caps, circular boundary curves |
| Wedge | Five planar faces; ramp rises toward local +Z |
| Square pyramid | Square base at local Y=0, apex at local +Y |
| Union, difference, intersection, exclusive OR | CAD solid Boolean operations |
| Translation and rotation | Rigid transforms, including nested parents |
| Position and orientation relationships | Resolved before exporting a project |
| Disconnected results | Multiple solids in the STEP shape |

Primitive dimensions and the document's millimetres-per-scene-unit setting are
used consistently. Pyramid depth is its base width, matching the field model.
Groups start with their first nonempty child. Other nodes start with their own
primitive, then combine children in tree order. Ignore-children excludes the
subtree. Zero-volume contacts are discarded: a face-only intersection is not a
volumetric solid. Empty intermediate results can participate in later operations;
an empty final result cannot be exported.

Adjacent coplanar faces and redundant edges are unified after Boolean operations.
This preserves analytic surfaces instead of adding triangle faces.

## Export from the app

Choose **Export STEP…**. Export runs in the background. The **Project** section's
unit conversion is also used by this exporter. Errors identify the problematic
object where possible.

For a working example, open `examples/analytic-mount.fforge.json` from the Project
section. It contains a 20 × 6 × 12 mm mounting plate with two 3 mm diameter holes
whose centers follow the plate at X offsets of -6 and +6 mm.

## Export without opening the viewport

```powershell
cargo run -- --export-step examples/analytic-mount.fforge.json target/analytic-mount.step
```

This reads the saved project, validates it, resolves its constraints, and uses
its saved units. The existing demo command remains available:

```powershell
cargo run -- --export-step-demo target/demo.step 20
```

## Python backend

The backend needs a Python environment containing `cadquery-ocp-novtk`:

```powershell
python -m venv target/step-venv
target/step-venv/Scripts/python.exe -m pip install cadquery-ocp-novtk
```

On Windows, the application automatically looks for
`target/step-venv/Scripts/python.exe` relative to its executable. Set
`FIELDFORGE_STEP_PYTHON` to choose another Python executable. Otherwise it falls
back to `python` on PATH.

## Validation and file safety

- Reject nonfinite or nonpositive dimensions, invalid transforms, and unsupported
  transform scaling. Resize primitives through their dimension parameters.
- Require primitive dimensions greater than 0.000001 mm after unit conversion.
  This lower bound is a basic guard, not a guarantee that every Boolean near the
  kernel tolerance will succeed.
- Validate primitive and intermediate CAD topology, closed shells, and positive
  solid volumes.
- Write a temporary STEP file, import it again, and check valid solids, solid
  count, and volume (relative tolerance 1e-7; absolute tolerance 1e-18 mm³).
- Replace the destination only after those checks pass. A failed export leaves
  an existing destination unchanged.

## Current limits

The default analytic path rejects SDF smooth unions, intersections, and
subtractions with an active blend explicitly. An opt-in [curved STEP prototype](curved-step.md)
supports one smooth union of two spheres or a [blended mounting plate](boss-step.md),
with measured error reporting and
STEP read-back checks. Setting the blend radius to zero makes them ordinary
Booleans; a single-operand smooth operation has no blend to export.

There is no general arbitrary SDF-to-spline reconstruction, CAD fillet operation, or
parametric feature-history transfer in this milestone. The imported STEP contains
CAD solids and surfaces; FieldForge's editable relationships stay in the project
file. CAD kernel failures remain possible for degenerate or near-coincident
geometry and are reported rather than replaced with approximate mesh geometry.

## Verification

```powershell
cargo test --offline
target/step-venv/Scripts/python.exe tests/step_roundtrip.py
```

The integration suite exercises the Rust project loader and exporter, imports the
generated STEP files through Open Cascade, and checks dimensions, volumes,
analytic surface and circle types, wedge/pyramid field agreement, all ordinary
Booleans, face simplification, multiple solids, ordered operands, empty branches,
nested transforms, constraints, unsupported blends, and preservation of existing
files on failure. This is an automated kernel round trip; it is not a claim of
testing every third-party CAD application's importer.
