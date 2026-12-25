struct Scene {
    // The turn of the model, its rows; w: the middle it turns around.
    right: vec4<f32>,
    up: vec4<f32>,
    front: vec4<f32>,
    // Half the picture in metres (x, y), the distance of the eye, how many pixels lie from one fine line to the next.
    view: vec4<f32>,
    ground: vec4<f32>,
    light: vec4<f32>,
    // The colour of each part, last of what hangs on the figure; w: 1 while it is hurt.
    tones: array<vec4<f32>, 7>,
}

@group(0) @binding(0) var<uniform> scene: Scene;

struct Out {
    @builtin(position) place: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) eye: vec3<f32>,
    @location(2) tone: vec4<f32>,
}

@vertex
fn vs_main(@location(0) point: vec3<f32>, @location(1) normal: vec4<f32>, @location(2) part: u32) -> Out {
    let p = point - vec3(scene.right.w, scene.up.w, scene.front.w);
    let seen = vec3(dot(scene.right.xyz, p), dot(scene.up.xyz, p), dot(scene.front.xyz, p));
    // 1 in the middle of the model, less towards the eye. The depth is 0 at half the distance, 1 at one and a half.
    let w = 1.0 - seen.z / scene.view.z;
    var out: Out;
    out.place = vec4(seen.xy / scene.view.xy, 1.5 * w - 0.75, w);
    out.normal = vec3(dot(scene.right.xyz, normal.xyz), dot(scene.up.xyz, normal.xyz), dot(scene.front.xyz, normal.xyz));
    out.eye = vec3(-seen.xy, scene.view.z - seen.z);
    out.tone = scene.tones[min(part, 6u)];
    return out;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let facing = clamp(abs(dot(n, normalize(in.eye))), 0.0, 1.0);
    let rim = pow(1.0 - facing, 2.6);
    let lamp = max(dot(n, normalize(vec3(-0.45, 0.7, 0.55))), 0.0);
    let gleam = pow(max(dot(n, normalize(vec3(-0.3, 0.45, 1.0))), 0.0), 28.0);
    // Fine lines across.
    let line = 0.92 + 0.08 * cos(in.place.y * 6.2831853 / scene.view.w);
    let hurt = in.tone.w;
    let share = clamp((0.09 + 0.22 * hurt + 0.30 * lamp + 1.15 * rim) * line, 0.0, 1.0);
    var ink = mix(scene.ground.rgb, in.tone.rgb, share);
    ink = mix(ink, scene.light.rgb, clamp(0.22 * gleam + 0.45 * rim * rim, 0.0, 0.6));
    let cover = clamp(0.74 + 0.12 * hurt + 0.26 * rim, 0.0, 1.0);
    return vec4(ink * cover, cover);
}
