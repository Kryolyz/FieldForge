# Experimental curved STEP: two-sphere smooth union

This prototype reconstructs a **single smooth union of two spheres** as a CAD
solid with two exact spherical caps and one curved blend face. The blend face is
a surface of revolution generated from a fitted B-spline meridian. It does not
turn the viewport's triangles into STEP faces.

The operation graph remains authoritative. The existing analytic STEP path is
the default. Selecting curved mode still exports an analytically supported model
exactly when no active SDF blend needs reconstruction.

A second supported family is the [blended mounting plate](boss-step.md), which
uses an exact quadratic profile for a perpendicular cylindrical boss.

## Try the example

Open `examples/blended-spheres.fforge.json` in the app's Project section. It joins
a 10 mm sphere to an 8 mm sphere with centers 15 mm apart and a 3 mm blend width.
Enable **Curved STEP (experimental)**, choose the tolerance in millimetres, and
use **Export STEP…**. The result message includes measured sampled deviation and
the number of curved faces.

The same pipeline is available without opening the viewport:

```powershell
cargo run -- --export-curved-step examples/blended-spheres.fforge.json target/blended-spheres.step 0.01
```

The CLI prints a `FIELDFORGE_STEP_REPORT=` JSON line after a successful curved
export. It includes the requested tolerance, measured deviation, reference
sampling error estimate, normal and seam tangent errors, interpolation point
count, face count, and STEP read-back status. `certified_bound` is explicitly
false. Analytic fallback prints a plain explanation instead of a curved report.

## Pipeline

1. Load and validate the document, resolve its constraints, and compose rigid
   transforms. Convert geometry into millimetres.
2. Recognize one two-sphere smooth union. Groups with a single operand may wrap
   it, and either a group or a sphere with a sphere child may own the union.
3. Derive the axis joining the centers and the two circular boundaries where the
   blend joins the untouched spheres.
4. Evaluate the actual Rust smooth-union function to find meridian roots.
   Adaptively refine the reference samples and keep independent interior probes.
   Compute endpoint and reference tangents from the same field derivatives.
5. Interpolate the blend with a B-spline, constrain its endpoint tangents, and
   refine the fit until positional and normal checks pass. Check independent
   curve parameters for overshoot or nonmonotone axial motion.
6. Join exact spherical arcs, the spline, and the axial closing segment into a
   face. Revolve it into a solid and restore the world placement.
7. Apply the existing topology, closed-shell, positive-volume, and atomic-write
   checks. Reimport the temporary STEP and verify its spherical caps, curved
   blend, patch count, and sampled surface deviation before replacing the output.

The backend receives roots and slopes from Rust; it does not reimplement the
SDF blend formula in Python. Tests use an independently written equivalent field
formula to detect disagreement with the production evaluator.

## Accuracy contract

- Default requested positional tolerance: **0.01 mm**.
- Minimum selectable tolerance: **0.00001 mm**; very small features may require
  unsupported refinement and will be rejected.
- Reference meridian subdivision targets sampled chord error below tolerance/32.
- Fitting checks normal agreement below **0.25 degrees** at the supplied field
  probes, leaving headroom for independent holdout checks against a 0.5 degree
  target. Seam tangent agreement is also checked.
- Geometry is compared in both directions: true field reference points to the
  imported CAD shell, and imported surface samples to the reference profile or
  exact caps. Point-to-solid distance is deliberately avoided because points
  inside an incorrect solid can otherwise report zero distance.
- `measured_max_deviation_mm` combines sampled fitting/read-back checks and the
  reference chord-error estimate. It is **not a certified Hausdorff bound**.
  Sampling can miss extrema. Certified interval/error bounds are future work.
- Refinement is bounded; an inability to meet checks is an export error, not an
  excuse to increase the requested tolerance or silently substitute a mesh.

For the example, the 0.01 mm export uses three faces and nine interpolation
points. The initial full report measured approximately 0.00073 mm deviation;
independent surface-grid checks measured approximately 0.00028 mm. A 0.0001 mm
request refines to seventeen interpolation points; independent checks measured
approximately 0.000033 mm. These are observations for the example, not general
guarantees for other models.

## Deliberate scope limits

- This sphere reconstruction path handles one active smooth union of exactly two
  spheres. The separate [boss/plate path](boss-step.md) supports that specific
  cylinder/box family. Other
  primitive combinations, general smooth intersection/subtraction, and nested
  active blends remain unsupported. The separate [rounded-hole family](rounded-hole-step.md)
  supports perpendicular plate/cylinder smooth subtraction. Additional hard Boolean operands are supported
  through [composition](composed-step.md).
- Arbitrary sphere-center directions, parent rotations/translations, differing
  radii, unit scaling, and previously resolved constraints are supported.
- Coincident centers, containment, a pinched/disconnected result, a blend too
  large to leave both exact caps, and features too small for the requested
  tolerance are rejected. In particular, with radii `a,b`, center distance `d`,
  and blend width `k`, this prototype requires `d > abs(a-b)+k` and
  `d < a+b+k/2`, plus feature-resolution checks.
- This is CAD boundary geometry with curves and surfaces, not an exported
  parametric feature history. FieldForge relationships stay in the project.
- Independent CAD-application importer testing and native export-control smoke
  testing have not been performed for this milestone.

## Field correctness change

Smooth union and smooth intersection previously chose the wrong operand outside
their transition bands. Those formulas are corrected, with regression tests for
hard limits, symmetry, sign duality, blend values, and first-derivative continuity.
Zero/invalid blend widths fall back to the corresponding ordinary operation.

Existing projects using those smooth operations may therefore look different.
The saved format is unchanged. Smooth difference is checked against smooth
intersection with a negated operand.

## Verification

```powershell
cargo test --offline
target/step-venv/Scripts/python.exe tests/step_roundtrip.py
target/step-venv/Scripts/python.exe tests/curved_step_roundtrip.py
```

The curved suite checks independent field positions, normals, integrated volume,
exact spherical caps, three-face output, tighter-tolerance refinement, equal and
unequal radii, bridged gaps, nesting, units, both supported graph layouts,
analytic fallback, rejection cases, and preservation of destination files.

## Further generalization

The perpendicular cylinder/box family uses an exact local profile and shared
CAD trimming boundaries. [Tilted cylinder/plane blends](tilted-step.md) now use
four exact rational biquadratic patches. Arbitrary sphere–box and general
support-surface blends still require further patch constructions or fitting.

## Composition with hard Booleans

The supported curved construction can now be used as a subtree of a larger hard
Boolean graph. Cuts may intersect its transition; the restricted whole-model
mounting-hole clearance rules do not prohibit these explicit outer cuts. The
base curved construction must still meet its own cap/edge/blend limits. See
[composed curved STEP](composed-step.md) for the separate complete-result
validation contract and examples. Surface intersections and trimming use CAD
kernel tolerances; this does not make every new intersection curve exact.
