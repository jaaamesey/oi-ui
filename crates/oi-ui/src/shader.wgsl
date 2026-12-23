// Every primitive is one rectangle: a distance function, or a mask from the atlas.
struct Quad {
    @location(0) rect: vec4f,        // device pixels: x, y, w, h
    @location(1) uv: vec4f,          // atlas texels, or fractions of a picture
    @location(2) color: vec4f,       // straight alpha
    @location(3) clip: vec4f,        // rounded clip shape
    @location(4) shape: vec4f,       // radius, stroke width, blur, corner exponent (0 = atlas mask)
    @location(5) bounds: vec4f,      // plain clip rectangle: left, top, right, bottom
    @location(6) extra: vec4f,       // clip radius, whether the mask has its own colours, picture number
}
struct Out {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
    @location(1) texel: vec2f,
    @location(8) @interpolate(flat) uv: vec4f,
    @location(2) @interpolate(flat) rect: vec4f,
    @location(3) @interpolate(flat) color: vec4f,
    @location(4) @interpolate(flat) clip: vec4f,
    @location(5) @interpolate(flat) shape: vec4f,
    @location(6) @interpolate(flat) bounds: vec4f,
    @location(7) @interpolate(flat) extra: vec4f,
}
@group(0) @binding(0) var<uniform> screen: vec4f;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var colors: texture_2d<f32>;    // colours multiplied by alpha: emoji, or the picture
@group(0) @binding(3) var smooth_: sampler;

@vertex fn vs(@builtin(vertex_index) i: u32, q: Quad) -> Out {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    let grow = select(q.shape.z * 1.5 + 1.0, 0.0, q.shape.w == 0.0);
    let p = mix(q.rect.xy - grow, q.rect.xy + q.rect.zw + grow, corner);
    var o: Out;
    o.pos = vec4f(p.x / screen.x * 2.0 - 1.0, 1.0 - p.y / screen.y * 2.0, 0.0, 1.0);
    o.p = p;
    o.texel = q.uv.xy + corner * q.uv.zw;
    o.uv = q.uv; o.rect = q.rect; o.color = q.color; o.clip = q.clip; o.shape = q.shape; o.bounds = q.bounds; o.extra = q.extra;
    return o;
}

// Exponent 2 gives circular corners; higher gives continuous ones.
fn rounded(p: vec2f, rect: vec4f, r: f32, n: f32) -> f32 {
    let q = abs(p - rect.xy - rect.zw * 0.5) - rect.zw * 0.5 + r;
    let c = max(q, vec2f(0.0));
    var len = length(c);
    if (n > 2.0 && c.x > 0.0 && c.y > 0.0) { len = pow(pow(c.x, n) + pow(c.y, n), 1.0 / n); }
    return min(max(q.x, q.y), 0.0) + len - r;
}

@fragment fn fs(o: Out) -> @location(0) vec4f {
    if (o.p.x < o.bounds.x || o.p.y < o.bounds.y || o.p.x > o.bounds.z || o.p.y > o.bounds.w) { discard; }
    var a: f32;
    if (o.shape.w == 0.0) {
        a = select(textureLoad(atlas, vec2i(floor(o.texel)), 0).r, 1.0, o.extra.y > 0.0);
    } else {
        var d = rounded(o.p, o.rect, o.shape.x, o.shape.w);
        if (o.shape.y > 0.0) { d = abs(d + o.shape.y * 0.5) - o.shape.y * 0.5; }
        if (o.shape.z > 0.0) {
            // A Gaussian edge, by a logistic approximation of its integral.
            a = 1.0 / (1.0 + exp(d * 3.4 / o.shape.z));
        } else { a = clamp(0.5 - d, 0.0, 1.0); }
    }
    if (o.extra.x > 0.0) { a *= clamp(0.5 - rounded(o.p, o.clip, o.extra.x, 2.0), 0.0, 1.0); }
    a *= o.color.a;
    if (o.extra.y > 0.0) { return textureLoad(colors, vec2i(floor(o.texel)), 0) * a; }
    if (o.extra.z > 0.0) { return textureSampleLevel(colors, smooth_, o.uv.xy + clamp((o.p - o.rect.xy) / o.rect.zw, vec2f(0.0), vec2f(1.0)) * o.uv.zw, 0.0) * a; }
    return vec4f(o.color.rgb * a, a);
}
