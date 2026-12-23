// Glass. It has a pipeline of its own, only made once something is glass. All of shader.wgsl goes before this.
// `extra.z` is the picture of what's behind, `uv` the part of it that's behind this, and `color` how many pixels go in one of layout's, and the opacity.
// `more.w` says what it is: 0 is a box, above that is a letter, and below, shapes that run together, or their shadow.

// One of the shapes that run together. `corner` is its radius, exponent, and how far in its middle is.
struct Drop { rect: vec4f, corner: vec4f, color: vec4f }
@group(1) @binding(0) var<storage, read> drops: array<Drop>;

// How much further in the light comes from, `at` pixels from the edge of glass whose rim is `rim` wide. Measured from Apple's,
// by finding what's behind each ring of it: the rim mirrors what's inside.
fn bend(at: f32, rim: f32) -> f32 {
    // Fading out rather than stopping, or there'd be a line where it does.
    return 3.6 * rim * (1.0 - smoothstep(0.0, 1.7 * rim, at));
}
fn behind(o: Out, p: vec2f) -> vec4f { return textureSampleLevel(colors, smooth_, o.uv.xy + clamp((p - o.rect.xy) / o.rect.zw, vec2f(0.0), vec2f(1.0)) * o.uv.zw, 0.0); }
// What's behind, seen through the glass. `out_` is which way the nearest edge is and `deep` how far in the middle is.
fn glass(o: Out, at: f32, out_: vec2f, deep: f32) -> vec3f {
    let thick = o.shape.y;
    let rim = min(thick * 0.315, deep * 0.36);
    // Past the rim it's flat, which is most of it.
    if (at > max(1.7 * rim, max(1.5 * thick, 1.6 * o.color.x))) { return behind(o, o.p).rgb; }
    let far = bend(at, rim);
    // Blue bends more than red.
    var c: vec3f;
    for (var i = 0; i < 3; i++) {
        c[i] = behind(o, o.p - out_ * far * (0.97 + 0.03 * f32(i)))[i];
    }
    // Light from the top left, caught by the edge facing it and, having gone through, by the one opposite.
    let px = o.color.x;
    let facing = dot(out_, vec2f(-0.5, -0.866));
    let lit = pow(abs(facing), 1.5) * select(0.9, 1.0, facing > 0.0);
    let line = 1.0 - smoothstep(0.4 * px, 1.6 * px, at);
    let sheen = exp(-at / (0.22 * thick)) * (0.25 + lit) * 0.26;
    c *= 1.0 - 0.10 * exp(-at / (0.35 * thick)) * (1.0 - lit);
    // It's mostly the light from behind that shines at the edge, so it keeps its colour.
    let bright = clamp(c * 1.5 + 0.28, vec3f(0.0), vec3f(1.0));
    return mix(c, mix(bright, vec3f(1.0), 0.35 * lit), clamp(line * (0.42 + 0.5 * lit) + sheen, 0.0, 1.0));
}
// A letter's field: how far in, in 16 bits, and which way is out. See `Mask::field`.
fn cell(at: vec2f, i: vec2f, size: vec2f) -> vec3f {
    let c = vec2i(at + clamp(i, vec2f(0.0), size - 1.0) * vec2f(4.0, 1.0));
    let v = vec4f(textureLoad(atlas, c, 0).r, textureLoad(atlas, c + vec2i(1, 0), 0).r, textureLoad(atlas, c + vec2i(2, 0), 0).r, textureLoad(atlas, c + vec2i(3, 0), 0).r) * 255.0;
    return vec3f((v.x * 256.0 + v.y - 32768.0) / 64.0, (v.zw - 127.5) / 127.5);
}
fn letter(o: Out) -> vec4f {
    let p = (o.p - o.rect.xy) / o.rect.zw * o.more.zw - 0.5;
    let i = floor(p);
    let f = fract(p);
    let across = mix(mix(cell(o.more.xy, i, o.more.zw), cell(o.more.xy, i + vec2f(1.0, 0.0), o.more.zw), f.x), mix(cell(o.more.xy, i + vec2f(0.0, 1.0), o.more.zw), cell(o.more.xy, i + 1.0, o.more.zw), f.x), f.y);
    let at = across.x * o.rect.z / o.more.z;
    return vec4f(glass(o, max(at, 0.0), across.yz, max(o.shape.x, 0.5)), 1.0) * clamp(at + 0.5, 0.0, 1.0);
}

struct Fused { at: vec3f, deep: f32, color: vec4f }
// The first `count` shapes from `first` on, as one. Where two are within `by` there's a neck between them, which is some of each.
fn fused(p: vec2f, first: u32, count: u32, by: f32) -> Fused {
    let d = drops[first];
    var all = Fused(edge(p, d.rect, d.corner.x, d.corner.y), d.corner.z, d.color);
    for (var i = first + 1u; i < first + count; i++) {
        let d = drops[i];
        let one = edge(p, d.rect, d.corner.x, d.corner.y);
        let h = max(by - abs(one.x - all.at.x), 0.0) / by;
        let share = select(h * 0.5, 1.0 - h * 0.5, one.x < all.at.x);
        let out_ = mix(all.at.yz, one.yz, share);
        // Only where their edges face different ways, or drops on top of each other would swell.
        let neck = clamp(1.0 - dot(one.yz, all.at.yz), 0.0, 1.0);
        all = Fused(vec3f(min(one.x, all.at.x) - h * h * by * 0.25 * neck, out_ / max(length(out_), 1e-4)), mix(all.deep, d.corner.z, share), mix(all.color, d.color, share));
    }
    return all;
}

@fragment fn fs_glass(o: Out) -> @location(0) vec4f {
    if (o.p.x < o.bounds.x || o.p.y < o.bounds.y || o.p.x > o.bounds.z || o.p.y > o.bounds.w) { discard; }
    let a = cut(o) * o.color.a;
    if (o.more.w > 0.0) { return letter(o) * a; }
    if (o.more.w < 0.0) {
        let f = fused(o.p, u32(o.more.x), u32(o.more.y), -o.more.w);
        if (o.shape.z > 0.0) { return vec4f(o.color.rgb, 1.0) * (a / (1.0 + exp(f.at.x * 3.4 / o.shape.z))); }
        let c = glass(o, max(-f.at.x, 0.0), f.at.yz, f.deep);
        return vec4f(mix(c, f.color.rgb, f.color.a), 1.0) * (a * clamp(0.5 - f.at.x, 0.0, 1.0));
    }
    let e = edge(o.p, o.rect, o.shape.x, o.shape.w);
    return vec4f(glass(o, max(-e.x, 0.0), e.yz, min(o.rect.z, o.rect.w) * 0.5), 1.0) * (a * clamp(0.5 - e.x, 0.0, 1.0));
}
