use crate::editor::{self, Anchor, ConstraintFrame, Document, Editor, Relation, RelationKind};
use crate::scene::inputs::components::{Main3DCameraMarker, OrbitCamera};
use crate::scene::tesselate::{
    resources::PrimitiveType, shapes::BooleanOperation, RegenerateSceneEvent,
};
use bevy::prelude::*;
use bevy::render::camera::Viewport;
use bevy::window::PrimaryWindow;
use bevy_egui::{egui, EguiContexts};
use resources::{Tree, TreeNode};
pub mod resources;
#[cfg(windows)]
mod step_export;
pub mod viewport;
#[derive(Default, Resource)]
pub struct OccupiedScreenSpace {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EditorUiSet;
pub struct UiPlugin;
impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Tree::new("Model"))
            .init_resource::<Editor>()
            .init_resource::<viewport::ViewportState>()
            .add_systems(Update, editor_ui.in_set(EditorUiSet));
    }
}
fn shape_menu(ui: &mut egui::Ui, label: &str, tree: &mut Tree, e: &mut Editor, parent: u64) {
    ui.menu_button(label, |ui| {
        for kind in PrimitiveType::iter() {
            let name = if kind == PrimitiveType::None {
                "Group".into()
            } else {
                format!("{kind:?}")
            };
            if ui.button(&name).clicked() {
                let n = TreeNode {
                    name,
                    primitive_type: kind,
                    ..default()
                };
                e.selected = Some(n.id);
                tree.root.find_mut(parent).unwrap().add_child(n);
                e.status = "Shape added. Drag a handle, or press G / R".into();
                ui.close_menu();
            }
        }
    });
}
fn tree_row(ui: &mut egui::Ui, n: &mut TreeNode, selected: &mut Option<u64>) {
    ui.push_id(n.id, |ui| {
        ui.horizontal(|ui| {
            if !n.children.is_empty() {
                if ui
                    .small_button(if n.collapsed { ">" } else { "v" })
                    .clicked()
                {
                    n.collapsed = !n.collapsed;
                }
            } else {
                ui.add_space(20.);
            }
            if ui
                .selectable_label(*selected == Some(n.id), &n.name)
                .clicked()
            {
                *selected = Some(n.id);
            }
        });
        if !n.collapsed {
            ui.indent("children", |ui| {
                for c in &mut n.children {
                    tree_row(ui, c, selected);
                }
            });
        }
    });
}
fn number(ui: &mut egui::Ui, label: &str, value: &mut f32, positive: bool, scale: f32) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        let mut display = *value * scale;
        let mut input = egui::DragValue::new(&mut display).speed(0.1).suffix(" mm");
        if positive {
            input = input.range(0.001 * scale..=1000000. * scale);
        }
        if ui.add(input).changed() && display.is_finite() {
            *value = display / scale;
            true
        } else {
            false
        }
    })
    .inner
}
fn anchor_combo(ui: &mut egui::Ui, label: &str, value: &mut Anchor) {
    egui::ComboBox::from_id_source(label)
        .selected_text(format!("{label}: {}", value.label()))
        .show_ui(ui, |ui| {
            for a in Anchor::ALL {
                ui.selectable_value(value, a, a.label());
            }
        });
}
fn inspector(ui: &mut egui::Ui, tree: &mut Tree, e: &mut Editor) {
    let Some(id) = e.selected.filter(|id| tree.root.find(*id).is_some()) else {
        ui.label("Select an object in the view or tree.");
        return;
    };
    let units = e.millimetres_per_unit;
    ui.heading("Object");
    let n = tree.root.find_mut(id).unwrap();
    ui.text_edit_singleline(&mut n.name);
    egui::ComboBox::from_id_source("kind")
        .selected_text(format!("{:?}", n.primitive_type))
        .show_ui(ui, |ui| {
            for kind in PrimitiveType::iter() {
                ui.selectable_value(&mut n.primitive_type, kind, format!("{kind:?}"));
            }
        });
    ui.separator();
    ui.label("Dimensions");
    match n.primitive_type {
        PrimitiveType::Sphere => {
            number(ui, "Radius", &mut n.dimensions.sphere_radius, true, units);
        }
        PrimitiveType::Cylinder => {
            number(ui, "Radius", &mut n.dimensions.cylinder_radius, true, units);
            number(
                ui,
                "Height (Y)",
                &mut n.dimensions.cylinder_height,
                true,
                units,
            );
        }
        PrimitiveType::Cuboid | PrimitiveType::Wedge => {
            for i in 0..3 {
                number(
                    ui,
                    ["Width (X)", "Height (Y)", "Depth (Z)"][i],
                    &mut n.dimensions.size[i],
                    true,
                    units,
                );
            }
        }
        PrimitiveType::Pyramid => {
            number(ui, "Base width", &mut n.dimensions.size[0], true, units);
            n.dimensions.size[2] = n.dimensions.size[0];
            number(ui, "Height (Y)", &mut n.dimensions.size[1], true, units);
        }
        PrimitiveType::None => {
            ui.label("Group of operands");
        }
    }
    ui.separator();
    ui.label("Combine children");
    egui::ComboBox::from_id_source("operation").selected_text(n.operation.label()).show_ui(ui,|ui| {for (op,label) in BooleanOperation::EDITOR_OPTIONS {ui.selectable_value(&mut n.operation,op,label);}}).response.on_hover_text("Starts with this shape (or first child of a group), then combines children in tree order.");
    if n.operation.is_smooth() {
        let mut v = n.blend_radius as f32;
        if number(ui, "Blend radius", &mut v, true, units) {
            n.blend_radius = v as f64;
        }
    }
    shape_menu(ui, "Add child / cutter", tree, e, id);
    ui.separator();
    ui.label("Position - world axes");
    let world = tree.root.world_transform(id).unwrap();
    let mut p = world.translation;
    for i in 0..3 {
        let driven = e.relations.iter().any(|r| {
            r.object == id && matches!(r.kind,RelationKind::Position {axis,..} if axis==i)
        });
        number(
            ui,
            if driven {
                ["X (driven)", "Y (driven)", "Z (driven)"][i]
            } else {
                ["X", "Y", "Z"][i]
            },
            &mut p[i],
            false,
            units,
        );
    }
    if p != world.translation {
        editor::translate(tree, &mut e.relations, id, p - world.translation);
    }
    ui.label("Rotation - degrees");
    let locked = e
        .relations
        .iter()
        .any(|r| r.object == id && r.kind.is_orientation());
    let (x, y, z) = world.rotation.to_euler(EulerRot::XYZ);
    let mut angles = [x.to_degrees(), y.to_degrees(), z.to_degrees()];
    let mut changed = false;
    ui.add_enabled_ui(!locked, |ui| {
        for i in 0..3 {
            ui.horizontal(|ui| {
                ui.label(["X", "Y", "Z"][i]);
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut angles[i])
                            .speed(1.)
                            .suffix(" deg"),
                    )
                    .changed();
            });
        }
    });
    if changed && angles.iter().all(|a| a.is_finite()) {
        editor::set_world_pose(
            tree,
            id,
            p,
            Quat::from_euler(
                EulerRot::XYZ,
                angles[0].to_radians(),
                angles[1].to_radians(),
                angles[2].to_radians(),
            ),
        );
    }
    if locked {
        ui.label("Orientation follows a reference.");
    }
    ui.separator();
    ui.heading("Relationships");
    let mut remove = None;
    for (index, r) in e
        .relations
        .iter_mut()
        .enumerate()
        .filter(|(_, r)| r.object == id)
    {
        ui.push_id(index, |ui| {
            let reference = r
                .reference
                .and_then(|id| tree.root.find(id))
                .map(|n| n.name.as_str())
                .unwrap_or("World");
            ui.horizontal(|ui| {
                ui.label(reference);
                if ui.small_button("Remove").clicked() {
                    remove = Some(index);
                }
            });
            match &mut r.kind {
                RelationKind::Position {
                    axis,
                    own,
                    target,
                    offset,
                    frame,
                } => {
                    ui.small(format!(
                        "{} / {}: {} to {}",
                        frame.label(),
                        ["X", "Y", "Z"][*axis],
                        own.label(),
                        target.label()
                    ));
                    number(ui, "Offset", offset, false, units);
                }
                RelationKind::Orientation => {
                    ui.small("Match orientation");
                }
                RelationKind::RelativeOrientation { offset } => {
                    ui.small("Rotation relative to reference");
                    let (x, y, z) = Quat::from_array(*offset)
                        .normalize()
                        .to_euler(EulerRot::XYZ);
                    let mut angles = [x.to_degrees(), y.to_degrees(), z.to_degrees()];
                    let mut changed = false;
                    for (i, value) in angles.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(["X", "Y", "Z"][i]);
                            changed |= ui
                                .add(egui::DragValue::new(value).speed(0.5).suffix(" deg"))
                                .changed();
                        });
                    }
                    if changed && angles.iter().all(|v| v.is_finite()) {
                        *offset = Quat::from_euler(
                            EulerRot::XYZ,
                            angles[0].to_radians(),
                            angles[1].to_radians(),
                            angles[2].to_radians(),
                        )
                        .to_array();
                    }
                }
            }
        });
    }
    if let Some(index) = remove {
        e.relations.remove(index);
    }
    ui.collapsing("Add / replace relationship",|ui| {
  let name=e.relation_reference.and_then(|id|tree.root.find(id)).map(|n|n.name.clone()).unwrap_or("World origin / planes".into());
  egui::ComboBox::from_id_source("reference").selected_text(name).show_ui(ui,|ui| {
   ui.selectable_value(&mut e.relation_reference,None,"World origin / planes");
   for other in tree.root.ids().into_iter().filter(|other|*other!=id) {ui.selectable_value(&mut e.relation_reference,Some(other),&tree.root.find(other).unwrap().name);}
  });
  if ui.selectable_label(e.reference_pick,"Pick reference in 3D view").clicked() {e.reference_pick=!e.reference_pick;}
  ui.horizontal(|ui| { ui.selectable_value(&mut e.relation_frame,ConstraintFrame::World,"World axes"); ui.selectable_value(&mut e.relation_frame,ConstraintFrame::Reference,"Reference axes"); });
  ui.horizontal(|ui| {for i in 0..3 {ui.selectable_value(&mut e.relation_axis,i,["X","Y","Z"][i]);}});
  anchor_combo(ui,"Object",&mut e.relation_own);anchor_combo(ui,"Reference",&mut e.relation_target);ui.small("Min/max are primitive bounds projected onto the chosen axes. Reference Y max selects a box top plane.");number(ui,"Gap / offset",&mut e.relation_offset,false,units);
  ui.horizontal(|ui| {
   if ui.button("Preview").clicked() {
    let mut preview=tree.clone();let mut rs=e.relations.clone();rs.retain(|r|!(r.object==id && matches!(r.kind,RelationKind::Position {axis,..} if axis==e.relation_axis)));
    rs.push(Relation {object:id,reference:e.relation_reference,kind:RelationKind::Position {frame:e.relation_frame,axis:e.relation_axis,own:e.relation_own,target:e.relation_target,offset:e.relation_offset}});
    e.status=match editor::resolve(&mut preview,&rs) {Ok(())=>{let p=preview.root.world_transform(id).unwrap().translation*units;format!("Preview: X {:.3}, Y {:.3}, Z {:.3} mm",p.x,p.y,p.z)},Err(err)=>err};
   }
   if ui.button("Apply position").clicked() {
    let relation=Relation {object:id,reference:e.relation_reference,kind:RelationKind::Position {frame:e.relation_frame,axis:e.relation_axis,own:e.relation_own,target:e.relation_target,offset:e.relation_offset}};
    e.status=match e.add_relation(tree,relation) {Ok(())=>"Position relationship applied".into(),Err(err)=>err};
   }
  });
  if ui.button("Match orientation").clicked() {let r=Relation {object:id,reference:e.relation_reference,kind:RelationKind::Orientation};e.status=match e.add_relation(tree,r) {Ok(())=>"Orientation relationship applied".into(),Err(err)=>err};}
  if ui.button("Follow orientation, keep current tilt").clicked() {
    let reference=e.relation_reference.and_then(|id|tree.root.world_transform(id)).map(|t|t.rotation).unwrap_or(Quat::IDENTITY);
    let offset=(reference.inverse()*tree.root.world_transform(id).unwrap().rotation).to_array();
    let r=Relation {object:id,reference:e.relation_reference,kind:RelationKind::RelativeOrientation {offset}};
    e.status=match e.add_relation(tree,r) {Ok(())=>"Relative orientation applied; edit tilt above".into(),Err(err)=>err};
  }
 });
    ui.separator();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(id != tree.root.id, egui::Button::new("Duplicate"))
            .clicked()
        {
            e.duplicate(tree);
        }
        if ui
            .add_enabled(id != tree.root.id, egui::Button::new("Delete"))
            .clicked()
        {
            e.delete_selected(tree);
        }
    });
}
fn save(tree: &Tree, e: &mut Editor) {
    let result = (|| -> Result<(), String> {
        let doc = Document::capture(tree, e);
        Document::parse(&doc.fingerprint())?;
        let path = std::path::PathBuf::from(&e.path);
        let temp = path.with_extension("fforge.tmp");
        std::fs::write(
            &temp,
            serde_json::to_string_pretty(&doc).map_err(|err| err.to_string())?,
        )
        .map_err(|err| err.to_string())?;
        std::fs::rename(&temp, &path).map_err(|err| err.to_string())?;
        Ok(())
    })();
    e.status = match result {
        Ok(()) => format!("Saved {}", e.path),
        Err(err) => format!("Save failed: {err}"),
    };
}
fn open(tree: &mut Tree, e: &mut Editor) {
    let result = (|| -> Result<Document, String> {
        if std::fs::metadata(&e.path)
            .map_err(|err| err.to_string())?
            .len()
            > 10_000_000
        {
            return Err("Project exceeds 10 MB".into());
        }
        Document::parse(&std::fs::read_to_string(&e.path).map_err(|err| err.to_string())?)
    })();
    match result {
        Ok(doc) => {
            doc.restore(tree, e);
            e.selected = None;
            e.status = format!("Opened {}", e.path);
        }
        Err(err) => e.status = format!("Open failed: {err}"),
    }
}
fn set_view(direction: Vec3, camera: &mut Transform, orbit: &OrbitCamera) {
    let up = if direction.normalize().dot(Vec3::Y).abs() > 0.99 {
        Vec3::NEG_Z
    } else {
        Vec3::Y
    };
    *camera = Transform::from_translation(orbit.target + direction.normalize() * orbit.distance)
        .looking_at(orbit.target, up);
}
#[allow(clippy::too_many_arguments)]
fn editor_ui(
    mut contexts: EguiContexts,
    mut occupied: ResMut<OccupiedScreenSpace>,
    mut tree: ResMut<Tree>,
    mut e: ResMut<Editor>,
    mut state: ResMut<viewport::ViewportState>,
    mut renderer: ResMut<crate::scene::sdf::ViewportRender>,
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    mut camera_query: Query<
        (
            &mut Camera,
            &mut Transform,
            &mut OrbitCamera,
            &mut Projection,
        ),
        With<Main3DCameraMarker>,
    >,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut regenerate: EventWriter<RegenerateSceneEvent>,
    #[cfg(windows)] mut export: Local<step_export::StepExportPanel>,
    #[cfg(windows)] export_window: Query<&bevy::window::RawHandleWrapper, With<PrimaryWindow>>,
    #[cfg(windows)] event_loop: NonSend<bevy::winit::EventLoopProxy<bevy::winit::WakeUp>>,
) {
    let Some(ctx) = contexts.try_ctx_mut() else {
        return;
    };
    let Ok(window) = windows.get_single() else {
        return;
    };
    let Ok((mut camera, mut camera_transform, mut orbit, mut projection)) =
        camera_query.get_single_mut()
    else {
        return;
    };
    let before = Document::capture(&tree, &e);
    let fingerprint = before.fingerprint();
    let mut history_action = false;
    let active = state.active();
    let mut export_requested = false;
    egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
        ui.add_enabled_ui(!active, |ui| {
            ui.horizontal(|ui| {
                ui.strong("FieldForge");
                let root = tree.root.id;
                shape_menu(ui, "+ Add shape", &mut tree, &mut e, root);
                if ui
                    .add_enabled(!e.undo.is_empty(), egui::Button::new("Undo"))
                    .clicked()
                {
                    e.undo(&mut tree);
                    history_action = true;
                }
                if ui
                    .add_enabled(!e.redo.is_empty(), egui::Button::new("Redo"))
                    .clicked()
                {
                    e.redo(&mut tree);
                    history_action = true;
                }
                ui.separator();
                ui.selectable_value(&mut state.tool, viewport::Tool::Move, "Move - G");
                ui.selectable_value(&mut state.tool, viewport::Tool::Rotate, "Rotate - R");
                ui.selectable_value(&mut state.tool, viewport::Tool::Size, "Dimensions");
                ui.checkbox(&mut state.reference_axes, "Reference handles").on_hover_text("Move and rotate along the selected object's first reference-axis relationship. X/Y/Z use these axes too.");
                ui.separator();
                ui.toggle_value(&mut e.grid.enabled, "Snap");
                ui.checkbox(&mut e.grid.automatic, "Auto grid");
                if !e.grid.automatic {
                    let units = e.millimetres_per_unit;
                    number(ui, "Step", &mut e.grid.step, true, units);
                }
            });
        });
    });
    egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
        ui.label(&e.status);
    });
    egui::SidePanel::left("objects").default_width(205.).width_range(160.0..=340.).show(ctx,|ui| {ui.add_enabled_ui(!active,|ui| {
  ui.heading("Objects");let mut selected=e.selected;
  ui.horizontal(|ui| { ui.selectable_value(&mut renderer.mode,crate::scene::sdf::ViewMode::Implicit,"Direct surface"); ui.selectable_value(&mut renderer.mode,crate::scene::sdf::ViewMode::Mesh,"Mesh"); });
  if renderer.mode==crate::scene::sdf::ViewMode::Implicit { egui::ComboBox::from_id_source("surface_debug").selected_text(["Studio", "Normals", "Tracing cost"][renderer.diagnostic as usize]).show_ui(ui,|ui| { for (i,label) in ["Studio", "Normals", "Tracing cost"].into_iter().enumerate() { ui.selectable_value(&mut renderer.diagnostic,i as u32,label); } }); }
  ui.small(&renderer.message);
  if let Some(milliseconds)=diagnostics.get(&bevy::diagnostic::FrameTimeDiagnosticsPlugin::FRAME_TIME).and_then(|d|d.smoothed()) {ui.small(format!("{milliseconds:.1} ms / frame"));}
  egui::ScrollArea::vertical().id_source("tree_scroll").max_height((ui.available_height()-250.).max(100.)).show(ui,|ui| {tree_row(ui,&mut tree.root,&mut selected);});e.selected=selected;
  ui.separator();ui.checkbox(&mut e.show_operands,"Show operand outlines");
  ui.checkbox(&mut state.show_blend_regions,"Highlight STEP blend regions");
  ui.collapsing("Project",|ui| {ui.label("Project file path");ui.text_edit_singleline(&mut e.path);ui.horizontal(|ui| {if ui.button("Save").clicked() {save(&tree,&mut e);}if ui.button("Open").clicked() {open(&mut tree,&mut e);}});ui.label("Millimetres per scene unit");ui.add(egui::DragValue::new(&mut e.millimetres_per_unit).range(0.0001..=10000.).speed(0.1));});
  #[cfg(windows)] {ui.separator();export.set_scale(e.millimetres_per_unit as f64);export_requested=export.show(ui);}
  ui.collapsing("Controls",|ui| {ui.label("Left click: select\nG / R: move / rotate\nX / Y / Z: choose axis\nType: exact mm / degrees\nEnter: confirm / Esc: cancel\nCtrl: invert snapping\nShift+D: duplicate\nDelete: remove / F: frame\nCtrl+S / O: save / open\nRight drag: orbit\nMiddle drag: pan / Wheel: zoom");});
 });});
    egui::SidePanel::right("inspector")
        .default_width(285.)
        .width_range(240.0..=400.)
        .show(ctx, |ui| {
            ui.add_enabled_ui(!active, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    inspector(ui, &mut tree, &mut e);
                });
            });
        });
    let rect = ctx.available_rect();
    occupied.left = rect.left();
    occupied.top = rect.top();
    occupied.right = window.width() - rect.right();
    occupied.bottom = window.height() - rect.bottom();
    camera.viewport = Some(Viewport {
        physical_position: UVec2::new(
            (rect.left() * window.scale_factor()) as u32,
            (rect.top() * window.scale_factor()) as u32,
        ),
        physical_size: UVec2::new(
            (rect.width() * window.scale_factor()).max(1.) as u32,
            (rect.height() * window.scale_factor()).max(1.) as u32,
        ),
        ..default()
    });
    if !active && !ctx.wants_keyboard_input() {
        let keys = ctx.input(|i| i.clone());
        if keys.modifiers.ctrl && keys.key_pressed(egui::Key::Z) {
            if keys.modifiers.shift {
                e.redo(&mut tree);
            } else {
                e.undo(&mut tree);
            }
            history_action = true;
        }
        if keys.modifiers.ctrl && keys.key_pressed(egui::Key::S) {
            save(&tree, &mut e);
        }
        if keys.modifiers.ctrl && keys.key_pressed(egui::Key::O) {
            open(&mut tree, &mut e);
        }
        if keys.modifiers.shift && keys.key_pressed(egui::Key::D) {
            e.duplicate(&mut tree);
        }
        if keys.key_pressed(egui::Key::Delete) {
            e.delete_selected(&mut tree);
        }
        if keys.key_pressed(egui::Key::F) {
            if let Some(id) = e.selected {
                let (min, max) = editor::bounds(&tree.root, id);
                orbit.target = (min + max) / 2.;
                orbit.distance = ((max - min).length() * 1.8).max(2.);
                let dir = camera_transform.translation - orbit.target;
                set_view(dir, &mut camera_transform, &orbit);
                if let Projection::Orthographic(p) = projection.as_mut() {
                    p.scale = orbit.distance;
                }
            }
        }
    }
    if let Err(err) = editor::resolve(&mut tree, &e.relations) {
        e.status = err;
    }
    if !active
        && !history_action
        && fingerprint != Document::capture(&tree, &e).fingerprint()
        && e.pending_edit.is_none()
    {
        e.pending_edit = Some(before);
    }
    if history_action {
        e.pending_edit = None;
    }
    if !active && !ctx.input(|i| i.pointer.any_down()) && !ctx.wants_keyboard_input() {
        if let Some(before) = e.pending_edit.take() {
            if before.fingerprint() != Document::capture(&tree, &e).fingerprint() {
                e.commit(before);
            }
        }
    }
    #[cfg(windows)]
    let preview_tolerance = export.preview_tolerance();
    #[cfg(not(windows))]
    let preview_tolerance = 0.01;
    #[cfg(windows)]
    {
        state.last_export_quality = export.quality_label();
    }
    if state.show_blend_regions {
        let signature = format!(
            "{}:{preview_tolerance}",
            Document::capture(&tree, &e).fingerprint()
        );
        if signature != state.preview_signature {
            state.preview_signature = signature;
            match crate::step_export::blend_guides(
                &tree,
                e.millimetres_per_unit as f64,
                preview_tolerance,
            ) {
                Ok((guides, hint)) => {
                    state.blend_guides = guides;
                    state.preview_hint = hint;
                }
                Err(error) => {
                    state.blend_guides.clear();
                    state.preview_hint = format!("STEP region unavailable: {error}");
                }
            }
        }
    }
    egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx,|ui| {
  let origin=ui.max_rect().min;
  egui::Area::new(egui::Id::new("views")).fixed_pos(origin+egui::vec2(12.,12.)).show(ctx,|ui| {ui.add_enabled_ui(!state.active(),|ui| {ui.horizontal(|ui| {
   for (label,dir) in [("Front",Vec3::Z),("Top",Vec3::Y),("Side",Vec3::X),("Iso",Vec3::new(1.,0.8,1.))] {if ui.button(label).clicked() {if label=="Iso" {*projection=Projection::Perspective(default());}else{*projection=Projection::Orthographic(OrthographicProjection {scale:orbit.distance,scaling_mode:bevy::render::camera::ScalingMode::FixedVertical(1.),..OrthographicProjection::default()});}set_view(dir,&mut camera_transform,&orbit);}}
  });});});
  viewport::show(ui,&camera,&camera_transform,&mut tree,&mut e,&mut state);
 });
    if fingerprint != Document::capture(&tree, &e).fingerprint() {
        regenerate.send(RegenerateSceneEvent);
    }
    #[cfg(windows)]
    if export_requested {
        export.start(&tree, export_window.get_single().ok(), &event_loop);
        ctx.request_repaint();
    }
}
