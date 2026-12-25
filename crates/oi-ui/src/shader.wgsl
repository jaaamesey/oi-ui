// Every primitive is one rectangle: a distance function, or a mask from the atlas.
struct Quad {
    @location(0) rect: vec4f,        // device pixels: x, y, w, h
    @location(1) uv: vec4f,          // atlas texels, or fractions of a picture, or where a gradient or an arc goes
    @location(2) color: vec4f,       // straight alpha
    @location(3) clip: vec4f,        // rounded clip shape
    @location(4) shape: vec4f,       // radius, stroke width (of what's behind: how thick the glass is), blur, corner exponent (0 = atlas mask, which has how it's turned in the first two)
    @location(5) bounds: vec4f,      // plain clip rectangle: left, top, right, bottom
    @location(6) extra: vec4f,       // clip corner (see `cut`), whether the mask has its own colours (-1 for an arc), picture number, gradient (below 0 goes outwards)
    @location(7) more: vec4f,        // where a gradient in letters, an arc or in how blurred it is goes, or 1 for a picture whose pixels stay squares, or where in the atlas the field of a letter of glass is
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
    @location(9) @interpolate(flat) more: vec4f,
}
@group(0) @binding(0) var<uniform> screen: vec4f;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var colors: texture_2d<f32>;    // colours multiplied by alpha: emoji, or the picture
@group(0) @binding(3) var smooth_: sampler;
@group(0) @binding(4) var ramps: texture_2d<f32>;     // a gradient in each row, multiplied by alpha

// Whether it's a letter that has been turned: by the cosine and sine that are where other shapes have their radius.
fn turned(shape: vec4f) -> bool { return shape.w == 0.0 && any(shape.xy != vec2f(0.0)); }
@vertex fn vs(@builtin(vertex_index) i: u32, q: Quad) -> Out {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    let grow = select(q.shape.z * 1.5 + 1.0, 0.0, q.shape.w == 0.0);
    var p = mix(q.rect.xy - grow, q.rect.xy + q.rect.zw + grow, corner);
    if (turned(q.shape)) { p = q.rect.xy + mat2x2f(q.shape.xy, vec2f(-q.shape.y, q.shape.x)) * (corner * q.rect.zw); }
    var o: Out;
    o.pos = vec4f(p.x / screen.x * 2.0 - 1.0, 1.0 - p.y / screen.y * 2.0, 0.0, 1.0);
    o.p = p;
    o.texel = q.uv.xy + corner * q.uv.zw;
    o.uv = q.uv; o.rect = q.rect; o.color = q.color; o.clip = q.clip; o.shape = q.shape; o.bounds = q.bounds; o.extra = q.extra; o.more = q.more;
    return o;
}

// How far out of a rounded box a point is, and which way its nearest edge faces. Corners are circles where `n` is 2, and
// start more gradually where it's higher: see `corner` in gpu.rs.
fn edge(p: vec2f, rect: vec4f, r: f32, n: f32) -> vec3f {
    let at = p - rect.xy - rect.zw * 0.5;
    let side = select(vec2f(-1.0), vec2f(1.0), at >= vec2f(0.0));
    let q = abs(at) - rect.zw * 0.5 + r;
    if (min(q.x, q.y) <= 0.0) { return vec3f(max(q.x, q.y) - r, side * select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), q.x > q.y)); }
    if (n == 2.0) { let len = length(q); return vec3f(len - r, side * q / len); }
    let far = max(q.x, q.y);
    let u = q / far;
    let slope = pow(u, vec2f(n - 1.0));
    let sum = dot(slope, u);
    let grad = slope / pow(sum, (n - 1.0) / n);
    // Distances grow slower across a corner than along its sides.
    let g = length(grad);
    return vec3f((far * pow(sum, 1.0 / n) - r) / g, side * grad / g);
}
fn rounded(p: vec2f, rect: vec4f, r: f32, n: f32) -> f32 { return edge(p, rect, r, n).x; }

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

fn ramp(line: vec4f, row: f32, p: vec2f) -> vec4f {
    let along = select(length((p - line.xy) * line.zw), dot(p - line.xy, line.zw), row > 0.0);
    let size = vec2f(textureDimensions(ramps));
    return textureSampleLevel(ramps, smooth_, vec2f(clamp(along, 0.0, 1.0) * (size.x - 1.0) + 0.5, abs(row) - 0.5) / size, 0.0);
}

// The rounded clip. Its radius and exponent share a number: whole sixteenths of a pixel, and then half of what the exponent is over 2.
fn cut(o: Out) -> f32 {
    if (o.extra.x == 0.0) { return 1.0; }
    return clamp(0.5 - rounded(o.p, o.clip, floor(o.extra.x) / 16.0, 2.0 + 2.0 * fract(o.extra.x)), 0.0, 1.0);
}
@fragment fn fs(o: Out) -> @location(0) vec4f {
    if (o.p.x < o.bounds.x || o.p.y < o.bounds.y || o.p.x > o.bounds.z || o.p.y > o.bounds.w) { discard; }
    var a: f32;
    if (turned(o.shape)) {
        a = select(textureSampleLevel(atlas, smooth_, o.texel / vec2f(textureDimensions(atlas)), 0.0).r, 1.0, o.extra.y > 0.0);
    } else if (o.shape.w == 0.0) {
        a = select(textureLoad(atlas, vec2i(floor(o.texel)), 0).r, 1.0, o.extra.y > 0.0);
    } else {
        var d = rounded(o.p, o.rect, o.shape.x, o.shape.w);
        if (o.extra.y < 0.0) { d = arc(o.p, o.rect, o.shape.y, o.uv.x, o.uv.y); }
        else if (o.shape.y > 0.0) { d = abs(d + o.shape.y * 0.5) - o.shape.y * 0.5; }
        if (o.shape.z > 0.0) {
            // A Gaussian edge, by a logistic approximation of its integral.
            a = 1.0 / (1.0 + exp(d * 3.4 / o.shape.z));
        } else { a = clamp(0.5 - d, 0.0, 1.0); }
    }
    a *= cut(o) * o.color.a;
    if (o.extra.y > 0.0 && turned(o.shape)) { return textureSampleLevel(colors, smooth_, o.texel / vec2f(textureDimensions(colors)), 0.0) * a; }
    if (o.extra.y > 0.0) { return textureLoad(colors, vec2i(floor(o.texel)), 0) * a; }
    // One of several blurs, where that much is about right: up from the one below, and gone once the next is all there.
    if (o.extra.z > 0.0 && any(o.more.zw != vec2f(0.0))) {
        let most = dot(o.p - o.more.xy, o.more.zw);
        a *= clamp((most - o.color.x) / (o.color.y - o.color.x), 0.0, 1.0) * (1.0 - clamp((most - o.color.z) / (o.color.z - o.color.y), 0.0, 1.0));
    }
    if (o.extra.z > 0.0) {
        var at = o.uv.xy + clamp((o.p - o.rect.xy) / o.rect.zw, vec2f(0.0), vec2f(1.0)) * o.uv.zw;
        // Going past the end of a picture means it repeats, and its last pixels run into the first.
        let over = o.uv.xy + o.uv.zw > vec2f(1.0001);
        let size = vec2f(textureDimensions(colors));
        if (any(over) && o.more.x != 1.0) {
            let p = at * size - 0.5;
            let u = vec4f(floor(p), floor(p) + 1.0);
            let w = select(clamp(u, vec4f(0.0), size.xyxy - 1.0), u - floor(u / size.xyxy) * size.xyxy, over.xyxy);
            let by = fract(p);
            return mix(mix(textureLoad(colors, vec2i(w.xy), 0), textureLoad(colors, vec2i(w.zy), 0), by.x), mix(textureLoad(colors, vec2i(w.xw), 0), textureLoad(colors, vec2i(w.zw), 0), by.x), by.y) * a;
        }
        at = select(at, fract(at), over);
        // The middle of the nearest pixel, for those that are to stay squares.
        if (o.more.x == 1.0 && all(o.more.zw == vec2f(0.0))) { at = (min(floor(at * size), size - 1.0) + 0.5) / size; }
        return textureSampleLevel(colors, smooth_, at, 0.0) * a;
    }
    if (o.extra.w != 0.0) {
        if (o.shape.w == 0.0 || o.extra.y < 0.0) { return ramp(o.more, o.extra.w, o.p) * a; }
        return ramp(o.uv, o.extra.w, o.p) * a;
    }
    return vec4f(o.color.rgb * a, a);
}

// How much of what's drawn already stays: as much as there is on another sheet, or as much as there isn't.
@fragment fn fs_mask(o: Out) -> @location(0) vec4f {
    let a = textureLoad(colors, vec2i(floor(o.p)), 0).a;
    return vec4f(select(a, 1.0 - a, o.color.x > 0.0));
}

// A picture that goes somewhere else. `color` turns and scales it, `shape` is where that ends up and how much further away it gets,
// and `more` how much of it there is.
struct Posed {
    @builtin(position) pos: vec4f,
    @location(0) at: vec2f,
    @location(1) @interpolate(flat) clip: vec4f,
    @location(2) @interpolate(flat) bounds: vec4f,
    @location(3) @interpolate(flat) extra: vec4f,
    @location(4) @interpolate(flat) uv: vec4f,
    @location(5) @interpolate(flat) much: f32,
}
@vertex fn vs_pose(@builtin(vertex_index) i: u32, q: Quad) -> Posed {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    let p = q.rect.xy + corner * q.rect.zw;
    let w = max(1.0 + dot(q.shape.zw, p), 0.05);
    let to = vec2f(dot(q.color.xy, p), dot(q.color.zw, p)) + q.shape.xy;
    var o: Posed;
    o.pos = vec4f(to.x / screen.x * 2.0 - w, w - to.y / screen.y * 2.0, 0.0, w);
    o.at = q.uv.xy + corner * q.uv.zw;
    o.clip = q.clip; o.bounds = q.bounds; o.extra = q.extra; o.uv = q.uv; o.much = q.more.x;
    return o;
}
@fragment fn fs_pose(o: Posed) -> @location(0) vec4f {
    // Four samples for each pixel, as it may be of several.
    let a = dpdx(o.at) * 0.25;
    let b = dpdy(o.at) * 0.25;
    let p = o.pos.xy;
    if (p.x < o.bounds.x || p.y < o.bounds.y || p.x > o.bounds.z || p.y > o.bounds.w) { discard; }
    var sum: vec4f;
    if (all(abs(a + b) * vec2f(textureDimensions(colors)) < vec2f(0.2501))) { sum = textureSampleLevel(colors, smooth_, o.at, 0.0); }
    else { sum = 0.25 * (textureSampleLevel(colors, smooth_, o.at + a + b, 0.0) + textureSampleLevel(colors, smooth_, o.at + a - b, 0.0) + textureSampleLevel(colors, smooth_, o.at - a + b, 0.0) + textureSampleLevel(colors, smooth_, o.at - a - b, 0.0)); }
    var cut_ = 1.0;
    if (o.extra.x != 0.0) { cut_ = clamp(0.5 - rounded(p, o.clip, floor(o.extra.x) / 16.0, 2.0 + 2.0 * fract(o.extra.x)), 0.0, 1.0); }
    return sum * cut_ * o.much;
}

// Blurring, a step at a time. `rect` is what's drawn, `uv` where in the picture before that starts and how many of its pixels go
// in each, `bounds` the part of it that counts, `shape` the size of what's drawn on, and `extra` which way and how far to spread.
@vertex fn vs_step(@builtin(vertex_index) i: u32, q: Quad) -> Out {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    let p = q.rect.xy + corner * q.rect.zw;
    var o: Out;
    o.pos = vec4f(p.x / q.shape.x * 2.0 - 1.0, 1.0 - p.y / q.shape.y * 2.0, 0.0, 1.0);
    o.p = q.uv.xy + corner * q.rect.zw * q.uv.zw;
    o.uv = q.uv; o.bounds = q.bounds; o.extra = q.extra;
    return o;
}
@fragment fn fs_step(o: Out) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(colors));
    let from_ = o.bounds.xy + 0.5;
    let to = o.bounds.zw - 0.5;
    if (o.extra.z == 0.0) {
        if (o.uv.z == 2.0) { return textureSampleLevel(colors, smooth_, clamp(o.p, from_, to) / size, 0.0); }
        // Sixteen pixels in four goes, as each is between four of them.
        return 0.25 * (textureSampleLevel(colors, smooth_, clamp(o.p + vec2f(-1.0, -1.0), from_, to) / size, 0.0) + textureSampleLevel(colors, smooth_, clamp(o.p + vec2f(1.0, -1.0), from_, to) / size, 0.0)
            + textureSampleLevel(colors, smooth_, clamp(o.p + vec2f(-1.0, 1.0), from_, to) / size, 0.0) + textureSampleLevel(colors, smooth_, clamp(o.p + vec2f(1.0, 1.0), from_, to) / size, 0.0));
    }
    // A Gaussian. Two pixels for each sample, by how far between them it is.
    let k = -0.5 / (o.extra.z * o.extra.z);
    let reach = o.extra.z * 3.0;
    var sum = textureSampleLevel(colors, smooth_, clamp(o.p, from_, to) / size, 0.0);
    var all = 1.0;
    for (var i = 1.0; i <= reach; i += 2.0) {
        let a = exp(k * i * i);
        let b = exp(k * (i + 1.0) * (i + 1.0));
        let by = (i + b / (a + b)) * o.extra.xy;
        sum += (a + b) * (textureSampleLevel(colors, smooth_, clamp(o.p + by, from_, to) / size, 0.0) + textureSampleLevel(colors, smooth_, clamp(o.p - by, from_, to) / size, 0.0));
        all += 2.0 * (a + b);
    }
    return sum / all;
}
