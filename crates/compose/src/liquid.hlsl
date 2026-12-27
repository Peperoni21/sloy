// Smooth's lens. Coordinates are physical monitor pixels, including during a morph.
// The vertex shader needs no vertex buffer. The compositor clips the rounded outline.
cbuffer Lens : register(b0) {
    float2 origin;
    float2 extent;
    float2 sourceOrigin;
    float2 invSourceExtent;
    float radius;
    float dpi;
    float texelsPerPixel;
    float dark;
    float4 tintTop;
    float4 tintBottom;
    float2 pointerPx;
    float hasPointer;
    float strength;
};

Texture2D<float4> backdrop : register(t0);
SamplerState linearClamp : register(s0);

struct Vertex {
    float4 position : SV_Position;
    float2 uv : TEXCOORD;
};

Vertex vs(uint id : SV_VertexID) {
    Vertex v;
    v.uv = float2((id << 1) & 2, id & 2);
    v.position = float4(v.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return v;
}

// Five bilinear samples of a mip replace a large full-resolution blur kernel.
// The footprint gets smaller on the bevel so fine detail survives in the rim.
float3 frost(float2 uv, float footprint) {
    float level = max(0, log2(footprint * texelsPerPixel));
    float2 stepUV = footprint * invSourceExtent * 0.72;
    float2 a = float2(stepUV.x, stepUV.y * 0.42);
    float2 b = float2(-stepUV.x * 0.42, stepUV.y);
    float3 sum = backdrop.SampleLevel(linearClamp, uv, level).rgb * 2;
    sum += backdrop.SampleLevel(linearClamp, uv + a, level).rgb;
    sum += backdrop.SampleLevel(linearClamp, uv - a, level).rgb;
    sum += backdrop.SampleLevel(linearClamp, uv + b, level).rgb;
    sum += backdrop.SampleLevel(linearClamp, uv - b, level).rgb;
    return sum / 6;
}

float4 ps(Vertex v) : SV_Target {
    float2 localPx = v.uv * extent;
    float2 p = localPx - extent * 0.5;
    float r = min(radius, min(extent.x, extent.y) * 0.5);
    float2 q = abs(p) - extent * 0.5 + r;
    float2 corner = max(q, 0);
    float len = length(corner);
    float depth = max(0, r - len - min(max(q.x, q.y), 0));
    float2 n = len > 0.001 ? sign(p) * corner / len : float2(0, 0);

    // Normal of a quarter-circle fillet. Trace a perpendicular viewing ray from
    // air into glass, then intersect the refracted ray with the backdrop plane.
    float bevel = max(1, min(15 * dpi, 0.80 * r));
    float slope = saturate(1 - depth / bevel);
    float z = sqrt(max(0, 1 - slope * slope));
    float3 ray = refract(float3(0, 0, -1), float3(n * slope, z), 1.0 / 1.49);
    float2 offset = ray.xy * (strength * bevel * (1.55 + 1.22 * z) / max(0.1, -ray.z));
    float2 uv = (origin - sourceOrigin + localPx + offset) * invSourceExtent;
    float edge = smoothstep(0, 0.92, slope);
    float pane = smoothstep(60, 200, extent.y / dpi);
    float footprint = lerp(lerp(7.5, 23.0, pane), 1.25, edge) * dpi;
    float3 c = frost(uv, footprint);
    if (slope > 0) {
        float2 spread = offset * invSourceExtent * 0.048;
        float lod = max(0, log2(footprint * texelsPerPixel));
        float red = backdrop.SampleLevel(linearClamp, uv + spread, lod).r;
        float blue = backdrop.SampleLevel(linearClamp, uv - spread, lod).b;
        c.rb = lerp(c.rb, float2(red, blue), edge * 0.85);
    }

    float y = dot(c, float3(0.2126, 0.7152, 0.0722));
    c = saturate(lerp(y.xxx, c, 1.12));
    float4 tint = lerp(tintTop, tintBottom, v.uv.y);
    // Keep detail behind labels quiet even on bright documents in dark mode.
    float contrast = lerp(1 - y, y, dark);
    float density = saturate(tint.a * (0.68 + 0.43 * contrast));
    c = lerp(c, tint.rgb, density * (1 - 0.61 * edge));
    // A broad, soft reflection keeps the centre quiet. Concentrate the
    // brighter highlights in the bevel, out of the way of labels and icons.
    float sky = (1 - v.uv.y) * (1 - v.uv.y) * (0.35 + 0.65 * v.uv.x);
    c += float3(0.045, 0.053, 0.075) * sky * dark;

    // Opposed softboxes, a narrow line of reflected light, and the darker
    // shoulder inside the lens. The response follows the curved normal.
    float key = dot(n, float2(-0.56, -0.828493));
    float shine = pow(saturate(key), 5) + 0.82 * pow(saturate(-key), 7);
    // The local reflection tracks input events. It falls to zero before
    // the pointer leaves the region that can invalidate this pane.
    float2 toPointer = (origin + localPx - pointerPx) / (94 * dpi);
    float spot = hasPointer * saturate(1 - dot(toPointer, toPointer));
    shine += 0.68 * spot * spot;
    float fresnel = 0.04 + 0.96 * pow(1 - z, 5);
    float rim = 1 - smoothstep(0.40, 1.38, depth / dpi);
    float caustic = saturate(1 - abs(slope - 0.55) * 3.0);
    c *= 1 - 0.07 * caustic * (1 - 0.65 * shine);
    c += caustic * caustic * shine * 0.064;
    c = lerp(c, float3(0.98, 0.99, 1.0),
             saturate((0.047 + shine * 0.18) * edge + rim * (0.30 + 0.64 * shine) + 0.19 * fresnel * edge));
    return float4(saturate(c), 1);
}
