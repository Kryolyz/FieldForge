pub mod resources;
pub mod shapes;

use bevy::prelude::*;
use bevy::render::camera::Viewport;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::render::render_asset::RenderAssetUsages;
use nalgebra::Point3;
use tessellation::{ImplicitFunction, ManifoldDualContouring};

use crate::ui::resources::Tree;

use super::{CameraTarget, Main3DCameraMarker, OrbitCamera};
use shapes::CompoundShape;

pub struct ScenePlugin;

#[derive(Event)]
pub struct RegenerateSceneEvent;

#[derive(Component)]
struct SceneMesh;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.add_event::<RegenerateSceneEvent>()
            .add_systems(Startup, setup)
            .add_systems(PostUpdate, regenerate_scene);
    }
}

fn regenerate_scene(
    mut events: EventReader<RegenerateSceneEvent>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    scene_meshes: Query<Entity, With<SceneMesh>>,
    tree: Res<Tree>,
) {
    if events.read().count() == 0 {
        return;
    }

    let mesh = match CompoundShape::new(&tree.root) {
        Some(shape) => match generate_mesh(&shape) {
            Some(mesh) => Some(mesh),
            None => {
                warn!("Could not tessellate the scene");
                return;
            }
        },
        None => None,
    };

    for entity in &scene_meshes {
        commands.entity(entity).despawn();
    }

    if let Some(mesh) =
        mesh.filter(|mesh| mesh.indices().is_some_and(|indices| !indices.is_empty()))
    {
        commands.spawn((
            PbrBundle {
                mesh: meshes.add(mesh),
                material: materials.add(StandardMaterial {
                    base_color: Color::linear_rgba(1.0, 1.0, 0.0, 1.0),
                    ..default()
                }),
                ..default()
            },
            SceneMesh,
        ));
    }
}

fn generate_mesh(shape: &CompoundShape) -> Option<Mesh> {
    let triangles = ManifoldDualContouring::new(shape, 0.2, 0.1).tessellate()?;
    let positions: Vec<_> = triangles
        .vertices
        .iter()
        .map(|point| [point[0] as f32, point[1] as f32, point[2] as f32])
        .collect();
    let normals: Vec<_> = triangles
        .vertices
        .iter()
        .map(|point| {
            let normal = shape.normal(&Point3::new(point[0], point[1], point[2]));
            [normal.x as f32, normal.y as f32, normal.z as f32]
        })
        .collect();
    let indices = triangles
        .faces
        .iter()
        .flat_map(|face| face.iter().map(|&index| index as u32))
        .collect();

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_indices(Indices::U32(indices));
    Some(mesh)
}

fn setup(mut commands: Commands, window: Query<&Window>) {
    let window_instance = window.single();
    let window_size = Vec2::new(window_instance.width(), window_instance.height());

    let static_scene_viewport_position = Vec2::new(0.2, 0.0);
    let static_scene_viewport_size = Vec2::new(
        1.0 - static_scene_viewport_position.x,
        1.0 - static_scene_viewport_position.y,
    );

    let scene_viewport_physical_size = UVec2::new(
        (window_size.x * static_scene_viewport_size.x) as u32,
        (window_size.y * static_scene_viewport_size.y) as u32,
    );
    let scene_viewport_physical_position = UVec2::new(
        (window_size.x * static_scene_viewport_position.x) as u32,
        (window_size.y * static_scene_viewport_position.y) as u32,
    );

    // Camera
    let initial_distance = 10.0;
    let target = Vec3::ZERO;
    let camera_transform = Transform::from_xyz(0.0, 5.0, 10.0).looking_at(target, Vec3::Y);

    commands.insert_resource(CameraTarget(Transform {
        translation: target,
        ..default()
    }));
    commands
        .spawn((
            Camera3dBundle {
                transform: camera_transform,
                camera: Camera {
                    viewport: Some(Viewport {
                        physical_size: scene_viewport_physical_size,
                        physical_position: scene_viewport_physical_position,
                        ..default()
                    }),
                    ..default()
                },
                ..default()
            },
            Main3DCameraMarker,
        ))
        .insert(OrbitCamera {
            target,
            distance: initial_distance,
            sensitivity: 0.1,
        });

    commands.insert_resource(AmbientLight {
        color: Color::WHITE,
        brightness: 100.0,
    });

    commands.spawn(PointLightBundle {
        point_light: PointLight {
            intensity: 1500.0,
            shadows_enabled: true,
            ..default()
        },
        transform: Transform::from_xyz(4.0, 8.0, 4.0),
        ..default()
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::resources::TreeNode;
    use resources::PrimitiveType;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn moving_rotating_and_deleting_a_node_updates_the_scene_mesh() {
        let mut app = App::new();
        app.insert_resource(Tree::new("Root"))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_event::<RegenerateSceneEvent>()
            .add_systems(PostUpdate, regenerate_scene);

        let other_mesh = app.world_mut().spawn(Handle::<Mesh>::default()).id();
        app.update();
        assert!(scene_extents(app.world_mut()).is_none());

        app.world_mut()
            .resource_mut::<Tree>()
            .root
            .add_child(TreeNode {
                primitive_type: PrimitiveType::Cylinder,
                ..default()
            });
        app.world_mut().send_event(RegenerateSceneEvent);
        app.update();
        let (min, max) = scene_extents(app.world_mut()).unwrap();
        assert!(min[1] < -0.9 && max[1] > 0.9);
        assert!(min[0] > -0.6 && max[0] < 0.6);

        app.world_mut().resource_mut::<Tree>().root.children[0].transform =
            Transform::from_xyz(5.0, 0.0, 0.0).with_rotation(Quat::from_rotation_z(FRAC_PI_2));
        app.world_mut().send_event(RegenerateSceneEvent);
        app.world_mut().send_event(RegenerateSceneEvent);
        app.update();
        let (min, max) = scene_extents(app.world_mut()).unwrap();
        assert!(min[0] > 3.9 && min[0] < 4.1);
        assert!(max[0] > 5.9 && max[0] < 6.1);
        assert!(min[1] > -0.6 && max[1] < 0.6);

        app.world_mut().resource_mut::<Tree>().root.children.clear();
        app.world_mut().send_event(RegenerateSceneEvent);
        app.update();
        assert!(scene_extents(app.world_mut()).is_none());
        assert!(app.world().get_entity(other_mesh).is_some());
    }

    #[test]
    fn child_translation_is_relative_to_its_rotated_parent() {
        let mut tree = Tree::new("Root");
        tree.root.transform =
            Transform::from_xyz(5.0, 0.0, 0.0).with_rotation(Quat::from_rotation_z(FRAC_PI_2));
        tree.root.add_child(TreeNode {
            primitive_type: PrimitiveType::Sphere,
            transform: Transform::from_xyz(2.0, 0.0, 0.0),
            ..default()
        });

        let shape = CompoundShape::new(&tree.root).unwrap();
        let center = Point3::new(5.0, 2.0, 0.0);
        assert!(shape.bbox().contains(&center));
        assert!((shape.value(&center) + 1.0).abs() < 1e-6);
        assert!(shape.value(&Point3::new(7.0, 0.0, 0.0)) > 0.0);
    }

    fn scene_extents(world: &mut World) -> Option<([f32; 3], [f32; 3])> {
        let mut handles = world.query_filtered::<&Handle<Mesh>, With<SceneMesh>>();
        let mut handles = handles.iter(world);
        let handle = handles.next()?;
        assert!(handles.next().is_none());
        let meshes = world.resource::<Assets<Mesh>>();
        let positions = meshes
            .get(handle)
            .unwrap()
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        assert!(!positions.is_empty());
        let mut min = positions[0];
        let mut max = positions[0];
        for position in positions {
            for axis in 0..3 {
                min[axis] = min[axis].min(position[axis]);
                max[axis] = max[axis].max(position[axis]);
            }
        }
        Some((min, max))
    }
}
