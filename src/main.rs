// use std::borrow::BorrowMut;
// use std::hash::Hash;

use bevy::{prelude::*, winit::WinitSettings};
mod scene;
mod ui;
use crate::ui::UiPlugin;
use crate::ui::OccupiedScreenSpace;
use crate::scene::tesselate::ScenePlugin;
use bevy_egui::EguiPlugin;

fn main() {
    App::new()
        .insert_resource(WinitSettings::desktop_app())
        .init_resource::<OccupiedScreenSpace>()
        .add_plugins(DefaultPlugins)
        .add_plugins(EguiPlugin)
        .add_plugins(ScenePlugin)
        .add_plugins(UiPlugin)
        .add_systems(Update, scene::inputs::camera_orbit_controls)
        .run();
}