use super::*;
use crate::editor::Document;
use bevy::render::renderer::{RenderDevice, RenderQueue};

fn fixtures() -> Vec<Tree> {
    let mut fixtures = vec![];
    for kind in PrimitiveType::iter().filter(|k| *k != PrimitiveType::None) {
        for (operation, _) in BooleanOperation::EDITOR_OPTIONS {
            let mut tree = Tree::new("parity");
            tree.root.transform = Transform::from_xyz(0.7, -0.5, 0.3)
                .with_rotation(Quat::from_euler(EulerRot::XYZ, 0.2, 0.4, -0.6));
            let mut shape = TreeNode {
                primitive_type: kind,
                operation,
                blend_radius: 0.6,
                ..default()
            };
            shape.dimensions.size = [2., 3., 1.5];
            shape.transform =
                Transform::from_xyz(-0.2, 0.3, -0.1).with_rotation(Quat::from_rotation_z(0.3));
            shape.add_child(TreeNode {
                primitive_type: PrimitiveType::Sphere,
                transform: Transform::from_xyz(0.5, 0.3, 0.4),
                ..default()
            });
            shape.add_child(TreeNode {
                primitive_type: PrimitiveType::Cylinder,
                transform: Transform::from_xyz(-0.5, 0.3, -0.4),
                ..default()
            });
            // Empty groups must not consume a stack entry or change the fold.
            shape.children.insert(0, TreeNode::default());
            tree.root.add_child(shape);
            fixtures.push(tree);
        }
    }
    for text in [
        include_str!("../../../examples/tilted-mount.fforge.json"),
        include_str!("../../../examples/blended-spheres.fforge.json"),
        include_str!("../../../examples/rounded-hole.fforge.json"),
    ] {
        fixtures.push(Document::parse(text).unwrap().tree);
    }
    fixtures
}
fn points() -> Vec<Vec4> {
    let mut points = vec![];
    for x in -5..=5 {
        for y in -5..=5 {
            for z in -5..=5 {
                points
                    .push(Vec3::new(x as f32 * 0.53, y as f32 * 0.47, z as f32 * 0.51).extend(1.));
            }
        }
    }
    // Include the mounting plate's holes, top plane, and boss transition, not
    // just the origin neighborhood used by the small primitive fixtures.
    for x in [
        -30., -28., -26., -6., -4., -2., 0., 2., 4., 6., 26., 28., 30.,
    ] {
        for y in [10., 18., 19., 20., 20.5, 21., 22., 24., 30.] {
            for z in [-6., -2., 0., 2., 6.] {
                points.push(Vec4::new(x, y, z, 1.));
            }
        }
    }
    points
}
#[test]
fn compiler_preserves_folds_and_enforces_resource_limits() {
    let empty = compile(&Tree::new("empty")).unwrap();
    assert_eq!(empty.1.settings.x, 0);
    for tree in fixtures() {
        let (instructions, uniform) = compile(&tree).unwrap();
        assert_eq!(uniform.settings.x as usize, instructions.len());
        let mut depth = 0;
        for instruction in instructions {
            if instruction.metadata.x < 16 {
                depth += 1;
            } else {
                assert!(depth >= 2);
                depth -= 1;
            }
        }
        assert_eq!(depth, 1);
    }
    let mut tree = Tree::new("large");
    for _ in 0..130 {
        tree.root.add_child(TreeNode {
            primitive_type: PrimitiveType::Sphere,
            ..default()
        });
    }
    assert!(compile(&tree).unwrap_err().contains("256"));
    let mut deep = TreeNode {
        primitive_type: PrimitiveType::Sphere,
        ..default()
    };
    for _ in 0..65 {
        let mut parent = TreeNode {
            primitive_type: PrimitiveType::Sphere,
            ..default()
        };
        parent.add_child(deep);
        deep = parent;
    }
    assert!(compile(&Tree { root: deep }).unwrap_err().contains("64"));
}

/// No window or input automation: exercise the actual WGSL on the local adapter.
fn gpu_app() -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>(),
    );
    while app.plugins_state() == bevy::app::PluginsState::Adding {
        bevy::tasks::tick_global_task_pools_on_main_thread();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.insert_resource(Tree::new("integration"));
    app.add_event::<RegenerateSceneEvent>();
    app.add_plugins(SdfViewportPlugin);
    app.finish();
    app.cleanup();
    app
}
fn field_source() -> String {
    include_str!("field.wgsl")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
        .replace("@group(2)", "@group(0)")
}
fn read_buffer(device: &RenderDevice, buffer: &Buffer) -> Vec<u8> {
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(MapMode::Read, move |result| {
        sender.send(result).unwrap();
    });
    device.poll(Maintain::Wait);
    receiver.recv().unwrap().unwrap();
    let result = buffer.slice(..).get_mapped_range().to_vec();
    buffer.unmap();
    result
}
#[test]
#[ignore = "requires a graphics adapter; run explicitly to validate WGSL parity and render previews"]
fn gpu_field_parity_and_render_previews() {
    let mut app = gpu_app();
    let device = app.world().resource::<RenderDevice>();
    let queue = app.world().resource::<RenderQueue>();
    let source = field_source()
        + r#"
@group(0) @binding(2) var<storage, read> points: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> results: array<f32>;
@compute @workgroup_size(64)
fn evaluate(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < arrayLength(&points) { results[id.x] = field(points[id.x].xyz); }
}
"#;
    let shader = device
        .wgpu_device()
        .create_shader_module(ShaderModuleDescriptor {
            label: Some("SDF parity"),
            source: ShaderSource::Wgsl(source.into()),
        });
    let pipeline = device.create_compute_pipeline(&RawComputePipelineDescriptor {
        label: Some("SDF parity"),
        layout: None,
        module: &shader,
        entry_point: "evaluate",
        compilation_options: default(),
    });
    let positions = points();
    let mut positions_buffer = StorageBuffer::from(positions.clone());
    positions_buffer.write_buffer(device, queue);
    let output = device.create_buffer(&BufferDescriptor {
        label: Some("field results"),
        size: positions.len() as u64 * 4,
        usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let staging = device.create_buffer(&BufferDescriptor {
        label: Some("field readback"),
        size: positions.len() as u64 * 4,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    for tree in fixtures() {
        let (program, scene) = compile(&tree).unwrap();
        let mut program = StorageBuffer::from(program);
        program.write_buffer(device, queue);
        let mut scene = UniformBuffer::from(scene);
        scene.write_buffer(device, queue);
        let layout = BindGroupLayout::from(pipeline.get_bind_group_layout(0));
        let bindings = device.create_bind_group(
            Some("field parity"),
            &layout,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: scene.binding().unwrap(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: program.binding().unwrap(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: positions_buffer.binding().unwrap(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: output.as_entire_binding(),
                },
            ],
        );
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups((positions.len() as u32 + 63) / 64, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, positions.len() as u64 * 4);
        queue.submit([encoder.finish()]);
        let values = read_buffer(device, &staging);
        let shape = CompoundShape::new(&tree.root).unwrap();
        for (p, value) in positions.iter().zip(values.chunks_exact(4)) {
            let gpu = f32::from_le_bytes(value.try_into().unwrap()) as f64;
            let expected = shape.value(&nalgebra::Point3::new(p.x as f64, p.y as f64, p.z as f64));
            assert!(
                (gpu - expected).abs() < 2e-5 * (1. + expected.abs()),
                "GPU {gpu}, CPU {expected}, point {p:?}"
            );
        }
    }
    render_previews(device, queue);
    bevy_pipeline_integration(&mut app);
}

#[derive(Clone, Copy, ShaderType)]
struct TestView {
    clip_from_world: Mat4,
    world_from_clip: Mat4,
    viewport: Vec4,
}
fn render_previews(device: &RenderDevice, queue: &RenderQueue) {
    let source = field_source()
        + r#"
struct TestView { clip_from_world:mat4x4<f32>, world_from_clip:mat4x4<f32>, viewport:vec4<f32> }
@group(0) @binding(2) var<uniform> view:TestView;
"# + &include_str!("view.wgsl")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let shader = device
        .wgpu_device()
        .create_shader_module(ShaderModuleDescriptor {
            label: Some("SDF view"),
            source: ShaderSource::Wgsl(source.into()),
        });
    let pipeline = device.create_render_pipeline(&RawRenderPipelineDescriptor {
        label: Some("SDF preview"),
        layout: None,
        vertex: RawVertexState {
            module: &shader,
            entry_point: "vertex",
            buffers: &[],
            compilation_options: default(),
        },
        fragment: Some(RawFragmentState {
            module: &shader,
            entry_point: "fragment",
            targets: &[Some(ColorTargetState {
                format: TextureFormat::Rgba8UnormSrgb,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: default(),
        }),
        primitive: PrimitiveState {
            cull_mode: None,
            ..default()
        },
        depth_stencil: Some(DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: CompareFunction::GreaterEqual,
            stencil: default(),
            bias: default(),
        }),
        multisample: MultisampleState::default(),
        multiview: None,
    });
    let tree = Document::parse(include_str!("../../../examples/tilted-mount.fforge.json"))
        .unwrap()
        .tree;
    let (program, uniform) = compile(&tree).unwrap();
    let mut program = StorageBuffer::from(program);
    program.write_buffer(device, queue);
    let mut uniform = UniformBuffer::from(uniform);
    uniform.write_buffer(device, queue);
    let width = 512u32;
    let height = 384u32;
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let color = device.create_texture(&TextureDescriptor {
        label: Some("SDF preview"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8UnormSrgb,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth = device.create_texture(&TextureDescriptor {
        label: Some("SDF depth"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Depth32Float,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let color_view = color.create_view(&default());
    let depth_view = depth.create_view(&default());
    let staging = device.create_buffer(&BufferDescriptor {
        label: Some("preview readback"),
        size: (width * height * 4) as u64,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let folder = std::path::Path::new("target/sdf-previews");
    std::fs::create_dir_all(folder).unwrap();
    for orthographic in [false, true] {
        let world_from_view = Transform::from_xyz(70., 65., 90.)
            .looking_at(Vec3::new(0., 10., 0.), Vec3::Y)
            .compute_matrix();
        let projection = if orthographic {
            Mat4::orthographic_rh(-52., 52., -39., 39., 1000., 0.1)
        } else {
            Mat4::perspective_infinite_reverse_rh(
                45_f32.to_radians(),
                width as f32 / height as f32,
                0.1,
            )
        };
        let clip_from_world = projection * world_from_view.inverse();
        let mut view = UniformBuffer::from(TestView {
            clip_from_world,
            world_from_clip: clip_from_world.inverse(),
            viewport: Vec4::new(0., 0., width as f32, height as f32),
        });
        view.write_buffer(device, queue);
        let layout = BindGroupLayout::from(pipeline.get_bind_group_layout(0));
        let bindings = device.create_bind_group(
            Some("preview bindings"),
            &layout,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: uniform.binding().unwrap(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: program.binding().unwrap(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: view.binding().unwrap(),
                },
            ],
        );
        let mut encoder = device.create_command_encoder(&default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("preview"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color_view,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Default::default()),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(0.),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            ImageCopyTexture {
                texture: &color,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            ImageCopyBuffer {
                buffer: &staging,
                layout: ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: None,
                },
            },
            size,
        );
        queue.submit([encoder.finish()]);
        let pixels = read_buffer(device, &staging);
        assert!(
            pixels.chunks_exact(4).filter(|p| p[2] > 100).count() > 2000,
            "surface should occupy the preview"
        );

        // Verify that fragment depth unprojects onto the actual source surface.
        let mut depth_encoder = device.create_command_encoder(&default());
        depth_encoder.copy_texture_to_buffer(
            ImageCopyTexture {
                texture: &depth,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::DepthOnly,
            },
            ImageCopyBuffer {
                buffer: &staging,
                layout: ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: None,
                },
            },
            size,
        );
        queue.submit([depth_encoder.finish()]);
        let depths = read_buffer(device, &staging);
        let shape = CompoundShape::new(&tree.root).unwrap();
        let mut checked = 0;
        for y in (0..height).step_by(13) {
            for x in (0..width).step_by(13) {
                let offset = ((y * width + x) * 4) as usize;
                let d = f32::from_le_bytes(depths[offset..offset + 4].try_into().unwrap());
                if d > 0. {
                    let clip = Vec4::new(
                        (x as f32 + 0.5) / width as f32 * 2. - 1.,
                        1. - (y as f32 + 0.5) / height as f32 * 2.,
                        d,
                        1.,
                    );
                    let point = clip_from_world.inverse() * clip;
                    let p = point.truncate() / point.w;
                    let residual = shape
                        .value(&nalgebra::Point3::new(p.x as f64, p.y as f64, p.z as f64))
                        .abs();
                    let adjacent = clip_from_world.inverse()
                        * (clip + Vec4::new(2. / width as f32, 0., 0., 0.));
                    let pixel_size = (adjacent.truncate() / adjacent.w - p).length();
                    assert!(
                        residual < pixel_size as f64 * 0.16 + 0.001,
                        "depth residual {residual} at {p:?}"
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 100);
        let image = Image::new(
            size,
            TextureDimension::D2,
            pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::MAIN_WORLD,
        );
        image
            .try_into_dynamic()
            .unwrap()
            .save(folder.join(if orthographic {
                "orthographic.png"
            } else {
                "perspective.png"
            }))
            .unwrap();
    }
}

fn bevy_pipeline_integration(app: &mut App) {
    use bevy::render::{
        camera::{RenderTarget, Viewport},
        RenderApp,
    };
    let mut image = Image::new_fill(
        Extent3d {
            width: 160,
            height: 128,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Bgra8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC;
    let target = app.world_mut().resource_mut::<Assets<Image>>().add(image);
    app.world_mut()
        .resource_mut::<Tree>()
        .root
        .add_child(TreeNode {
            primitive_type: PrimitiveType::Sphere,
            ..default()
        });
    app.world_mut().spawn((
        Camera3dBundle {
            camera: Camera {
                target: RenderTarget::Image(target.clone()),
                viewport: Some(Viewport {
                    physical_position: UVec2::new(16, 12),
                    physical_size: UVec2::new(128, 96),
                    ..default()
                }),
                ..default()
            },
            transform: Transform::from_xyz(0., 0., 4.).looking_at(Vec3::ZERO, Vec3::Y),
            ..default()
        },
        bevy::core_pipeline::fxaa::Fxaa::default(),
    ));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        app.update();
        let cache = app.sub_app(RenderApp).world().resource::<PipelineCache>();
        let mut compiled = false;
        for pipeline in cache.pipelines() {
            if let PipelineDescriptor::RenderPipelineDescriptor(descriptor) = &pipeline.descriptor {
                if descriptor.vertex.shader == VIEW_SHADER {
                    match &pipeline.state {
                        CachedPipelineState::Ok(_) => compiled = true,
                        CachedPipelineState::Err(error) => {
                            panic!("Bevy SDF material pipeline: {error}")
                        }
                        _ => (),
                    }
                }
            }
        }
        if compiled {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "SDF material was not queued/compiled"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    // Read the real Bevy render target, including imported shader modules,
    // material bindings, viewport offset, reverse depth, and FXAA.
    for _ in 0..4 {
        app.update();
    }
    let world = app.sub_app(RenderApp).world();
    let device = world.resource::<RenderDevice>();
    let queue = world.resource::<RenderQueue>();
    let images = world
        .resource::<bevy::render::render_asset::RenderAssets<bevy::render::texture::GpuImage>>();
    let gpu_image = images.get(&target).unwrap();
    let staging = device.create_buffer(&BufferDescriptor {
        label: Some("Bevy viewport readback"),
        size: 768 * 128,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&default());
    encoder.copy_texture_to_buffer(
        ImageCopyTexture {
            texture: &gpu_image.texture,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        ImageCopyBuffer {
            buffer: &staging,
            layout: ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(768),
                rows_per_image: None,
            },
        },
        Extent3d {
            width: 160,
            height: 128,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let pixels = read_buffer(device, &staging);
    let center = &pixels[(64 * 768 + 80 * 4)..(64 * 768 + 80 * 4 + 4)];
    assert!(
        center[0] > center[2] + 10,
        "Bevy must draw the blue SDF sphere: {center:?}"
    );
    let packed = pixels
        .chunks_exact(768)
        .flat_map(|row| row[..640].iter().copied())
        .collect();
    let image = Image::new(
        Extent3d {
            width: 160,
            height: 128,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        packed,
        TextureFormat::Bgra8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD,
    );
    image
        .try_into_dynamic()
        .unwrap()
        .save("target/sdf-previews/bevy-viewport.png")
        .unwrap();
    // Switching either direction updates surface visibility and mesh activation.
    app.world_mut().resource_mut::<ViewportRender>().mode = ViewMode::Mesh;
    app.update();
    assert!(app.world().resource::<ViewportRender>().mesh_active);
    app.world_mut().resource_mut::<ViewportRender>().mode = ViewMode::Implicit;
    app.update();
    assert!(!app.world().resource::<ViewportRender>().mesh_active);
    app.world_mut().resource_mut::<Tree>().root.children.clear();
    app.update();
    let handle = &app.world().resource::<SurfaceMaterial>().0;
    assert_eq!(
        app.world()
            .resource::<Assets<SdfMaterial>>()
            .get(handle)
            .unwrap()
            .scene
            .settings
            .x,
        0
    );
}
