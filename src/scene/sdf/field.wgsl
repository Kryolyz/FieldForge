#define_import_path fieldforge::sdf_field

struct Instruction {
    world_to_local: mat4x4<f32>,
    parameters: vec4<f32>,
    metadata: vec4<u32>,
}
struct Scene {
    lower: vec4<f32>,
    upper: vec4<f32>,
    settings: vec4<u32>,
}
@group(2) @binding(0) var<uniform> scene: Scene;
@group(2) @binding(1) var<storage, read> instructions: array<Instruction>;

fn primitive(kind: u32, p: vec3<f32>, d: vec4<f32>) -> f32 {
    switch kind {
        case 1u: { return length(p) - d.x; }
        case 2u: {
            let q = abs(p) - d.xyz * 0.5;
            return length(max(q, vec3<f32>(0.0))) + min(max(q.x, max(q.y, q.z)), 0.0);
        }
        case 3u: {
            let q = vec2<f32>(length(p.xz) - d.x, abs(p.y) - d.y * 0.5);
            return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0);
        }
        case 4u: {
            let q = abs(p) - d.xyz * 0.5;
            let slope = d.y / d.z;
            return max(max(q.x, max(q.y, q.z)), (p.y - slope * p.z) / sqrt(1.0 + slope * slope));
        }
        default: {
            let slope = d.y / (d.x * 0.5);
            return max(-p.y, max((p.y + slope * abs(p.x) - d.y), (p.y + slope * abs(p.z) - d.y)) / sqrt(1.0 + slope * slope));
        }
    }
}
fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 { return min(a, b); }
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}
fn combine(op: u32, a: f32, b: f32, k: f32) -> f32 {
    switch op {
        case 17u: { return max(a, -b); }
        case 18u: { return max(a, b); }
        case 19u: { return -smooth_min(-a, b, k); }
        case 20u: { return -smooth_min(-a, -b, k); }
        case 21u: { return smooth_min(a, b, k); }
        case 23u: { return min(max(a, -b), max(b, -a)); }
        default: { return min(a, b); }
    }
}
// Every primitive is a 1-Lipschitz distance or distance bound. Rigid transforms,
// min/max/negation, and this polynomial smooth-min preserve that bound.
fn field(p: vec3<f32>) -> f32 {
    var stack: array<f32, 64>;
    var top = 0u;
    for (var i = 0u; i < scene.settings.x; i++) {
        let instruction = instructions[i];
        let kind = instruction.metadata.x;
        if kind < 16u {
            let local = (instruction.world_to_local * vec4<f32>(p, 1.0)).xyz;
            stack[top] = primitive(kind, local, instruction.parameters);
            top++;
        } else {
            let b = stack[top - 1u];
            let a = stack[top - 2u];
            top--;
            stack[top - 1u] = combine(kind, a, b, instruction.parameters.w);
        }
    }
    return stack[0];
}
