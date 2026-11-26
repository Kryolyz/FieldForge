use bevy::prelude::*;
pub mod resources;
use bevy::window::PrimaryWindow;
use bevy_egui::egui::{self, Ui};
use bevy_egui::EguiContexts;
// use nalgebra::Point3;
use resources::{Tree, TreeNode};

#[derive(Default, Resource)]
pub struct OccupiedScreenSpace {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

use crate::scene::inputs::components::Main3DCameraMarker;
// use crate::scene::inputs::resources::CameraTarget;
use crate::scene::tesselate::resources::PrimitiveType;
use crate::scene::tesselate::RegenerateSceneEvent;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, update_camera_transform_system)
            .insert_resource(resources::Tree {
                root: resources::TreeNode {
                    name: "Root".to_string(),
                    collapsed: false,
                    children: vec![],
                    ..default()
                },
            })
            .add_systems(Update, ui_example_system);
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

fn ui_example_system(
    mut regenerate_scene_event_writer: EventWriter<RegenerateSceneEvent>,
    mut contexts: EguiContexts,
    mut occupied_screen_space: ResMut<OccupiedScreenSpace>,
    mut distance_field_tree: ResMut<Tree>,
) {
    // let ctx = contexts.try_ctx_mut();
    let ctx = match contexts.try_ctx_mut() {
        Some(ctx) => ctx,
        None => {
            eprintln!("EguiContexts is uninitialized. Expected during shutdown.");
            return;
        }
    };

    let mut do_trigger_regeneration = false;

    occupied_screen_space.left = egui::SidePanel::left("left_panel")
        .resizable(true)
        .show(ctx, |ui| {
            ui.label("Object Tree");

            // Display the tree structure
            display_tree(
                ui,
                &mut distance_field_tree.root,
                0,
                &mut do_trigger_regeneration,
            );

            ui.allocate_rect(ui.available_rect_before_wrap(), egui::Sense::hover());
        })
        .response
        .rect
        .width();

    if do_trigger_regeneration {
        let event = RegenerateSceneEvent;
        regenerate_scene_event_writer.send(event);
    }

    occupied_screen_space.right = 0.0;
    occupied_screen_space.top = 0.0;
    occupied_screen_space.bottom = 0.0;
}

fn display_tree(
    ui: &mut egui::Ui,
    node: &mut TreeNode,
    level: u32,
    do_trigger_regeneration: &mut bool,
) {
    // let mut do_trigger_regeneration = false;
    ui.horizontal(|ui| {
        ui.add_space(level as f32 * 10.0);
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let arrow = if node.collapsed { "▶" } else { "▼" };
                if ui.button(arrow).clicked() {
                    node.collapsed = !node.collapsed;
                }
                ui.label("Name:");
                ui.text_edit_singleline(&mut node.name);
            });

            if !node.collapsed {
                // Delete button
                if ui.button("Delete").clicked() {
                    node.marked_for_deletion = true;
                }
                // Dropdown menu for selecting primitive_type
                egui::ComboBox::from_id_source(ui.id().with(&node))
                    .selected_text(format!("{:?}", node.primitive_type))
                    .show_ui(ui, |ui| {
                        for primitive in PrimitiveType::iter() {
                            if ui.selectable_value(
                                &mut node.primitive_type,
                                primitive,
                                format!("{:?}", primitive),
                            ).changed() {
                                *do_trigger_regeneration = true;
                            }
                        }
                    });

                // Editable text fields for translation
                ui.horizontal(|ui| {
                    ui.label("Translation:");
                    ui.add(
                        egui::DragValue::new(&mut node.transform.translation.x)
                            .speed(0.1)
                            .prefix("x: "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut node.transform.translation.y)
                            .speed(0.1)
                            .prefix("y: "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut node.transform.translation.z)
                            .speed(0.1)
                            .prefix("z: "),
                    );
                });

                // Convert quaternion to Euler angles
                let (mut yaw, mut pitch, mut roll) =
                    node.transform.rotation.to_euler(EulerRot::YXZ);

                // Editable text fields for rotation (Euler angles)
                ui.horizontal(|ui| {
                    ui.label("Rotation:");
                    ui.add(egui::DragValue::new(&mut yaw).speed(0.1).prefix("Yaw: "));
                    ui.add(
                        egui::DragValue::new(&mut pitch)
                            .speed(0.1)
                            .prefix("Pitch: "),
                    );
                    ui.add(egui::DragValue::new(&mut roll).speed(0.1).prefix("Roll: "));
                });

                // Update the quaternion based on edited Euler angles
                node.transform.rotation = Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll);

                let add_node_button = add_button(ui, node, "Add Node");
                if add_node_button.clicked() {
                    let mut new_node = TreeNode::default();
                    new_node.name = "New Child".to_string();
                    info!("{:?}", new_node.name);
                    node.add_child(new_node);
                    // let entity =
                    // regenerate_scene_event.send(RegenerateSceneEvent("child_added".to_string()));
                    *do_trigger_regeneration = true;
                };
            }

            // let separator =
            ui.add(egui::Separator::default());

            // separator.
        });
    });

    if !node.collapsed {
        node.children.retain(|child| !child.marked_for_deletion);
        for child in &mut node.children {
            display_tree(ui, child, level + 1, do_trigger_regeneration);
        }
    }
}

fn add_button(ui: &mut Ui, node: &mut TreeNode, name: &str) -> egui::Response {
    let button_id = ui.id().with(&node).with(name);
    let mut button = ui.add(egui::widgets::Button::new(name));
    button.id = button_id;
    return button;
}
