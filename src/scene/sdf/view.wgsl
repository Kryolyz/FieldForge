#import bevy_pbr::mesh_view_bindings::view
#import fieldforge::sdf_field::{field, scene}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32((index << 1u) & 2u);
    let y = f32(index & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}
struct Hit {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}
fn unproject(ndc: vec3<f32>) -> vec3<f32> {
    let p = view.world_from_clip * vec4<f32>(ndc, 1.0);
    return p.xyz / p.w;
}
fn pixel_size(p: vec3<f32>) -> f32 {
    let clip = view.clip_from_world * vec4<f32>(p, 1.0);
    let ndc = clip.xyz / clip.w;
    return length(unproject(ndc + vec3<f32>(2.0 / view.viewport.z, 0.0, 0.0)) - p);
}
// Slabs explicitly handle zero directions, including rays on a box boundary.
fn interval(origin: vec3<f32>, direction: vec3<f32>) -> vec2<f32> {
    var lo = 0.0;
    var hi = 1e30;
    for (var i = 0u; i < 3u; i++) {
        if abs(direction[i]) < 1e-8 {
            if origin[i] < scene.lower[i] || origin[i] > scene.upper[i] { return vec2<f32>(1.0, -1.0); }
        } else {
            let a = (scene.lower[i] - origin[i]) / direction[i];
            let b = (scene.upper[i] - origin[i]) / direction[i];
            lo = max(lo, min(a, b));
            hi = min(hi, max(a, b));
        }
    }
    return vec2<f32>(lo, hi);
}
@fragment
fn fragment(@builtin(position) fragment_position: vec4<f32>) -> Hit {
    if scene.settings.x == 0u { discard; }
    let uv = (fragment_position.xy - view.viewport.xy) / view.viewport.zw;
    let xy = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let origin = unproject(vec3<f32>(xy, 1.0));
    let direction = normalize(unproject(vec3<f32>(xy, 0.0001)) - origin);
    let limits = interval(origin, direction);
    if limits.x > limits.y { discard; }
    var t = limits.x;
    var steps = 0u;
    var found = false;
    // abs(field) also traces the exit when the near plane starts inside a solid.
    for (var i = 0u; i < 256u; i++) {
        steps = i;
        let p = origin + direction * t;
        let epsilon = max(scene.lower.w, pixel_size(p) * 0.15);
        let distance = abs(field(p));
        if distance <= epsilon { found = true; break; }
        t += distance * 0.9;
        if t > limits.y { break; }
    }
    if !found { discard; }
    // Safeguarded local Newton refinement improves depth without requiring the
    // field to be an exact distance. Only accept steps that reduce the residual.
    for (var i = 0u; i < 3u; i++) {
        let p = origin + direction * t;
        let e = max(scene.lower.w, pixel_size(p) * 0.1);
        let value = field(p);
        let derivative = (field(p + direction * e) - field(p - direction * e)) / (2.0 * e);
        if abs(derivative) < 0.05 { break; }
        let candidate = clamp(t - clamp(value / derivative, -e * 4.0, e * 4.0), limits.x, limits.y);
        if abs(field(origin + direction * candidate)) >= abs(value) { break; }
        t = candidate;
    }
    let p = origin + direction * t;
    let epsilon = max(scene.lower.w, pixel_size(p) * 0.15);
    let e = epsilon * 0.5;
    let dx = vec3<f32>(e, 0.0, 0.0);
    let dy = vec3<f32>(0.0, e, 0.0);
    let dz = vec3<f32>(0.0, 0.0, e);
    let gradient = vec3<f32>(field(p + dx) - field(p - dx), field(p + dy) - field(p - dy), field(p + dz) - field(p - dz));
    let n = normalize(gradient + vec3<f32>(1e-20));
    let v = -direction;
    let key = normalize(vec3<f32>(-0.4, 0.8, 0.6));
    let fill = normalize(vec3<f32>(0.7, 0.2, -0.5));
    var occlusion = 0.0;
    let radius = max(scene.lower.w * 20.0, length(scene.upper.xyz - scene.lower.xyz) * 0.015);
    for (var i = 1u; i <= 4u; i++) {
        let h = radius * f32(i) / 4.0;
        occlusion += max(h - field(p + n * h), 0.0) / h * 0.20;
    }
    let ambient = clamp(1.0 - occlusion, 0.3, 1.0);
    let diffuse = 0.22 + 0.58 * max(dot(n, key), 0.0) + 0.20 * max(dot(n, fill), 0.0);
    let specular = pow(max(dot(n, normalize(key + v)), 0.0), 64.0) * 0.22;
    let rim = pow(1.0 - abs(dot(n, v)), 4.0) * 0.12;
    var color = vec3<f32>(0.38, 0.57, 0.69) * diffuse * ambient + vec3<f32>(specular + rim);
    if scene.settings.y == 1u { color = n * 0.5 + 0.5; }
    if scene.settings.y == 2u { color = mix(vec3<f32>(0.08, 0.3, 0.6), vec3<f32>(1.0, 0.15, 0.04), f32(steps) / 128.0); }
    let clip = view.clip_from_world * vec4<f32>(p, 1.0);
    var hit: Hit;
    hit.color = vec4<f32>(color, 1.0);
    hit.depth = clip.z / clip.w;
    return hit;
}
