# Direct rendering and composable curved Booleans

## Architecture and first milestone

The saved operation graph is authoritative. Resolved geometry feeds a CPU field,
GPU viewport, optional mesh generation, and a CAD construction/export backend.
Viewport pixel precision and STEP tolerances are separate controls.

The first implementation makes Direct surface the default viewport. The Objects
panel can switch to Mesh for comparison. Studio, Normals, and Tracing cost views
help inspect shading and expensive rays. The frame-time display measures the
application frame, not an isolated GPU timestamp or a guaranteed frame rate.

`src/scene/sdf` compiles the ordered graph into postfix instructions. Transforms
are rigid and each primitive is evaluated in its own local frame. Empty groups,
Ignore children, sequential subtraction, XOR, and the existing polynomial smooth
operators keep their CPU semantics. Shader field functions are checked against
the CPU implementation rather than assuming equivalent implementations agree.

All current primitive fields are exact distances or 1-Lipschitz distance bounds.
The wedge and pyramid use maxima of normalized planes. Rigid transforms,
min/max/negation, and the convex derivative weights of the polynomial smooth-min
preserve the bound. Sphere tracing uses 90% of the absolute field value; this
also supports rays whose near plane starts inside a solid. Future deformations
or scale operations must supply a new conservative bound before being enabled.

Rays are clipped to conservative scene bounds. The hit threshold is 0.15 world
pixels with a scene-relative floating-point floor. Three safeguarded local
Newton steps can refine depth; they must reduce residual and stay in the ray
interval. Normals come from the complete field. The fullscreen material writes
reverse-Z fragment depth and respects the camera viewport, including offsets.
Studio shading adds fill/specular light and four ambient-occlusion probes. FXAA
smooths screen edges without tracing a full set of supersamples.

Graph buffers update when the scene or renderer changes. Direct mode does not
schedule CPU tessellation, and hides/discards obsolete mesh results. Mesh mode
retains the asynchronous tessellator. Switching or editing cannot apply stale
mesh revisions over the direct view.

Initial limits are 256 instructions, 64 stack values, and 256 ray steps. Graphs
over the compilation limits use Mesh and display the reason. A difficult ray
that exhausts its step budget is discarded; grazing silhouettes, tiny features,
and long complicated blends still need further robustness/performance work.
GPU storage buffers and a working graphics adapter are required. The initial
Mesh switch is available for comparison and graph-limit fallback; automatic
recovery from device loss or shader compilation failure is not implemented.

## Validation

```powershell
cargo test --locked --offline
cargo test --locked --offline gpu_field_parity_and_render_previews -- --ignored --nocapture
```

The explicit GPU test runs without a native window. It compares all primitives
and Boolean operators under nested transforms, including active curved regions,
then writes perspective and orthographic previews under `target/sdf-previews`.
Depth samples are unprojected and checked against the CPU surface using the
pixel-relative hit contract. An integration check compiles the real imported
Bevy material, reads its rendered image with an offset viewport and FXAA, and
checks renderer switching and deletion. A separate mesh-system test checks that
direct mode skips tessellation and that returning to Mesh produces geometry.

Native pointer/keyboard usability and representative high-resolution frame times
still need interactive review. Correctness tests are not a performance promise.

## Next rendering work

1. Establish frame-time distributions at 1080p on the target GPU for the mounting
   plate, sphere blends, nested cuts, and a larger assembly. Separate graph
   compilation/upload cost from steady camera movement and geometry dragging.
2. Reduce cost with analytic gradients and cached camera-relative transforms;
   keep CPU/GPU parity probes, thin holes, close-up edges, and inside-camera tests.
3. Add interaction-driven render resolution with full resolution when still.
   Invalidate any accumulated image on geometry, camera, viewport, or display
   changes, so no temporal trails persist while modelling.
4. Add operation-aware subtree bounds or spatial evaluation caches only where
   profiling justifies them. Never cull subtraction/intersection operands using
   a naive union-only bounding test. Bounds must include smooth transition growth.
5. Improve grazing-ray convergence and silhouette coverage before adding costly
   shadows or reflective effects. Compare against mesh and CPU reference images.

## Curved Boolean implementation sequence

The rendering change does not change STEP geometry. The next geometry milestone
is composability of existing curved constructions, not another whole-model
special case.

1. Refactor curved recognizers into subtree builders that return a CAD solid,
   source graph identity, representation/accuracy metadata, and validation probes.
   Leave analytic primitive construction and transforms shared with the existing
   exporter. Cache by geometry and tolerance, not viewport resolution.
2. Traverse the remaining graph in its original operation order and apply hard
   Fuse/Common/Cut/XOR to the resulting solids. Preserve analytic surfaces and
   exact rational patches where the kernel permits; intersection trim curves
   may require numerical approximation. Do not label every resulting edge exact.
3. Validate complete output against the complete original field. After trimming,
   probes must be filtered/classified against the surviving boundaries; old
   untrimmed patch counts cannot remain fixed assertions. Check topology, seams,
   shell closure, units, read-back deviation, and destination preservation.
4. Acceptance: a cylindrical bore intersects the tilted boss's curved transition;
   a supported sphere blend is cut by a box; two supported curved bodies are
   combined; nested transformed versions export; reimported solids accept a
   further CAD Boolean. Include tangent/coincident and rejected-invalid cases.
5. Extend cylinder/plane smooth subtraction and intersection using offset-surface
   intersection families. Derive and validate each topology separately; changing
   signs in a field formula alone does not establish a valid trimmed CAD shell.
6. General smooth transitions need region classification, shared boundary curves,
   adaptively fitted surface patches with tangent constraints, trimming, sewing,
   and complete-field validation. Use explicit requested tolerances and report
   sampled measurements honestly. Keep exact constructions for supported families;
   arbitrary implicit surfaces cannot generally be promised as finite exact NURBS.

Keep the current polynomial blend law. It already permits the tilted boss's exact
rational patches, and replacing it would change saved models without resolving
general trimming or interacting-blend topology.

## Composable curved solids: implemented milestone

Curved STEP now recursively builds supported curved subtrees inside hard Boolean
graphs. Union, Difference, Intersection, and XOR can combine analytic operands,
the supported sphere blend, and the supported cylinder/plane blend. Rigid parent
transforms and units remain in their original graph order. Existing successful
whole-model exports retain their specialized representation and reports.

See [composed curved STEP](composed-step.md) and open
`examples/composed-mount.fforge.json` for a bore crossing the tilted transition.
Smooth operations between already-blended bodies and general surface fitting
remain future work. The original polynomial blend law is unchanged.

## First smooth-subtraction family

Perpendicular plate/cylinder SmoothDifference now exports a through-hole with
both rims rounded by the existing polynomial blend law. Each rim is an exact
quadratic surface of revolution and works as a composed CAD subtree. See
[rounded holes](rounded-hole-step.md). Tilted subtraction, blind recesses, and
general interacting blends remain future milestones.
