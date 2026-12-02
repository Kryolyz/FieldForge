// use std::borrow::BorrowMut;
// use std::hash::Hash;

use bevy::{prelude::*, winit::WinitSettings};
mod boss_step;
mod composed_step;
mod curved_step;
mod editor;
mod rounded_hole_step;
mod scene;
mod step_export;
mod ui;
use crate::scene::tesselate::ScenePlugin;
use crate::ui::OccupiedScreenSpace;
use crate::ui::UiPlugin;
use bevy_egui::EguiPlugin;

fn main() {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let result = match command.as_deref().and_then(|s| s.to_str()) {
        Some("--export-step-demo") => Some(step_export::run_demo(args)),
        Some("--export-step") => Some(step_export::run_project_export(args)),
        Some("--export-curved-step") => Some(step_export::run_curved_project_export(args)),
        Some(_) => {
            eprintln!("Unknown argument. Use --export-step <project.fforge.json> <output.step> or --export-curved-step <project.fforge.json> <output.step> <tolerance-mm>, or launch without arguments.");
            std::process::exit(1);
        }
        None => None,
    };
    if let Some(result) = result {
        if let Err(error) = result {
            eprintln!("STEP export failed: {error}");
            std::process::exit(1);
        }
        return;
    }

    App::new()
        .insert_resource(WinitSettings::game())
        .init_resource::<OccupiedScreenSpace>()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "FieldForge".into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(bevy::diagnostic::FrameTimeDiagnosticsPlugin::default())
        .add_plugins(EguiPlugin)
        .add_plugins(ScenePlugin)
        .add_plugins(scene::sdf::SdfViewportPlugin)
        .add_plugins(UiPlugin)
        .add_systems(
            Update,
            scene::inputs::camera_orbit_controls.after(ui::EditorUiSet),
        )
        .run();
}
