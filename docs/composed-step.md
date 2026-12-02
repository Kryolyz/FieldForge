# Composed curved STEP

The existing supported curved solids can be operands inside ordinary hard
Boolean graphs. This extends modelling beyond one specially recognized whole
part while preserving the original field and polynomial blend law.

## Try the transition bore

Open `examples/composed-mount.fforge.json`. It retains the tilted mounting plate,
boss, and two mounting holes. An additional 3 mm diameter cylinder at plate X=5 mm
cuts through the boss/plate transition. Its position and orientation follow the
plate using reference constraints. Enable Curved STEP and export at 0.01 mm.

```powershell
cargo run -- --export-curved-step examples/composed-mount.fforge.json target/composed-mount.step 0.01
```

The representative result has 15 faces, including trimmed rational blend faces.
The viewport's STEP-region display includes every supported curved subtree under
its parent transforms. These are construction guides before Boolean trimming;
the final GPU surface shows the actual cuts.

## Supported composition

- Hard union, difference, intersection, and XOR, evaluated in graph order.
- Analytic primitives and any number of supported two-sphere or cylinder/plane
  smooth-union subtrees, and [rounded through-hole smooth-subtraction](rounded-hole-step.md)
  subtrees, within construction/validation budgets.
- Rigid nested transforms, explicit units, ignored children, empty groups, and
  single-operand wrappers that do not introduce a new blend.
- Outer cutters can intersect curved transitions and need not be through holes.
  The base cylinder/plane family still requires its original transverse-axis,
  plate-edge, and cap clearances before these outer Booleans are applied.

Smooth operations between already blended bodies, blends reaching box corners,
general implicit-to-NURBS reconstruction, and nonuniform transform scales remain
unsupported. Exact original patches may be trimmed by numerical intersection
curves. The complete result is reported as `composed_curved_brep`, not universally
exact geometry. Existing successful specialized exports retain their prior path.

## Construction and validation

Rust recognizes curved subtrees recursively and encodes the remaining analytic
operations using the existing STEP graph format. Curved subtree coordinates are
relative to the parent; the parent placement is applied exactly once in the CAD
backend. Subtree geometry and seams are checked before trimming. Fixed original
face/patch counts are not imposed on the final composed model.

Validation uses the actual complete Rust `CompoundShape`; Python does not carry
another production implementation of the SDF Boolean laws:

1. Rust brackets sign changes on edges of a 16-by-16-by-16 lattice spanning the
   complete bounds and bisects them into source-boundary reference points.
2. The CAD backend constructs the solid, performs hard Booleans, validates solid
   topology, closed shells, and positive volume, writes a staged STEP file, and
   reimports it. Solid count and volume must survive the STEP round trip.
3. Measure reference-point distances to imported shell boundaries, including all
   shells of all solids. Point-to-solid distances are deliberately avoided.
4. Sample each imported trimmed face on an offset 17-by-17 UV grid, classifying
   points against the actual trim. Send world points and oriented normals back
   to Rust. Faces with no accepted probes or more than 512 faces are rejected.
5. Rust evaluates the complete field, locally projects imported points toward its
   zero set, and checks sampled displacement against the requested tolerance and
   normal differences against 0.5 degrees. A sampled projection failure is an
   export error, not permission to increase tolerance.
6. Only after these checks does Rust replace the destination with the staged file.
   A failed backend or Rust validation preserves an existing destination and
   cleans up the staging directory.

Sampling is not a certified maximum or a feature-complete coverage guarantee.
Small disconnected features can fall between lattice edges, UV probes can miss
localized extrema, and local projection does not prove a global closest-point
bound. Reports retain `certified_bound=false`. Very thin or highly fragmented
trimmed faces may be rejected by the validation budget. Coincident curved-body
unions are tested; a tangent contact between fitted sphere-blend bodies is
currently rejected when the CAD kernel fails to produce volumetric output. Use
a finite separation or overlap for that case. Interacting smooth
features are not inferred from a successfully rendered viewport.

The report includes the subtree reports, final face count, source-reference and
imported-surface probe counts, measured positional/normal errors, and STEP
read-back status. Internal validation point arrays are removed before reporting
to the UI/CLI.

## Verification

```powershell
cargo test --locked --offline
target/step-venv/Scripts/python.exe tests/composed_step_roundtrip.py
$env:FIELDFORGE_STEP_PYTHON = "$PWD/target/step-venv/Scripts/python.exe"
cargo test --locked --offline wrong_imported_inner_surface_preserves_existing_destination -- --ignored --nocapture
```

The integration suite independently evaluates imported surfaces and normals and
checks inside/outside classification. It covers the transition bore, units,
nested transforms, sphere-blend cut/intersection/XOR, two curved bodies, a further
CAD cut on the reimported part, empty/unsupported rejection, overwrite safety,
coincident curved bodies, safe rejection of an unsupported tangent contact,
and staging cleanup. The adversarial Rust test inserts a cavity only into the
CAD packet: outer reference checks pass, but Rust must reject the wrong inner
surface and preserve the existing destination.
