# Reference-relative placement

Position relationships can use **World axes** or **Reference axes**. In the
inspector, choose a reference, frame, X/Y/Z direction, object anchor, reference
anchor, and offset, then Preview or Apply position. World-origin references use
identity axes in either mode.

Reference axes rotate with the reference object. Min/max are projections of the
original primitive geometry onto the chosen axes, independent of tessellation
and mesh face IDs. A box reference's Y max is its top plane; a cylinder's local
Y axis is its centerline and Y min/max are its end planes. The object's own
min/max is projected onto the same axes: for a tilted cylinder it is the extreme
along that direction, rather than a named cylinder cap. Group bounds include
descendants. An Origin anchor uses the node origin, not the bounding-box center.

**Follow orientation, keep current tilt** records the object's current rotation
relative to the chosen reference. Edit the resulting relative X/Y/Z angles in
Relationships. **Match orientation** retains exact alignment. Rotation handles
remain locked while either orientation relationship drives the object; use its
relative angle fields or remove the relationship to rotate freely.

Enable **Reference handles** in the toolbar to align move arrows, plane handles,
and rotation rings with the selected object's first reference-axis position
relationship. The viewport names this frame and draws its reference axes. With
no such relationship it uses World. Dimension handles continue to use the shape's
own axes. Relationship offset labels always drag in their own relationship's
frame, even when the toolbar uses world handles.

G/R, X/Y/Z, typed values, Enter, Escape, and Ctrl snapping work with the displayed
frame. The frame and grid interval stay fixed for each drag. Moving a driven
object updates its offsets by projecting the world movement into each driving
frame. Inspector position values still show world coordinates. Mixed reference
frames are allowed when their driven directions are independent; parallel or
nearly parallel directions are rejected. There is at most one position driver
per X/Y/Z slot and one orientation driver per object.

Projects remain version 1. Position relationships without a `frame` field load
as World; the legacy `Orientation` variant still means exact alignment. New
relative orientations serialize a quaternion offset. Undo/redo and Escape
snapshots preserve all relationship data.

## Acceptance workflow

Open `examples/tilted-mount.fforge.json` through the Project path field. The boss
origin is 1 mm above the plate's local top plane, with a -20-degree Z tilt. The
two hole cutters are offset -28/+28 mm on plate X and match its orientation.

1. Select the plate; resize, translate, and rotate it. Boss and cutters follow.
2. Select the boss and enable Reference handles. Drag Y or the reference Y gap
   label; the gap changes along the plate normal. X/Z remain attached.
3. Try G, Y, a typed distance, and Enter. Ctrl toggles snapping during a drag.
4. Escape restores the starting pose and offsets. Undo/redo restores a complete
   completed edit. Save/reopen preserves placement and relative tilt.
5. Export curved STEP within the documented plate/boss/hole clearance limits.

Automated Rust tests cover resize/translation/rotation, projected anchors,
offset edits, cancel snapshot restoration, undo/redo, serialization, legacy
loading, mixed frames, and atomic rejection. The tilted STEP integration suite
also rotates/translates only the plate with all relationships enabled, checks
the imported solid against an independent field/normal/volume calculation, and
retains relationships under nested parent transforms. Physical pointer/keyboard
interaction and a separate CAD application's importer require native checks.
