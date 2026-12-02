# Rounded through-hole STEP

The first smooth-subtraction family exports one box minus one perpendicular
cylinder under SmoothDifference. Both hole rims follow the existing polynomial
blend law. Plate faces and the straight bore remain analytic; each rounded rim
is an exact quadratic surface of revolution. The viewport model is unchanged.

## Try it

Open `examples/rounded-hole.fforge.json`, enable Curved STEP, and export. The
example is a 60 x 12 x 40 mm plate with a 6 mm straight-bore radius and a 2 mm
blend width. The cylinder is positioned and oriented through reference-frame
constraints, so it follows plate translation and rotation. A resize is accepted
while the cutter still clears both faces and the rounded zones remain separated.

```powershell
cargo run -- --export-curved-step examples/rounded-hole.fforge.json target/rounded-hole.step 0.01
```

The base result has nine faces: six plate planes, one cylindrical wall, and two
curved rims. STEP-region guides show both transitions. The report identifies
`exact_quadratic_bezier_subtraction`, zero fit points, and six profile control
points (three per rim). General hard Boolean composition can subsequently trim
these surfaces; final face counts then follow the actual trimmed result.

## Geometry

Let `a` be the box distance, `b` the cutter distance, and `k` the blend width.
SmoothDifference uses the smooth maximum of `a` and `-b`. In an isolated
plane/cylinder transition its zero surface can be parameterized by

```text
a  = -k*t^2
-b = -k*(1-t)^2              0 <= t <= 1
r  = R + k*(1-t)^2
y  = top - k*t^2            upper rim
y  = bottom + k*t^2         lower rim
```

This gives quadratic meridians. At the plate plane the tangent is horizontal;
at the bore it is vertical. The joins are tangent-continuous, not generally
curvature-continuous. These are polynomial roundovers rather than circular
constant-radius fillets: `k` sets the radial flare and axial depth, while `R`
is the radius of the straight cylindrical bore. The opening radius is `R+k`.

The backend revolves a closed cutter profile through 360 degrees, cuts it from
the analytic plate, and restores the rigid placement. The straight bore length
is plate thickness minus `2*k`. Integrating the meridians gives exact removed
volume, independently of hole offset within the accepted plate region:

```text
V_removed = pi*R^2*thickness + 2*pi*(R*k^2/3 + k^3/15)
```

## Supported scope

- Exactly one box followed by one cylinder under a positive SmoothDifference,
  either in a group or with the box owning the cylinder child. Operand order
  matters; reversing the operands is a different unsupported family.
- Perpendicular cylinder axis in either direction, arbitrary rigid parent
  placement, X/Z hole offsets, units, and resolved constraints. Tiny deviations
  within floating-point alignment tolerance must also pass the source-field
  residual checks; this does not enable intentionally tilted cutters.
- Both cylinder caps clear the two plate faces by at least the blend width plus
  a numerical guard. Blind recesses and cap/plane transitions are not supported.
- Plate thickness exceeds `2*k` with tolerance clearance, leaving a nonzero
  straight cylindrical wall. The two rounded regions cannot overlap.
- The radius-plus-blend footprint stays inside all plate edges with tolerance
  clearance. This keeps the local box field equal to the intended face distance.
- Radius and blend width exceed the requested tolerance's feature guard.
- Use hard Boolean composition for other cuts, intersections, or unions around
  this valid base construction. A further cut can cross either rounded rim.

Setting blend width to zero uses the existing analytic hard-Boolean path.
Tilted smooth subtraction, single-sided roundovers, blind recess bottoms,
interacting smooth operations, and blends reaching plate edges remain future work.

## Validation and limitations

Rust samples both complete transition surfaces against the original full field
before CAD construction. The backend checks oriented closed-solid topology,
positive volume, reference-point distances to the shell, imported surface types,
deviation from the exact meridians, oriented normal agreement, and the exact
removed-volume integral. STEP read-back preserves solid count and volume. A
failed export leaves the destination intact. Composed models additionally use
the [complete-field composition checks](composed-step.md).

The requested positional tolerance and 0.5-degree normal check remain numerical,
sampled checks. `certified_bound=false` is explicit. Exact meridians do not imply
a formally certified CAD-kernel or global Hausdorff error bound. Extremely small
features or large world coordinates can exceed floating-point/kernel precision
and be rejected rather than silently relaxing the tolerance.

## Verification

```powershell
cargo test --locked --offline
target/step-venv/Scripts/python.exe tests/rounded_hole_step_roundtrip.py
cargo test --locked --offline gpu_field_parity_and_render_previews -- --ignored --nocapture
```

Independent checks cover the full imported surface field, oriented normals,
removed volume, dimensions/blend widths, plate resizing, hole offsets, units,
axis reversal, parent transforms, reference-frame movement, the primitive-owner
layout, and a hard cut through a rounded rim. A further bore in the reimported
CAD solid checks downstream editing. Rejections cover tilt, edge proximity,
overlapping rims, buried caps, and reversed operands, while preserving an
existing destination. The rounded-hole document is also included in real GPU
field-parity tests.
