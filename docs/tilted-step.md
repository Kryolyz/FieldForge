# Tilted cylinder–plane smooth blends

Curved STEP supports a tilted cylindrical boss emerging from the local +Y face
of a box. The transition is built from **four exact rational biquadratic NURBS
patches**. The plate's planes, the boss's cylindrical wall and end cap, and
separate mounting holes remain analytic CAD geometry.

This extends the perpendicular boss exporter beyond surfaces of revolution.
It uses the existing polynomial smoothing function; no change to its shape law
or substitution with a conventional circular fillet is involved.

## Try the example

Open `examples/tilted-mount.fforge.json`, enable **Curved STEP (experimental)**,
and export. **Highlight STEP blend regions** shows the corresponding curved
construction guides. The example has an 80 × 20 × 60 mm plate, a 4 mm radius
boss tilted 20 degrees, a 2 mm blend, and two 4 mm diameter mounting holes.
Position relationships keep the boss and holes attached to the plate. The boss
has its own orientation; it does not have an orientation-match constraint.

```powershell
cargo run -- --export-curved-step examples/tilted-mount.fforge.json target/tilted-mount.step 0.01
```

The example exports as one solid with **14 faces**: seven planes, three cylinders,
and four rational blend patches. The quality report identifies
`representation="exact_biquadratic_rational_patches"`, `fit_points=0`,
`surface_control_points=36`, and `generated_patch_count=4`.

## Construction

Let `a` be distance to the plate's support plane and `b` distance to the
cylindrical wall. Within the polynomial smooth union's transition, its surface
can be described by

```text
a = k*t²
b = k*(1-t)²       0 <= t <= 1
```

Consequently, each cross-section is the intersection of a plane at height
`k*t²` with a cylinder of radius `R+k*(1-t)²`.

For cylinder axis `A`, center `C`, and a radial unit direction `E(theta)`, write

```text
P = C + s*A + radius(t)*E(theta)
s = (plane_height(t) - C.y - radius(t)*E(theta).y) / A.y
```

Because `A.y` is nonzero, the axial coordinate can be solved directly. After
substitution, the position is quadratic in `t` and affine in the circular
coordinates. Rational quadratic circle segments therefore produce four exact
degree-(2,2) surface patches, each with a 3 × 3 control net and positive weights.

The CAD backend:

1. Constructs the four patches and checks their shared-edge positions, mutual
   normals, and tangency to the plane and cylinder.
2. Trims the original finite cylinder at the upper contact plane, retaining its
   analytic wall and cap.
3. Closes the lower elliptical footprint and sews the faces into one shell.
   Any free boundary edge is an error.
4. Constructs and validates a solid, joins it to the plate, and subtracts the
   separate mounting holes.
5. Writes a temporary STEP file, imports it, checks analytic and rational face
   types, measures sampled deviation/normals, and replaces the destination only
   after successful validation.

Rust verifies the proposed patch samples against the actual complete scene field
before the CAD construction runs. The independent integration tests evaluate the
imported result against a separately written field formula and volume expression.

## Scope and clearances

- The existing boss graph layouts and outer cylindrical-hole subtractions are
  supported. There is one active smooth union of a box and a cylinder.
- The cylinder axis may have any azimuth and is accepted up to 60 degrees from
  the plate normal, subject to all clearance checks. Near-parallel cases fail
  explicitly rather than dividing by a nearly zero axis component.
- Both finite cylinder caps must remain outside the transition region. The
  buried cap must also stay clear of the plate's underside. Offset-cylinder
  clearance accounts for tilt and the expanded blend radius.
- The full projected cylinder bounds, expanded by the blend width, must remain
  inside the plate edges. This is intentionally conservative.
- Mounting holes remain perpendicular to the plate. They must clear both the
  blend envelope and the projected full boss axis, as well as the plate edges
  and other holes.
- Rigid parent transforms, unit conversion, dimension changes, and resolved
  world-axis and reference-axis position relationships are supported. The tilted
  example attaches its boss and hole cutters to the plate frame and preserves
  the boss tilt with a relative orientation relationship. Older world-axis
  relationships retain their original meaning. See [reference frames](reference-frames.md).
- Arbitrary support surfaces, blends reaching box corners/edges, and interacting
  smooth blends remain unsupported. Outer hard cuts through the transition are
  supported through [composition](composed-step.md).

The mathematical patches are exact for the accepted configuration. The CAD
kernel and validation are numerical: `certified_bound=false` remains explicit.
Reported deviations are sampled measurements, not a formally certified global
Hausdorff bound. Existing single-precision project transforms also limit absolute
agreement with an ideal quaternion specified at higher precision.

## Verification

```powershell
cargo test --offline
target/step-venv/Scripts/python.exe tests/tilted_step_roundtrip.py
target/step-venv/Scripts/python.exe tests/boss_step_roundtrip.py
target/step-venv/Scripts/python.exe tests/curved_step_roundtrip.py
target/step-venv/Scripts/python.exe tests/step_roundtrip.py
```

Tests cover signed tilt angles, small tilts, different azimuths, reversed cylinder
axes, nested parent transforms, scaling, resizing, source-field agreement,
normals, exact volume, rational patch degree/weights, seam continuity, safe
rejection, and an additional bore made in the reimported CAD solid.

The bundled Python backend is streamed through stdin with a byte-counted source
prefix followed by UTF-8 JSON. This avoids Windows' command-line size limit while
keeping backend source embedded in the executable. Unicode model names are
checked in the returned quality report.

Verification is headless through Open Cascade. Native editor interaction and
import into another CAD application remain separate checks.

## Composition with hard Booleans

The supported curved construction can now be used as a subtree of a larger hard
Boolean graph. Cuts may intersect its transition; the restricted whole-model
mounting-hole clearance rules do not prohibit these explicit outer cuts. The
base curved construction must still meet its own cap/edge/blend limits. See
[composed curved STEP](composed-step.md) for the separate complete-result
validation contract and examples. Surface intersections and trimming use CAD
kernel tolerances; this does not make every new intersection curve exact.
