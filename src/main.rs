// use std::borrow::BorrowMut;
// use std::hash::Hash;

use bevy::{prelude::*, winit::WinitSettings};
mod editor;
mod scene;
mod step_export;
mod ui;
use crate::scene::tesselate::ScenePlugin;
use crate::ui::OccupiedScreenSpace;
use crate::ui::UiPlugin;
use bevy_egui::EguiPlugin;

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--export-step-demo")) {
        if let Err(error) = step_export::run_demo(args) {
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
        .add_plugins(EguiPlugin)
        .add_plugins(ScenePlugin)
        .add_plugins(UiPlugin)
        .add_systems(
            Update,
            scene::inputs::camera_orbit_controls.after(ui::EditorUiSet),
        )
        .run();
}
