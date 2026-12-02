pub mod resources;
pub mod shapes;

use bevy::prelude::*;
use bevy::render::camera::Viewport;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::render::render_asset::RenderAssetUsages;
use nalgebra::Point3;
use std::sync::{mpsc, Mutex};
use tessellation::{ImplicitFunction, ManifoldDualContouring};

use crate::ui::resources::Tree;

use super::{CameraTarget, Main3DCameraMarker, OrbitCamera};
use shapes::CompoundShape;

pub struct ScenePlugin;

#[derive(Event)]
pub struct RegenerateSceneEvent;

#[derive(Component)]
pub(crate) struct SceneMesh;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MeshGeneration>()
            .add_event::<RegenerateSceneEvent>()
            .add_systems(Startup, setup)
            .add_systems(PostUpdate, regenerate_scene);
    }
}

#[derive(Resource, Default)]
pub(crate) struct MeshGeneration {
    revision: u64,
    pending: Option<(u64, Mutex<mpsc::Receiver<Result<Option<Mesh>, String>>>)>,
    queued: Option<Tree>,
}
fn build_mesh(tree: &Tree) -> Result<Option<Mesh>, String> {
    match CompoundShape::new(&tree.root) {
        Some(shape) => generate_mesh(&shape)
            .map(Some)
            .ok_or_else(|| "Could not tessellate the scene".into()),
        None => Ok(None),
    }
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn regenerate_scene(
    mut events: EventReader<RegenerateSceneEvent>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    scene_meshes: Query<Entity, With<SceneMesh>>,
    tree: Res<Tree>,
    renderer: Option<Res<crate::scene::sdf::ViewportRender>>,
    mut generation: Local<MeshGeneration>,
    mut editor: Option<ResMut<crate::editor::Editor>>,
    event_loop: Option<NonSend<bevy::winit::EventLoopProxy<bevy::winit::WakeUp>>>,
) {
    let dirty = events.read().count() > 0;
    if renderer.is_some_and(|r| !r.mesh_active) {
        if dirty {
            generation.revision += 1;
        }
        generation.queued = None;
        generation.pending = None;
        for entity in &scene_meshes {
            commands.entity(entity).despawn();
        }
        return;
    }
    if dirty {
        generation.revision += 1;
        generation.queued = Some(tree.clone());
    }
    let result = generation
        .pending
        .as_ref()
        .and_then(
            |(revision, receiver)| match receiver.lock().unwrap().try_recv() {
                Ok(result) => Some((*revision, result)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some((*revision, Err("Mesh worker stopped unexpectedly".into())))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            },
        );
    if let Some((revision, result)) = result {
        generation.pending = None;
        if revision == generation.revision {
            match result {
                Ok(mesh) => {
                    info!(
                        "Applying mesh revision {revision}, vertices {:?}",
                        mesh.as_ref().map(|m| m.count_vertices())
                    );
                    for entity in &scene_meshes {
                        commands.entity(entity).despawn();
                    }
                    if let Some(mesh) = mesh
                        .filter(|mesh| mesh.indices().is_some_and(|indices| !indices.is_empty()))
                    {
                        commands.spawn((
                            PbrBundle {
                                mesh: meshes.add(mesh),
                                material: materials.add(StandardMaterial {
                                    base_color: Color::srgb(0.48, 0.66, 0.79),
                                    perceptual_roughness: 0.6,
                                    cull_mode: None,
                                    ..default()
                                }),
                                ..default()
                            },
                            SceneMesh,
                        ));
                    }
                }
                Err(error) => {
                    warn!("{error}");
                    if let Some(editor) = editor.as_mut() {
                        editor.status = format!(
                            "{error}; showing previous result and current operand outlines"
                        );
                    }
                }
            }
        }
    }
    if generation.pending.is_none() {
        if let Some(tree) = generation.queued.take() {
            let revision = generation.revision;
            let (sender, receiver) = mpsc::channel();
            let wake = event_loop.map(|proxy| (*proxy).clone());
            match std::thread::Builder::new()
                .name("fieldforge-mesh".into())
                .spawn(move || {
                    let result = build_mesh(&tree);
                    let _ = sender.send(result);
                    if let Some(wake) = wake {
                        let _ = wake.send_event(bevy::winit::WakeUp);
                    }
                }) {
                Ok(_) => generation.pending = Some((revision, Mutex::new(receiver))),
                Err(error) => {
                    if let Some(editor) = editor.as_mut() {
                        editor.status = format!("Could not start mesh worker: {error}");
                    }
                }
            }
        }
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
    let initial_distance = Vec3::new(0.0, 5.0, 10.0).length();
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
            bevy::core_pipeline::fxaa::Fxaa::default(),
        ))
        .insert(OrbitCamera {
            target,
            distance: initial_distance,
            sensitivity: 0.006,
        });

    commands.insert_resource(AmbientLight {
        color: Color::WHITE,
        brightness: 600.0,
    });

    commands.spawn(DirectionalLightBundle {
        directional_light: DirectionalLight {
            illuminance: 8000.0,
            ..default()
        },
        transform: Transform::from_xyz(4.0, 8.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
        ..default()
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
        settle(&mut app);
        assert!(scene_extents(app.world_mut()).is_none());

        app.world_mut()
            .resource_mut::<Tree>()
            .root
            .add_child(TreeNode {
                primitive_type: PrimitiveType::Cylinder,
                ..default()
            });
        app.world_mut().send_event(RegenerateSceneEvent);
        settle(&mut app);
        let (min, max) = scene_extents(app.world_mut()).unwrap();
        assert!(min[1] < -0.9 && max[1] > 0.9);
        assert!(min[0] > -0.6 && max[0] < 0.6);

        app.world_mut().resource_mut::<Tree>().root.children[0].transform =
            Transform::from_xyz(5.0, 0.0, 0.0).with_rotation(Quat::from_rotation_z(FRAC_PI_2));
        app.world_mut().send_event(RegenerateSceneEvent);
        app.world_mut().send_event(RegenerateSceneEvent);
        settle(&mut app);
        let (min, max) = scene_extents(app.world_mut()).unwrap();
        assert!(min[0] > 3.9 && min[0] < 4.1);
        assert!(max[0] > 5.9 && max[0] < 6.1);
        assert!(min[1] > -0.6 && max[1] < 0.6);

        app.world_mut().resource_mut::<Tree>().root.children.clear();
        app.world_mut().send_event(RegenerateSceneEvent);
        settle(&mut app);
        assert!(scene_extents(app.world_mut()).is_none());
        assert!(app.world().get_entity(other_mesh).is_some());
    }

    #[test]
    fn direct_surface_skips_mesh_work_and_switching_back_generates_a_mesh() {
        let mut app = App::new();
        app.insert_resource(Tree::new("Root"))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<crate::scene::sdf::ViewportRender>()
            .add_event::<RegenerateSceneEvent>()
            .add_systems(PostUpdate, regenerate_scene);
        app.world_mut()
            .resource_mut::<Tree>()
            .root
            .add_child(TreeNode {
                primitive_type: PrimitiveType::Sphere,
                ..default()
            });
        app.world_mut().send_event(RegenerateSceneEvent);
        app.update();
        assert!(scene_extents(app.world_mut()).is_none());
        app.world_mut()
            .resource_mut::<crate::scene::sdf::ViewportRender>()
            .mesh_active = true;
        app.world_mut().send_event(RegenerateSceneEvent);
        settle(&mut app);
        assert!(scene_extents(app.world_mut()).is_some());
        app.world_mut()
            .resource_mut::<crate::scene::sdf::ViewportRender>()
            .mesh_active = false;
        app.world_mut().send_event(RegenerateSceneEvent);
        app.update();
        assert!(scene_extents(app.world_mut()).is_none());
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

    fn settle(app: &mut App) {
        // Allow the worker to complete, including queued revisions.
        for _ in 0..100 {
            app.update();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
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
