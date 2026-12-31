#include <metal_stdlib>
using namespace metal;

struct Vertex {
    packed_float2 pos;
    packed_float2 uv;
    packed_uchar4 color;
};

struct Fragment {
    float4 position [[position]];
    float4 color;
    float2 uv;
};

vertex Fragment egui_vertex(uint id [[vertex_id]],
                            const device Vertex* vertices [[buffer(0)]],
                            constant float2& screen_points [[buffer(1)]]) {
    const device Vertex& in = vertices[id];
    float2 pos = float2(in.pos) / screen_points;
    Fragment out;
    out.position = float4(2.0 * pos.x - 1.0, 1.0 - 2.0 * pos.y, 0.0, 1.0);
    out.color = float4(uchar4(in.color)) / 255.0;
    out.uv = in.uv;
    return out;
}

// Interleaved gradient noise (Jimenez 2014), as every egui backend dithers.
static float3 dither(float3 rgb, float2 pixel) {
    float noise = fract(52.9829189 * fract(0.06711056 * pixel.x + 0.00583715 * pixel.y));
    return rgb + (noise - 0.5) * 0.95 / 255.0;
}

// Colors are multiplied and blended in gamma space: the only way text looks right.
fragment float4 egui_fragment(Fragment in [[stage_in]],
                              texture2d<float> image [[texture(0)]],
                              sampler image_sampler [[sampler(0)]]) {
    float4 color = in.color * image.sample(image_sampler, in.uv);
    return float4(dither(color.rgb, in.position.xy), color.a);
}
