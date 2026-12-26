// The models of the desk: solid faces and, over them, the lines of their edges.
struct Scene {
    // The turn of the model, its rows; w: how far a part is lifted, the height it turns around, the size of a unit.
    right: vec4<f32>,
    up: vec4<f32>,
    front: vec4<f32>,
    // How far the model reaches (x, y, z); w: 1 for the lines.
    half: vec4<f32>,
    // The size of the picture (x, y) and the place of the model in it (z, w).
    room: vec4<f32>,
    // The tilt (x, y); z: how much of all is coloured; w: the sides of the shield, 6 for the parts of the body.
    tilt: vec4<f32>,
    heat: vec4<f32>,
    flash: vec4<f32>,
    hot: vec4<f32>,
    tint: vec4<f32>,
    edge: vec4<f32>,
    parts: array<vec4<f32>, 6>,
}

@group(0) @binding(0) var<uniform> scene: Scene;

struct Out {
    @builtin(position) place: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) at: vec3<f32>,
}

@vertex
fn vs_main(@location(0) point: vec3<f32>, @location(1) normal: vec4<f32>) -> Out {
    var p = point;
    p.y += scene.right.w;
    var out: Out;
    out.at = p / scene.half.xyz;
    p.y -= scene.up.w;
    p = vec3(dot(scene.right.xyz, p), dot(scene.up.xyz, p), dot(scene.front.xyz, p));
    p.y += scene.up.w;
    out.normal = vec3(dot(scene.right.xyz, normal.xyz), dot(scene.up.xyz, normal.xyz), dot(scene.front.xyz, normal.xyz));
    let k = scene.front.w;
    let s = vec2(scene.room.z + p.x * k, scene.room.w - p.y * k * scene.tilt.x + p.z * k * scene.tilt.y);
    let near = -(p.z * scene.tilt.x + p.y * scene.tilt.y) / 40.0 - 0.0025 * scene.half.w;
    out.place = vec4(s.x / scene.room.x * 2.0 - 1.0, 1.0 - s.y / scene.room.y * 2.0, near * 0.5 + 0.5, 1.0);
    return out;
}

fn soft(v: f32) -> f32 {
    let t = clamp(v * 2.4 + 0.5, 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn part_of(b: vec3<f32>) -> i32 {
    let x = b.x;
    let y = b.y * 0.5;
    let a = abs(x);
    let z = clamp((y - 0.6) / 0.15, 0.0, 1.0);
    if y > 0.86 && a < 0.38 { return 0; }
    if y > 0.42 && a > 0.67 - 0.17 * z { return select(3, 2, x < 0.0); }
    if y < 0.5 { return select(5, 4, x < 0.0); }
    return 1;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let q = in.at;
    let sides = i32(scene.tilt.w + 0.5);
    var hot = scene.hot.rgb;
    var all = scene.tilt.z;
    if sides == 6 {
        hot = scene.parts[part_of(q)].rgb;
        all = select(0.0, 1.0, max(hot.r, max(hot.g, hot.b)) > 0.01);
    }
    let back = soft(q.z);
    let side = soft(abs(q.x) * 1.25 - abs(q.z));
    let r = soft(q.x * 3.0);
    var m = vec4(0.0);
    if sides == 4 {
        m = vec4((1.0 - side) * (1.0 - back), (1.0 - side) * back, side * (1.0 - r), side * r);
    } else if sides == 2 {
        m = vec4(1.0 - back, back, 0.0, 0.0);
    }
    let h = clamp(max(dot(m, scene.heat), dot(m, scene.flash)) + all, 0.0, 1.0);
    var n = vec3(0.0, 0.4, 0.9);
    if length(in.normal) > 0.05 { n = normalize(in.normal); }
    let f = abs(dot(n, vec3(0.0, scene.tilt.y, scene.tilt.x)));
    let up = n.y * 0.5 + 0.5;
    let rim = pow(clamp(1.0 - f, 0.0, 1.0), 2.2);
    if scene.half.w > 0.5 {
        let c = mix(mix(scene.edge.rgb, vec3(1.0), 0.55), hot, h * 0.85);
        let cover = 0.1 + 0.3 * up * up + 0.1 * h;
        return vec4(c * cover, cover);
    }
    var c = mix(scene.tint.rgb * 0.15, scene.tint.rgb * 0.6, up * 0.75 + f * 0.2) + scene.edge.rgb * rim * 0.55;
    c = mix(c, hot * (0.22 + 0.6 * up * up + 0.7 * rim), h * select(0.66, 0.9, sides == 6));
    return vec4(c * 0.93, 0.93);
}
