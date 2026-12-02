# Modelling interaction MVP

## Goal

Build, dimension, position, constrain, revise, save, and export a small compound
shape without calculating coordinates by hand. Preserve existing Boolean tools.

## Product decisions

- World coordinates use the existing Y-up convention. Document units default to
  millimetres; export uses the same explicit unit conversion.
- Selection is shared by the object tree, inspector, and viewport. Editable
  operand outlines remain available independently of the combined result.
- Dimensions belong to primitives, not arbitrary nonuniform transform scales.
- Position relationships support world or reference axes and semantic anchors
  (origin and primitive bounds planes). Boolean nesting is independent of the
  relationship graph. Relative orientation can preserve an attachment's tilt.
  Arbitrary face-to-face mating remains outside this MVP.
- A relation drives one translation axis, or an object's orientation. Other
  degrees of freedom remain editable. Each driven component has one owner.
  Dependencies are directional and acyclic, including transform parenting.
- Dragging a driven translation component changes its relation offset; locked
  orientation cannot silently break a relation. Removing a relation preserves
  the current pose. Deleting referenced objects removes affected relations and
  preserves surviving objects' world poses.
- Snapping defaults on. Ctrl inverts it only while held. Movement snaps deltas,
  preserving initial offsets. Placement starts on the world grid. Numeric input
  overrides snapping. Auto steps use 1/2/5 decades at the selected object's depth,
  with hysteresis; the step freezes for each interaction.
- Escape cancels a manipulation. A complete manipulation is one undo entry.
- Project files preserve geometry, IDs, relationships, units, and grid settings.

## Implementation order and acceptance

### 1. Model foundation

- Add primitive dimensions and stable lookup/world-transform helpers.
- Add an editor/document state separate from the geometry tree.
- Add snapshot transactions, undo/redo, validation, and versioned JSON files.
- Route both tessellation and STEP through the same dimensions.
- Verify dimension propagation, transforms, history, and file round trips.

### 2. Selection and manipulation

- Compact tree plus selected-object inspector; add, duplicate, delete.
- Ray picking against operand geometry, including cutters; selected outlines.
- World-axis move arrows, plane handles, rotation rings, dimension handles.
- G/R then X/Y/Z, exact numeric entry, Enter, Escape; F frames selection.
- Clickable orthographic/isometric views, origin, reference planes, grid.
- Gate camera and shortcuts against inspector/text focus.
- Verify tree/viewport selection sync, mouse and keyboard manipulation, cancel,
  one-step undo, rotated/nested objects, and hidden cutter selection.

### 3. Adaptive snapping

- Visible snap toggle, Auto/fixed interval, current interval readout.
- Estimate world-units-per-pixel at the selection depth; choose a 1/2/5 step.
- Freeze interval and starting pose during drag; Ctrl temporarily inverts snap.
- Verify decade boundaries, hysteresis, negative deltas, offset preservation,
  zoom behavior, modifier changes, and exact entry.

### 4. Relationships

- Per-axis center alignment, signed offsets, min/center/max bound alignment and
  gaps, plus orientation matching to the world or another object.
- Inspector workflow: select moving object, choose reference/anchors/axes,
  preview through resolved pose, apply; viewport reference-pick mode.
- Display/edit offsets in the viewport; driven-axis feedback in inspector.
- Resolve relationships before geometry generation; validate cycles and stale
  IDs before committing. Undo restores both geometry and relationships.
- Verify dependent updates on moving/resizing/rotating references, nested parent
  conversions, rejection without mutation, and deletion/duplication behavior.

### 5. Responsive integration and verification

- Keep operand/gizmo feedback immediate; generate compound mesh on a worker.
  Coalesce edits and discard stale results. Export uses the resolved document.
- Verify a box with a centered cylindrical cut: resize box, retain alignment,
  adjust constrained offset by dragging, cancel/undo, save/reopen, STEP export.
- Run Rust tests, formatting, compile checks, STEP round trip, and a native UI
  smoke test. Record actual coverage and any remaining limitations below.

## Outside this MVP

Sketches, general simultaneous constraint solving, arbitrary topology-based
face/edge references, tangency, assemblies, expression language, and new Boolean
operators. SDF smooth operations remain outside analytic STEP support; all current
primitives and ordinary Booleans have an analytic export path.

## Delivery notes

Implementation and verification results will be recorded here as work lands.

### Analytic STEP milestone

- All five current primitives export as analytic CAD solids, with ordinary
  Booleans, nested rigid transforms, and resolved document constraints.
- Export validates topology and closed shells, reimports the temporary STEP file,
  and checks solid count and volume before replacing the destination.
- Added a headless project-export command and a constrained mounting-plate example.
- Smooth SDF blends are rejected explicitly; reconstruction and CAD fillets are
  separate future milestones.
- See [STEP export](step-export.md) for supported features, setup, and verification.
- Verification completed: 11 Rust tests; the full STEP round-trip suite (including
  the mounting-plate example and analytic circular edges); formatting and diff
  whitespace checks. The example also exports successfully using automatic
  Python-environment discovery. Third-party CAD importer testing remains pending.

### Curved STEP prototype

- Corrected smooth union/intersection operand selection and added regression tests.
- Added experimental reconstruction of one two-sphere smooth union as two exact
  spherical caps and a B-spline-profile surface of revolution.
- Added adaptive reference sampling, positional and normal fit checks, measured
  error reporting, CLI/UI controls, and an editable example.
- Curved STEP read-back checks preserve destination files on failure. Independent
  integration tests compare imported geometry with the field and integrated volume.
- General blend patches remain future work. See [curved STEP](curved-step.md).

### Blended mounting plate

- Added a restricted perpendicular cylinder/box family with an exact quadratic
  Bézier profile, preserved analytic faces, and separate through mounting holes.
- Added a constraint-driven example and viewport blend-region/quality guides.
- Independent STEP tests cover field/normals/volume, dimension and constraint
  edits, units, nesting, rejection safety, and a downstream Open Cascade cut.
- See [blended mounting plate](boss-step.md) for supported layouts and limits.

### Tilted cylinder/plane patches

- Generalized the cylinder/plane blend to four exact rational biquadratic patches
  with shared-boundary, tangency, closed-shell, and read-back checks.
- Preserved analytic plate, cylinder, cap, and mounting-hole surfaces. Added tilt,
  cap/edge/hole-clearance validation and a constrained 20-degree example.
- Streamed the bundled backend through stdin to avoid Windows command-line limits.
- See [tilted STEP](tilted-step.md) for the derivation, supported scope, and checks.
- Verification completed: 19 Rust tests and all four STEP integration suites
  pass. Tilted coverage includes the primitive-parent editor layout, no-hole
  parts, seam checks, field/normals/volume agreement, and downstream CAD editing.
  Native UI and separate CAD-application importer checks remain pending.

### Reference-relative placement

- Added World/Reference position frames, primitive bounds projected onto those
  axes, and relative orientation offsets. Existing version-1 files retain their
  world-axis semantics and exact-match orientation relationships.
- Added reference-frame move/rotate handles, frame indicators, and offset-label
  dragging. Keyboard X/Y/Z and plane snapping use the same frozen drag frame.
- The tilted example now keeps boss and cutters attached when only the plate
  rotates/translates; the boss retains its 20-degree relative tilt.
- Mixed-frame directions solve together; dependent directions and cycles fail
  without partially applying transforms. Undo, cancel snapshots, and project
  serialization include the new relationship data.
- See [reference frames](reference-frames.md) for controls and acceptance checks.

### Direct implicit viewport

- Added a default GPU sphere-traced view, mesh fallback/switching, normals and
  tracing-cost views, and a live frame-time display.
- Compile the existing resolved graph into bounded postfix GPU instructions;
  preserve primitive origins, rigid transforms, Boolean order, and blend laws.
- Added perspective/orthographic rays, conservative bounds, pixel-relative hit
  precision, local hit refinement, depth output, studio shading, ambient
  occlusion, and FXAA. Direct mode skips CPU tessellation.
- Actual GPU tests compare CPU/WGSL fields and render offscreen images, validate
  depth against the source field, and read the real Bevy material framebuffer
  with a viewport offset. No desktop input automation is needed for these checks.
- Larger-scene acceleration and interaction-driven resolution remain future
  work. See [rendering and curved Booleans](rendering-and-curved-booleans.md).

### Composable curved STEP

- Added recursive supported curved subtrees inside hard Union/Difference/
  Intersection/XOR graphs, preserving transforms, units, and operand order.
- Added a constrained example with a bore crossing the tilted rational patches.
- Construction guides now traverse composed packets and name their pre-trim scope.
- Validate subtrees before trimming; validate the imported complete result with
  source-boundary distances and imported surface position/normal probes checked
  by the authoritative Rust field. Replace the destination only after all checks.
- See [composed curved STEP](composed-step.md) for scope, numerical limits, and tests.

### Rounded through-hole smooth subtraction

- Added the perpendicular box-minus-cylinder SmoothDifference family with two
  exact quadratic meridians, preserved plate planes and straight cylindrical bore.
- Added a constrained example and ten construction-guide rings covering both rims.
- Integrated the new family into hard Boolean composition, so outer cuts can
  trim the rounded rims. The existing GPU field and blend law are unchanged.
- Validate against the Rust field, exact profile tangents, closed-solid topology,
  STEP read-back, and an independent exact removed-volume integral.
- Blind recesses, tilted cutters, overlapping rims, and edge-reaching transitions
  are rejected. See [rounded holes](rounded-hole-step.md) for derivation and checks.
