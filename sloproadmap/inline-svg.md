# Inline SVG

An `<img>` is a picture: decoded once, drawn as a texture. Inline SVG would be interface: its parts are elements, so any attribute can follow a signal or be animated.

```rust
<svg box="0 0 24 24">
    <circle cx=12 cy=12 r={8.0 + pulse} fill=primary />
    <path d={sparkline(&points)} stroke=on_surface width=2 />
</>
```

- **Fits the graph as it is.** Each shape is an element whose paint is one node. Changing `r` recomputes that shape and redraws its rectangle, nothing else. Shapes take no part in layout; the `<svg>` does.
- **Drawing.** `raster.rs` already fills and strokes paths, so a shape is a mask in the atlas. That's fine for things that change now and then. A shape that changes every frame would redo its mask on the CPU and fill the atlas, so circles, rectangles and lines should use the distance functions in `shader.wgsl`, and paths need either a mask of their own that's overwritten or curves drawn on the GPU.
- **Reuse.** `icon` becomes an `<svg>` with one path.
- **Open:** gradients, clip paths, groups with transforms (`dx`/`dy`/`opacity` exist, rotation and scale don't), whether pasted SVG should work unchanged, and text inside SVG.
