# Blended mounting plate STEP

Curved STEP supports a box with a cylindrical boss, plus
separate through mounting holes. The existing two-sphere exporter remains
available. The default analytic STEP mode is unchanged.

Tilted bosses use [four exact rational patches](tilted-step.md); this guide
describes the perpendicular surface-of-revolution case.

## Example

Open `examples/blended-mount.fforge.json`. The plate is 60 × 12 × 40 mm, with a
6 mm radius boss, a 2 mm smooth blend, and two 4 mm diameter mounting holes.
The boss and holes have saved positioning relationships to the plate.

Enable **Curved STEP (experimental)** and export, or run:

```powershell
cargo run -- --export-curved-step examples/blended-mount.fforge.json target/blended-mount.step 0.01
```

The sample exports as one valid solid with **11 faces**: seven planes, three
cylindrical faces (boss and holes), and one curved transition. STEP read-back
preserves the analytic faces. The curved transition uses a quadratic Bézier
profile, not a triangular replacement or an assumed circular fillet.

## Why this profile is exact

Within the accepted blend region, let `y` be height above the plate, `R` the
boss radius, `r` the distance from its axis, and `k` the blend width. The two
distance values are `a=y` and `b=r-R`. For our polynomial smooth minimum, its
zero contour has the parameterization

```text
r = R + k*u²
y = k*(1-u)²       for 0 <= u <= 1
```

This is a quadratic Bézier from the cylinder seam `(R,k)` to the plate seam
`(R+k,0)`, with control point `(R,0)`. It is tangent to the cylinder and plate
at the respective ends. Revolving it gives the exact implicit blend for this
restricted configuration. It is generally different from a circular CAD fillet.

The exporter first checks this curve against the actual complete Rust scene
field, including transforms and hole subtraction. Open Cascade builds the boss
profile, revolves it, joins it to the analytic plate, and subtracts the holes.
The Boolean join creates shared trimming boundaries with the untouched faces.

The mathematical profile is exact. CAD kernel tolerances and the sampled
read-back checks are still numerical; the report does not claim a formally
certified global error bound. `analytic_profile=true` identifies this path;
`profile_control_points=3` and `fit_points=0` distinguish it from fitted curves.

## Accepted graph layouts

- A SmoothUnion group with exactly one box and one cylinder, or a box with one
  cylinder child under SmoothUnion.
- Optional groups containing only that result.
- Optional outer Difference groups whose first operand is the blended part,
  followed by cylindrical mounting-hole cutters. Nested Difference wrappers
  accumulate those cutters.
- Rigid transforms may appear on parents and operands. In the perpendicular
  case the cylinder aligns with the plate's local Y axis. Tilted bosses are
  supported through the [rational patch path](tilted-step.md). Mounting holes
  remain perpendicular. The boss emerges from local +Y.
- The document is constraint-resolved before export. Relationships can use world
  or reference axes; older world-axis relationships retain their original meaning.

## Scope checks

The specialized whole-model path applies these checks. If its mounting-hole
rules do not match, composition may instead encode the valid base blend followed
by explicit hard cuts; see [composed curved STEP](composed-step.md).

The base curved construction is rejected rather than changed when:

- The boss is nearly parallel to the plate, its expanded footprint reaches a
  plate edge, or its caps are too close to the blend.
- The cylinder's bottom is not buried inside the plate, with at least one blend
  width of clearance from both plate faces (plus a numerical guard).
- A hole does not pass fully through the plate, reaches its edges, overlaps
  another hole, or touches the boss/blend footprint. Up to 16 holes are accepted.
- Features are too small for the requested tolerance, transforms/dimensions are
  invalid, or the scene uses another unsupported operation or primitive.

These restrictions describe the specialized whole-part layout. Composition
supports outer cutters through the transition, blind holes, and coincident
cutters. Edge/corner blends and interacting smooth blends remain future work.

## Viewport feedback

**Highlight STEP blend regions** draws turquoise construction rings over the
part of a supported model handled by curved export. The legend distinguishes
the exact boss profile from a fitted sphere blend and shows the requested STEP
tolerance. Unsupported configurations show a reason instead of invented guides.

After export, the viewport shows the last exported snapshot's measured quality.
The wording deliberately identifies a snapshot: editing the model afterward
does not make an old measurement a measurement of the current model.

## Verification

```powershell
cargo test --offline
target/step-venv/Scripts/python.exe tests/boss_step_roundtrip.py
target/step-venv/Scripts/python.exe tests/curved_step_roundtrip.py
target/step-venv/Scripts/python.exe tests/step_roundtrip.py
```

The boss suite independently checks imported surfaces against the box/cylinder
field, checks normals and the exact volume formula, resizes the plate and boss,
changes a constraint offset, checks units and nested rigid transforms, and
verifies rejected exports preserve existing files. It also imports the STEP
and performs an additional bore through the boss using Open Cascade, validating
the resulting solid and volume. This is a kernel-level downstream operation;
testing in a separate CAD application remains pending.

For the canonical part, the measured field/read-back discrepancy is near
floating-point precision. Rotated models also incur the project's existing
single-precision transform storage. The requested tolerance still governs
acceptance.

## Composition with hard Booleans

The supported curved construction can now be used as a subtree of a larger hard
Boolean graph. Cuts may intersect its transition; the restricted whole-model
mounting-hole clearance rules do not prohibit these explicit outer cuts. The
base curved construction must still meet its own cap/edge/blend limits. See
[composed curved STEP](composed-step.md) for the separate complete-result
validation contract and examples. Surface intersections and trimming use CAD
kernel tolerances; this does not make every new intersection curve exact.
