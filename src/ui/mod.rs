use bevy::prelude::*;
pub mod resources;
#[cfg(windows)]
mod step_export;
use bevy::window::PrimaryWindow;
use bevy_egui::egui;
use bevy_egui::EguiContexts;
use resources::{Tree, TreeNode};

#[derive(Default, Resource)]
pub struct OccupiedScreenSpace {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

use crate::scene::inputs::components::Main3DCameraMarker;
use crate::scene::tesselate::resources::PrimitiveType;
use crate::scene::tesselate::shapes::BooleanOperation;
use crate::scene::tesselate::RegenerateSceneEvent;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, update_camera_transform_system)
            .insert_resource(Tree::new("Root"))
            .add_systems(Update, object_tree_editor);
    }
}

fn update_camera_transform_system(
    mut camera_query: Query<&mut Camera, With<Main3DCameraMarker>>,
    occupied_screen_space: Res<OccupiedScreenSpace>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    // Check if the camera query finds a camera
    let mut camera = match camera_query.get_single_mut() {
        Ok(camera) => camera,
        Err(_) => {
            eprintln!("No camera found with Main3DCameraMarker");
            return;
        }
    };

    // Check if the window query finds a primary window
    let window = match windows.get_single() {
        Ok(window) => window,
        Err(_) => {
            eprintln!("No primary window found");
            return;
        }
    };

    let left_taken = occupied_screen_space.left; // / window.width();
    let right_taken = occupied_screen_space.right; // / window.width();
    let top_taken = occupied_screen_space.top; // / window.height();
    let bottom_taken = occupied_screen_space.bottom; // / window.height();

    // let window = windows.single();
    let position_x = left_taken;
    let position_y = top_taken;

    if let Some(viewport) = &mut camera.viewport {
        viewport.physical_position.x = position_x as u32;
        viewport.physical_position.y = position_y as u32;
        viewport.physical_size.x = (window.width() - left_taken - right_taken) as u32;
        viewport.physical_size.y = (window.height() - top_taken - bottom_taken) as u32;
    }
}

fn object_tree_editor(
    mut regenerate_scene_event_writer: EventWriter<RegenerateSceneEvent>,
    mut contexts: EguiContexts,
    mut occupied_screen_space: ResMut<OccupiedScreenSpace>,
    mut distance_field_tree: ResMut<Tree>,
    #[cfg(windows)] mut step_export: Local<step_export::StepExportPanel>,
    #[cfg(windows)] export_window: Query<&bevy::window::RawHandleWrapper, With<PrimaryWindow>>,
    #[cfg(windows)] event_loop: NonSend<bevy::winit::EventLoopProxy<bevy::winit::WakeUp>>,
) {
    let Some(ctx) = contexts.try_ctx_mut() else {
        return;
    };

    let mut geometry_changed = false;
    let root = &mut distance_field_tree.root;
    #[cfg(windows)]
    let mut export_requested = false;
    occupied_screen_space.left = egui::SidePanel::left("left_panel")
        .resizable(true)
        .show(ctx, |ui| {
            #[cfg(windows)]
            {
                export_requested = step_export.show(ui);
                ui.separator();
            }
            ui.label("Object Tree");
            egui::ScrollArea::vertical().show(ui, |ui| {
                display_tree(ui, root, false, &mut geometry_changed);
            });
        })
        .response
        .rect
        .width();

    #[cfg(windows)]
    if export_requested {
        step_export.start(
            &distance_field_tree,
            export_window.get_single().ok(),
            &event_loop,
        );
        ctx.request_repaint();
    }

    if geometry_changed {
        regenerate_scene_event_writer.send(RegenerateSceneEvent);
    }
}

fn display_tree(
    ui: &mut egui::Ui,
    node: &mut TreeNode,
    can_delete: bool,
    geometry_changed: &mut bool,
) -> bool {
    ui.push_id(node.id, |ui| {
        ui.horizontal(|ui| {
            let arrow = if node.collapsed { "▶" } else { "▼" };
            if ui.button(arrow).clicked() {
                node.collapsed = !node.collapsed;
            }
            ui.label("Name:");
            ui.text_edit_singleline(&mut node.name);
        });

        if node.collapsed {
            return true;
        }
        if can_delete && ui.button("Delete").clicked() {
            *geometry_changed = true;
            return false;
        }

        let previous_primitive = node.primitive_type;
        egui::ComboBox::from_id_source("primitive")
            .selected_text(format!("{:?}", node.primitive_type))
            .show_ui(ui, |ui| {
                for primitive in PrimitiveType::iter() {
                    ui.selectable_value(
                        &mut node.primitive_type,
                        primitive,
                        format!("{primitive:?}"),
                    );
                }
            });
        *geometry_changed |= node.primitive_type != previous_primitive;

        let previous_operation = node.operation;
        ui.horizontal(|ui| {
            ui.label("Combine children");
            egui::ComboBox::from_id_source("boolean_operation")
                .selected_text(node.operation.label())
                .show_ui(ui, |ui| {
                    for (operation, label) in BooleanOperation::EDITOR_OPTIONS {
                        ui.selectable_value(&mut node.operation, operation, label);
                    }
                })
                .response
                .on_hover_text("Starts with this node's shape, or the first child in a group. Combines the remaining children in tree order.");
        });
        *geometry_changed |= node.operation != previous_operation;
        if node.operation.is_smooth() {
            ui.horizontal(|ui| {
                ui.label("Blend radius");
                let mut radius = node.blend_radius;
                if ui.add(egui::DragValue::new(&mut radius).range(0.0..=f64::MAX).speed(0.05)).changed()
                    && radius.is_finite()
                {
                    node.blend_radius = radius;
                    *geometry_changed = true;
                }
            });
        }

        ui.horizontal(|ui| {
            ui.label("Translation:");
            let translation = &mut node.transform.translation;
            for (value, prefix) in [
                (&mut translation.x, "x: "),
                (&mut translation.y, "y: "),
                (&mut translation.z, "z: "),
            ] {
                *geometry_changed |= ui
                    .add(egui::DragValue::new(value).speed(0.1).prefix(prefix))
                    .changed();
            }
        });

        let (mut yaw, mut pitch, mut roll) = node.transform.rotation.to_euler(EulerRot::YXZ);
        let rotation_changed = ui
            .horizontal(|ui| {
                ui.label("Rotation:");
                let mut changed = false;
                for (value, prefix) in [
                    (&mut yaw, "Yaw: "),
                    (&mut pitch, "Pitch: "),
                    (&mut roll, "Roll: "),
                ] {
                    changed |= ui
                        .add(egui::DragValue::new(value).speed(0.1).prefix(prefix))
                        .changed();
                }
                changed
            })
            .inner;
        if rotation_changed {
            node.transform.rotation = Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll);
            *geometry_changed = true;
        }

        let add_node = ui.button("Add Node").clicked();
        ui.separator();
        ui.indent("children", |ui| {
            node.children
                .retain_mut(|child| display_tree(ui, child, true, geometry_changed));
        });
        if add_node {
            node.add_child(TreeNode {
                name: "Sphere".into(),
                primitive_type: PrimitiveType::Sphere,
                ..default()
            });
            *geometry_changed = true;
        }
        true
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2};

    #[test]
    fn editor_controls_mark_geometry_changed() {
        let context = egui::Context::default();
        let mut tree = Tree::new("Root");
        let mut frame = |events| {
            let mut changed = false;
            let output = context.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 480.0))),
                    events,
                    ..default()
                },
                |context| {
                    egui::SidePanel::left("left_panel").show(context, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            display_tree(ui, &mut tree.root, false, &mut changed);
                        });
                    });
                },
            );
            (changed, output)
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };

        let (_, output) = frame(vec![]);
        let add = text_position(&output, "Add Node", 0);
        frame(vec![Event::PointerMoved(add), button(add, true)]);
        assert!(frame(vec![button(add, false)]).0);

        let (_, output) = frame(vec![]);
        let operation = text_position(&output, "Union", 0);
        frame(vec![
            Event::PointerMoved(operation),
            button(operation, true),
        ]);
        frame(vec![button(operation, false)]);
        let (_, output) = frame(vec![]);
        let difference = text_position(&output, "Difference", 0);
        frame(vec![
            Event::PointerMoved(difference),
            button(difference, true),
        ]);
        assert!(frame(vec![button(difference, false)]).0);

        for label in ["x: ", "Roll: "] {
            let (_, output) = frame(vec![]);
            let start = text_position(&output, label, 1);
            let end = start + Vec2::new(20.0, 0.0);
            frame(vec![Event::PointerMoved(start), button(start, true)]);
            assert!(frame(vec![Event::PointerMoved(end)]).0, "{label}");
            frame(vec![button(end, false)]);
        }

        let (_, output) = frame(vec![]);
        let delete = text_position(&output, "Delete", 0);
        frame(vec![Event::PointerMoved(delete), button(delete, true)]);
        assert!(frame(vec![button(delete, false)]).0);
        assert_eq!(tree.root.operation, BooleanOperation::Difference);
        assert!(tree.root.children.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn export_button_requests_an_export() {
        let context = egui::Context::default();
        let mut panel = step_export::StepExportPanel::default();
        let mut frame = |events| {
            let mut requested = false;
            let output = context.run(
                egui::RawInput {
                    events,
                    ..default()
                },
                |context| {
                    egui::CentralPanel::default().show(context, |ui| {
                        requested = panel.show(ui);
                    });
                },
            );
            (requested, output)
        };

        let (_, output) = frame(vec![]);
        let position = text_position(&output, "Export STEP", 0);
        let button_event = |pressed| Event::PointerButton {
            pos: position,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        assert!(!frame(vec![Event::PointerMoved(position), button_event(true)]).0);
        assert!(frame(vec![button_event(false)]).0);
    }

    fn text_position(output: &egui::FullOutput, label: &str, occurrence: usize) -> Pos2 {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with(label) => {
                    Some(text.pos + text.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .nth(occurrence)
            .unwrap_or_else(|| panic!("missing widget label {label}"))
    }
}
