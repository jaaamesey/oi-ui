// Every primitive is one rectangle: a distance function, or a mask from the atlas.
struct Quad {
    @location(0) rect: vec4f,        // device pixels: x, y, w, h
    @location(1) uv: vec4f,          // atlas texels, or fractions of a picture, or where a gradient or an arc goes
    @location(2) color: vec4f,       // straight alpha
    @location(3) clip: vec4f,        // rounded clip shape
    @location(4) shape: vec4f,       // radius, stroke width (of what's behind: how thick the glass is), blur, corner exponent (0 = atlas mask)
    @location(5) bounds: vec4f,      // plain clip rectangle: left, top, right, bottom
    @location(6) extra: vec4f,       // clip radius, whether the mask has its own colours (-1 for an arc), picture number, gradient (below 0 goes outwards)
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
@group(0) @binding(4) var ramps: texture_2d<f32>;     // a gradient in each row, multiplied by alpha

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

// Part of a ring with round ends. Turns start at the top and go clockwise.
fn arc(p: vec2f, rect: vec4f, line: f32, from_: f32, sweep: f32) -> f32 {
    let q = p - rect.xy - rect.zw * 0.5;
    let r = (min(rect.z, rect.w) - line) * 0.5;
    let ring = abs(length(q) - r) - line * 0.5;
    if (sweep >= 1.0) { return ring; }
    let turn = fract(atan2(q.x, -q.y) / 6.2831853 - from_);
    if (turn <= sweep) { return ring; }
    let ends = vec2f(from_, from_ + sweep) * 6.2831853;
    return min(distance(q, r * vec2f(sin(ends.x), -cos(ends.x))), distance(q, r * vec2f(sin(ends.y), -cos(ends.y)))) - line * 0.5;
}

// Where a ray straight down through the glass comes out, from where it went in: Snell's law on a surface tilted by `slope`
// towards `out`. Always inwards, so all that's needed is right behind.
fn bend(out_: vec2f, slope: f32, depth: f32, index: f32) -> vec2f {
    let ray = refract(vec3f(0.0, 0.0, -1.0), normalize(vec3f(out_ * slope, 1.0)), 1.0 / index);
    return ray.xy / max(-ray.z, 0.1) * depth;
}
// What's behind, through a slab with rounded edges. It's flat in the middle, and rises from its rim as a superellipse, which
// meets the flat part without a visible line.
fn glass(o: Out) -> vec3f {
    let thick = o.shape.y;
    let rim = min(thick * 2.0, min(o.rect.z, o.rect.w) * 0.5);
    let e = vec2f(0.75, 0.0);
    let at = max(-rounded(o.p, o.rect, o.shape.x, o.shape.w), 0.0);
    var out_ = vec2f(rounded(o.p + e.xy, o.rect, o.shape.x, o.shape.w) - rounded(o.p - e.xy, o.rect, o.shape.x, o.shape.w),
        rounded(o.p + e.yx, o.rect, o.shape.x, o.shape.w) - rounded(o.p - e.yx, o.rect, o.shape.x, o.shape.w));
    out_ = out_ / max(length(out_), 1e-4);
    let x = clamp(at / rim, 0.015, 1.0);
    let left = pow(1.0 - x, 4.0);
    let height = pow(1.0 - left, 0.25);
    let slope = pow(1.0 - x, 3.0) * pow(1.0 - left, -0.75) * thick / rim;
    let depth = (height + 0.9) * thick;
    // Blue bends more than red.
    var c: vec3f;
    for (var i = 0; i < 3; i++) {
        let p = o.p + bend(out_, slope, depth, 1.46 + 0.05 * f32(i));
        c[i] = textureSampleLevel(colors, smooth_, o.uv.xy + clamp((p - o.rect.xy) / o.rect.zw, vec2f(0.0), vec2f(1.0)) * o.uv.zw, 0.0)[i];
    }
    c = max(mix(vec3f(dot(c, vec3f(0.2126, 0.7152, 0.0722))), c, 1.3), vec3f(0.0));
    // Light from the top left, caught by the edge facing it and, having gone through, by the one opposite.
    let px = o.color.x;
    let facing = dot(out_, vec2f(-0.5, -0.866));
    let lit = pow(abs(facing), 1.5) * select(0.6, 1.0, facing > 0.0);
    let line = 1.0 - smoothstep(0.4 * px, 1.6 * px, at);
    let sheen = exp(-at / (0.22 * thick)) * lit * 0.22;
    c *= 1.0 - 0.10 * exp(-at / (0.35 * thick)) * (1.0 - lit);
    return mix(c, vec3f(1.0), clamp(line * (0.12 + 0.68 * lit) + sheen, 0.0, 1.0));
}

@fragment fn fs(o: Out) -> @location(0) vec4f {
    if (o.p.x < o.bounds.x || o.p.y < o.bounds.y || o.p.x > o.bounds.z || o.p.y > o.bounds.w) { discard; }
    var a: f32;
    if (o.shape.w == 0.0) {
        a = select(textureLoad(atlas, vec2i(floor(o.texel)), 0).r, 1.0, o.extra.y > 0.0);
    } else {
        var d = rounded(o.p, o.rect, o.shape.x, o.shape.w);
        if (o.extra.y < 0.0) { d = arc(o.p, o.rect, o.shape.y, o.uv.x, o.uv.y); }
        else if (o.shape.y > 0.0 && o.extra.z == 0.0) { d = abs(d + o.shape.y * 0.5) - o.shape.y * 0.5; }
        if (o.shape.z > 0.0) {
            // A Gaussian edge, by a logistic approximation of its integral.
            a = 1.0 / (1.0 + exp(d * 3.4 / o.shape.z));
        } else { a = clamp(0.5 - d, 0.0, 1.0); }
    }
    if (o.extra.x > 0.0) { a *= clamp(0.5 - rounded(o.p, o.clip, o.extra.x, 2.0), 0.0, 1.0); }
    a *= o.color.a;
    if (o.extra.y > 0.0) { return textureLoad(colors, vec2i(floor(o.texel)), 0) * a; }
    if (o.extra.z > 0.0 && o.shape.y > 0.0) { return vec4f(glass(o), 1.0) * a; }
    if (o.extra.z > 0.0) { return textureSampleLevel(colors, smooth_, o.uv.xy + clamp((o.p - o.rect.xy) / o.rect.zw, vec2f(0.0), vec2f(1.0)) * o.uv.zw, 0.0) * a; }
    if (o.extra.w != 0.0) {
        let along = select(length((o.p - o.uv.xy) * o.uv.zw), dot(o.p - o.uv.xy, o.uv.zw), o.extra.w > 0.0);
        let size = vec2f(textureDimensions(ramps));
        return textureSampleLevel(ramps, smooth_, vec2f(clamp(along, 0.0, 1.0) * (size.x - 1.0) + 0.5, abs(o.extra.w) - 0.5) / size, 0.0) * a;
    }
    return vec4f(o.color.rgb * a, a);
}

// Blurring, a step at a time. `rect` is all of what's drawn on, `uv` where in the picture that starts and how many
// of its pixels go in each, `bounds` the part of it that counts, and `extra` which way and how far to spread.
@vertex fn vs_step(@builtin(vertex_index) i: u32, q: Quad) -> Out {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    var o: Out;
    o.pos = vec4f(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    o.p = q.uv.xy + corner * q.rect.zw * q.uv.zw;
    o.bounds = q.bounds; o.extra = q.extra;
    return o;
}
@fragment fn fs_halve(o: Out) -> @location(0) vec4f {
    return textureSampleLevel(colors, smooth_, clamp(o.p, o.bounds.xy + 0.5, o.bounds.zw - 0.5) / vec2f(textureDimensions(colors)), 0.0);
}
@fragment fn fs_spread(o: Out) -> @location(0) vec4f {
    let reach = i32(ceil(o.extra.z * 3.0));
    var sum = vec4f(0.0);
    var all = 0.0;
    for (var i = -reach; i <= reach; i++) {
        let w = exp(-0.5 * f32(i * i) / (o.extra.z * o.extra.z));
        sum += w * textureLoad(colors, vec2i(clamp(floor(o.p) + f32(i) * o.extra.xy, o.bounds.xy, o.bounds.zw - 1.0)), 0);
        all += w;
    }
    return sum / all;
}
