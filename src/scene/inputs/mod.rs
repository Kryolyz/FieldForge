use bevy::input::mouse::*;
use bevy::prelude::*;
use bevy_egui::EguiContexts;
pub mod components;
pub mod resources;

#[allow(clippy::too_many_arguments)]
pub fn camera_orbit_controls(
    mut query: Query<
        (
            &mut Transform,
            &mut components::OrbitCamera,
            &mut Projection,
        ),
        With<components::Main3DCameraMarker>,
    >,
    mut motion: EventReader<MouseMotion>,
    mut wheel: EventReader<MouseWheel>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut target: ResMut<resources::CameraTarget>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    occupied: Res<crate::ui::OccupiedScreenSpace>,
    state: Res<crate::ui::viewport::ViewportState>,
    mut contexts: EguiContexts,
) {
    let delta: Vec2 = motion.read().map(|e| e.delta).sum();
    let scroll: f32 = wheel
        .read()
        .map(|e| match e.unit {
            MouseScrollUnit::Line => e.y,
            MouseScrollUnit::Pixel => e.y / 40.,
        })
        .sum();
    let Ok(window) = windows.get_single() else {
        return;
    };
    let Some(pointer) = window.cursor_position() else {
        return;
    };
    if state.active()
        || pointer.x < occupied.left
        || pointer.x > window.width() - occupied.right
        || pointer.y < occupied.top
        || pointer.y > window.height() - occupied.bottom
    {
        return;
    }
    if let Some(ctx) = contexts.try_ctx_mut() {
        if ctx.wants_keyboard_input()
            || ctx
                .layer_id_at(bevy_egui::egui::pos2(pointer.x, pointer.y))
                .is_some_and(|l| l.order != bevy_egui::egui::Order::Background)
        {
            return;
        }
    }
    for (mut transform, mut orbit, mut projection) in &mut query {
        if keys.just_pressed(KeyCode::Space) {
            orbit.target = Vec3::ZERO;
            orbit.distance = 11.18;
            *transform = Transform::from_xyz(0., 5., 10.).looking_at(Vec3::ZERO, Vec3::Y);
        }
        if buttons.pressed(MouseButton::Right) && delta != Vec2::ZERO {
            let yaw = Quat::from_rotation_y(-delta.x * orbit.sensitivity);
            let right = transform.rotation * Vec3::X;
            let pitch = Quat::from_axis_angle(right, -delta.y * orbit.sensitivity);
            let direction = transform.translation - orbit.target;
            let rotated = yaw * pitch * direction;
            let rotated = if rotated.normalize().dot(Vec3::Y).abs() > 0.995 {
                yaw * direction
            } else {
                rotated
            };
            transform.translation = orbit.target + rotated;
            transform.look_at(orbit.target, Vec3::Y);
        }
        if scroll != 0. {
            orbit.distance = (orbit.distance * (-scroll * 0.12).exp()).clamp(0.01, 100000.);
            let direction = (transform.translation - orbit.target).normalize_or_zero();
            transform.translation = orbit.target + direction * orbit.distance;
            if let Projection::Orthographic(p) = projection.as_mut() {
                p.scale = orbit.distance;
            }
        }
        if buttons.pressed(MouseButton::Middle) && delta != Vec2::ZERO {
            let scale = orbit.distance / window.height() * 1.2;
            let offset = (transform.rotation * Vec3::X * -delta.x
                + transform.rotation * Vec3::Y * delta.y)
                * scale;
            orbit.target += offset;
            transform.translation += offset;
        }
        target.translation = orbit.target;
    }
}
