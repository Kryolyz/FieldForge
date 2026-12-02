# FieldForge

FieldForge is an experimental 3D modelling tool that combines **Boolean solid
modelling, constraint-driven placement, and smooth implicit surfaces**. Build a
shape from simple 3D objects, describe how those objects relate to one another,
and adjust the result directly in the viewport.

The model is stored as an operation graph over signed distance functions (SDFs).
The default GPU viewport renders that field directly using sphere tracing.
Meshes are an alternative view; supported models can also be exported as curved
CAD solids in STEP format.

FieldForge is an early modelling prototype. Its focus is exploring a direct,
constraint-driven workflow for parts built from primitives, cuts, and blends.

## How it differs from conventional CAD

Many conventional CAD workflows start with constrained 2D sketches and build a
feature history of extrusions, revolves, cuts, and fillets. The resulting solid
is commonly represented by boundary faces, edges, and vertices, or **B-rep**.

FieldForge starts with 3D primitives and evaluates a field that describes the
resulting solid. A field value is negative inside the object, positive outside,
and zero at its surface. After Boolean operations, this field need not remain an
exact Euclidean distance function.

| Aspect | Typical conventional CAD workflow | FieldForge |
| --- | --- | --- |
| Main construction tools | Sketches and modelling features | 3D primitives and an ordered Boolean tree |
| Authoritative geometry | Boundary curves and surfaces | Implicit field and its operation graph |
| Placement | Sketch dimensions, feature references, assembly constraints | Object-to-world or object-to-object position and orientation relationships |
| Blending | Edge fillets and other surface features | Smooth Boolean operations controlled by a blend width |
| Viewport | Usually a tessellated view of CAD surfaces | Direct GPU sphere tracing, with an optional mesh view |
| STEP export | Export of the CAD boundary representation | Construction of analytic or supported curved CAD geometry from the graph |

Booleans and constraints also exist in conventional CAD. FieldForge makes them
the main way to build and arrange a shape directly in 3D. A smooth SDF blend is
not necessarily a circular, constant-radius fillet, and arbitrary implicit
surfaces do not automatically have an exact finite NURBS representation.

## Boolean modelling

Start with boxes, spheres, cylinders, wedges, and square pyramids. Combine them
using union, difference, intersection, or exclusive OR. Smooth union, smooth
difference, and smooth intersection produce transitions between operands using
the existing polynomial blend law.

The object tree defines construction order. A node starts with its own
primitive, or the first nonempty child for a group, then combines the remaining
children in order. This makes layouts such as a blended boss on a plate followed
by mounting-hole subtraction straightforward to express. **Ignore children**
can exclude a node's child geometry from evaluation.

Objects retain editable dimensions and rigid transforms. Change the operands or
blend width to revise the final surface; there is no need to edit mesh vertices.

## Constraint-driven design

Placement relationships describe design intent instead of requiring every
position to be calculated by hand:

- Choose **World axes** for fixed global directions, or **Reference axes** to
  follow another object's coordinate frame.
- Position an object's origin or projected minimum/maximum bounds relative to a
  reference origin or bounds plane, with an explicit offset.
- Match a reference's orientation, or follow it while retaining an editable
  relative tilt.
- Use reference-aligned handles to move along the same axes as the relationship.
  Dragging a driven position edits its offsets while preserving the relationship.

For example, locate a boss from a plate's top plane, keep its lateral offsets
centred, and preserve a 20-degree tilt relative to the plate. Mounting-hole
cutters can follow the same plate frame. Moving, rotating, or resizing the plate
then updates those dependent objects.

The Boolean tree defines how geometry combines; the relationship graph defines
placement. These are separate concerns. References use primitive geometry rather
than generated mesh face IDs.

Relationships form an acyclic dependency graph. This is a focused positioning
system, with one driver per translation-axis slot and one orientation driver
per object, rather than a general sketch or assembly constraint solver.
See [reference-relative placement](docs/reference-frames.md) for anchor semantics,
controls, and current limits.

## A typical workflow

1. Add and dimension a base primitive, such as a plate.
2. Add additive objects and cutters, arranging their Boolean operations in the
   tree. Use smooth operations where a blended transition is wanted.
3. Add position and orientation relationships to express attachment and spacing.
4. Refine the shape with viewport handles or shortcuts. Use snapping for regular
   spacing and typed values for exact dimensions or movement.
5. Inspect the result in **Direct surface**, **Normals**, or **Tracing cost** view,
   or switch to **Mesh** for comparison.
6. Save the editable project as `.fforge.json`. Export supported geometry to STEP
   when it is ready for use in another CAD application.

The direct viewport updates the implicit model without rebuilding a surface mesh
on every edit. Undo/redo, drag cancellation, and saved projects include placement
relationships as well as geometry.

### Viewport controls

| Action | Control |
| --- | --- |
| Select an object | Left click, or select it in the object tree |
| Move / rotate | `G` / `R`, or clickable handles |
| Choose an axis during manipulation | `X`, `Y`, `Z` |
| Enter an exact movement or rotation | Type millimetres or degrees |
| Confirm / cancel manipulation | `Enter` / `Esc` |
| Temporarily invert snapping | Hold `Ctrl` |
| Frame the selected object | `F` |
| Duplicate / delete | `Shift+D` / `Delete` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Shift+Z` |
| Save / open project | `Ctrl+S` / `Ctrl+O` |
| Orbit / pan / zoom | Right drag / middle drag / mouse wheel |

Dimension handles resize primitives. Automatic grid spacing adapts to the view;
the spacing is held fixed during a drag. Orientation relationships drive rotation:
edit their relative angles or remove the relationship to rotate freely.

## Run the application

The current desktop workflow is exercised on Windows. You need Rust/Cargo and a
working graphics adapter with storage-buffer support. From the repository root:

```powershell
cargo run --release
```

Open the **Project** section, enter an example's project path, and click **Open**.
Project units are explicit, with millimetres per scene unit used by STEP export.

| Example | Demonstrates |
| --- | --- |
| [Analytic mounting plate](examples/analytic-mount.fforge.json) | Primitive Booleans and constrained mounting holes |
| [Blended spheres](examples/blended-spheres.fforge.json) | Smooth union and a fitted curved STEP transition |
| [Tilted mounting plate](examples/tilted-mount.fforge.json) | Reference-frame placement, relative tilt, and rational blend patches |
| [Cut through a blend](examples/composed-mount.fforge.json) | Hard Booleans trimming an existing curved transition |
| [Rounded through-hole](examples/rounded-hole.fforge.json) | Smooth subtraction with quadratic roundovers on both plate faces |

## STEP export

STEP export constructs CAD boundary geometry from the operation graph. It does
not wrap the viewport's triangles in a STEP file. Export uses Open Cascade via
Python and writes STEP AP242 in millimetres.

The Python backend is optional for modelling and rendering. To set it up on
Windows:

```powershell
python -m venv target/step-venv
.\target\step-venv\Scripts\python.exe -m pip install cadquery-ocp-novtk
```

The application discovers this environment relative to its executable. Set
`FIELDFORGE_STEP_PYTHON` to select another Python executable. The Windows UI
provides **Export STEP** and an experimental **Curved STEP** option. Export is
also available from the command line:

```powershell
cargo run --release -- --export-step examples/analytic-mount.fforge.json target/analytic-mount.step
cargo run --release -- --export-curved-step examples/rounded-hole.fforge.json target/rounded-hole.step 0.01
```

The final argument in the curved command is the requested tolerance in
millimetres. Current export support includes analytic primitives and hard
Booleans, selected sphere and cylinder/plane smooth unions, perpendicular rounded
through-hole smooth subtraction, and hard Boolean composition of those curved
solids. Some families have exact constructions; others use tolerance-controlled
fitting. This is not a general conversion of every possible SDF model into STEP.

Exports validate CAD topology and STEP read-back before replacing the output
file. Curved exports report sampled accuracy checks, not a certified global
error bound. STEP carries the resulting boundary geometry; FieldForge's editable
operation graph and constraints stay in the project file.

See the detailed guides for [analytic STEP](docs/step-export.md),
[sphere blends](docs/curved-step.md), [boss/plate blends](docs/boss-step.md),
[tilted blend patches](docs/tilted-step.md),
[curved-solid composition](docs/composed-step.md), and
[rounded holes](docs/rounded-hole-step.md).

## Current scope

FieldForge is most useful today for exploring parts assembled from simple solids,
cuts, and smooth transitions. It does not yet provide a sketch-based feature
workflow or a general assembly constraint solver. Tilted smooth-subtraction
cutters, smoothly rounded blind recesses, arbitrary interacting blends, and
general implicit-to-NURBS reconstruction remain future work.

The viewport and exporter have separate limits: a shape that renders correctly
may not belong to a supported STEP family. Larger graphs can fall back to mesh
rendering, and difficult grazing rays or very small features still need further
rendering work. See the [rendering and geometry roadmap](docs/rendering-and-curved-booleans.md)
and [modelling MVP notes](docs/mvp-implementation.md).

## Development checks

FieldForge is written in Rust using Bevy and egui. Run the unit suite with:

```powershell
cargo test --offline
```

GPU checks require a graphics adapter and run explicitly:

```powershell
cargo test --offline gpu_field_parity_and_render_previews -- --ignored --nocapture
```

The Python scripts in `tests/` provide independent STEP round-trip checks. Run
them with the Python environment that contains Open Cascade, for example:

```powershell
.\target\step-venv\Scripts\python.exe tests/rounded_hole_step_roundtrip.py
```
