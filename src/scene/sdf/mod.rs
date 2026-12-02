//! Direct GPU evaluation of the authoritative operation graph.
use crate::{
    scene::tesselate::{
        resources::PrimitiveType,
        shapes::{BooleanOperation, CompoundShape},
        RegenerateSceneEvent,
    },
    ui::resources::{Tree, TreeNode},
};
use bevy::{
    asset::load_internal_asset,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::{
        mesh::MeshVertexBufferLayoutRef, render_asset::RenderAssetUsages, render_resource::*,
        view::NoFrustumCulling,
    },
};
use tessellation::ImplicitFunction;

const FIELD_SHADER: Handle<Shader> =
    Handle::weak_from_u128(0xad33_f15d_0101_4437_9800_010000000001);
const VIEW_SHADER: Handle<Shader> = Handle::weak_from_u128(0xad33_f15d_0101_4437_9800_010000000002);
const MAX_INSTRUCTIONS: usize = 256;
const MAX_STACK: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    Implicit,
    Mesh,
}
#[derive(Resource, Default)]
pub struct ViewportRender {
    pub mode: ViewMode,
    pub diagnostic: u32,
    pub message: String,
    pub mesh_active: bool,
}
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct Instruction {
    world_to_local: Mat4,
    parameters: Vec4,
    metadata: UVec4,
}
#[derive(Clone, Copy, Debug, Default, ShaderType)]
struct SceneUniform {
    lower: Vec4,
    upper: Vec4,
    settings: UVec4,
}
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
struct SdfMaterial {
    #[uniform(0)]
    scene: SceneUniform,
    #[storage(1, read_only)]
    instructions: Vec<Instruction>,
}
impl Material for SdfMaterial {
    fn vertex_shader() -> ShaderRef {
        VIEW_SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        VIEW_SHADER.into()
    }
    fn specialize(
        _: &MaterialPipeline<Self>,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}
#[derive(Component)]
struct SdfSurface;
#[derive(Resource)]
struct SurfaceMaterial(Handle<SdfMaterial>);
#[derive(Default)]
struct CompilationCache {
    fingerprint: Option<String>,
    mode: ViewMode,
    diagnostic: u32,
}

pub struct SdfViewportPlugin;
impl Plugin for SdfViewportPlugin {
    fn build(&self, app: &mut App) {
        load_internal_asset!(app, FIELD_SHADER, "field.wgsl", Shader::from_wgsl);
        load_internal_asset!(app, VIEW_SHADER, "view.wgsl", Shader::from_wgsl);
        app.init_resource::<ViewportRender>()
            .add_plugins(MaterialPlugin::<SdfMaterial> {
                prepass_enabled: false,
                shadows_enabled: false,
                ..default()
            })
            .add_systems(Startup, setup)
            .add_systems(
                PostUpdate,
                synchronize.before(crate::scene::tesselate::regenerate_scene),
            );
    }
}
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SdfMaterial>>,
) {
    let material = materials.add(SdfMaterial {
        scene: default(),
        instructions: vec![Instruction {
            world_to_local: Mat4::IDENTITY,
            parameters: Vec4::ZERO,
            metadata: UVec4::ZERO,
        }],
    });
    // Exactly three unindexed vertices: vertex_index generates a fullscreen triangle.
    let mut triangle = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    triangle.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
    );
    commands.spawn((
        MaterialMeshBundle {
            mesh: meshes.add(triangle),
            material: material.clone(),
            ..default()
        },
        SdfSurface,
        NoFrustumCulling,
    ));
    commands.insert_resource(SurfaceMaterial(material));
}
fn synchronize(
    tree: Res<Tree>,
    mut settings: ResMut<ViewportRender>,
    handle: Res<SurfaceMaterial>,
    mut materials: ResMut<Assets<SdfMaterial>>,
    mut surface: Query<&mut Visibility, With<SdfSurface>>,
    mut cache: Local<CompilationCache>,
    mut regenerate: EventWriter<RegenerateSceneEvent>,
) {
    let fingerprint = serde_json::to_string(&*tree).expect("valid scene");
    let changed = cache.fingerprint.as_ref() != Some(&fingerprint) || cache.mode != settings.mode;
    if !changed && cache.diagnostic == settings.diagnostic {
        return;
    }
    let Some(material) = materials.get_mut(&handle.0) else {
        return;
    };
    cache.diagnostic = settings.diagnostic;
    if changed {
        cache.fingerprint = Some(fingerprint);
        cache.mode = settings.mode;
        let compiled = compile(&tree);
        match compiled {
            Ok((instructions, uniform)) => {
                settings.message = if settings.mode == ViewMode::Mesh {
                    "Mesh view"
                } else {
                    "Direct surface"
                }
                .into();
                material.instructions = if instructions.is_empty() {
                    material.instructions[..1].to_vec()
                } else {
                    instructions
                };
                material.scene = uniform;
                settings.mesh_active = settings.mode == ViewMode::Mesh;
            }
            Err(error) => {
                settings.message = format!("Mesh fallback: {error}");
                settings.mesh_active = true;
            }
        }
        regenerate.send(RegenerateSceneEvent);
    }
    material.scene.settings.y = settings.diagnostic;
    for mut visibility in &mut surface {
        *visibility = if settings.mesh_active {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
    }
}

fn compile(tree: &Tree) -> Result<(Vec<Instruction>, SceneUniform), String> {
    fn emit(
        node: &TreeNode,
        parent: Transform,
        output: &mut Vec<Instruction>,
        stack: &mut usize,
    ) -> Result<bool, String> {
        let pose = Transform::from_translation(
            parent.translation + parent.rotation * node.transform.translation,
        )
        .with_rotation((parent.rotation * node.transform.rotation.normalize()).normalize());
        let operation = node.effective_operation();
        let mut present = node.primitive_type != PrimitiveType::None;
        if present {
            let d = &node.dimensions;
            let parameters = match node.primitive_type {
                PrimitiveType::Sphere => Vec4::new(d.sphere_radius, 0., 0., 0.),
                PrimitiveType::Cylinder => Vec4::new(d.cylinder_radius, d.cylinder_height, 0., 0.),
                _ => Vec3::from_array(d.size).extend(0.),
            };
            output.push(Instruction {
                world_to_local: pose.compute_matrix().inverse(),
                parameters,
                metadata: UVec4::new(node.primitive_type as u32, 0, 0, 0),
            });
            *stack += 1;
            if *stack > MAX_STACK {
                return Err("operation nesting exceeds 64 values".into());
            }
        }
        if operation != BooleanOperation::None {
            for child in &node.children {
                if emit(child, pose, output, stack)? {
                    if present {
                        output.push(Instruction {
                            world_to_local: Mat4::IDENTITY,
                            parameters: Vec4::new(0., 0., 0., node.blend_radius as f32),
                            metadata: UVec4::new(16 + operation as u32, 0, 0, 0),
                        });
                        *stack -= 1;
                    }
                    present = true;
                }
            }
        }
        if output.len() > MAX_INSTRUCTIONS {
            return Err("scene exceeds 256 GPU instructions".into());
        }
        Ok(present)
    }
    let mut instructions = vec![];
    emit(&tree.root, Transform::IDENTITY, &mut instructions, &mut 0)?;
    let mut uniform = SceneUniform::default();
    if let Some(shape) = CompoundShape::new(&tree.root) {
        let bounds = shape.bbox();
        let lower = Vec3::new(
            bounds.min.x as f32,
            bounds.min.y as f32,
            bounds.min.z as f32,
        );
        let upper = Vec3::new(
            bounds.max.x as f32,
            bounds.max.y as f32,
            bounds.max.z as f32,
        );
        let epsilon = ((upper - lower).max_element() * 1e-6).max(1e-6);
        uniform.lower = (lower - Vec3::splat(epsilon * 4.)).extend(epsilon);
        uniform.upper = (upper + Vec3::splat(epsilon * 4.)).extend(0.);
    }
    if !uniform.lower.is_finite() || !uniform.upper.is_finite() {
        return Err("non-finite GPU bounds".into());
    }
    uniform.settings.x = instructions.len() as u32;
    if instructions
        .iter()
        .any(|i| !i.world_to_local.is_finite() || !i.parameters.is_finite())
    {
        return Err("non-finite GPU geometry".into());
    }
    Ok((instructions, uniform))
}

#[cfg(test)]
mod tests;
