// Rounded rectangle SDF and its outward normal in monitor coordinates.
float3 rounded(float2 p, float2 halfSize, float r) {
    r = min(r, min(halfSize.x, halfSize.y));
    float2 q = abs(p) - halfSize + r;
    float2 corner = max(q, 0);
    float len = length(corner);
    return float3(len + min(max(q.x, q.y), 0) - r,
                  sign(p) * corner / max(len, 0.001));
}

// Each pane owns its half of the neck. Overlap the two halves by a few
// pixels for antialiasing, without painting over the other pane's content.
float neck(float2 px, inout float3 field, inout float2 p, inout float2 size, inout float r, out float saddle) {
    float3 own = field;
    saddle = 0;
    float alpha = saturate(0.5 - own.x);
    [loop] for (int i = 0; i < (int)joinCount; ++i) {
        float4 other = joins[2 * i];
        float4 bond = joins[2 * i + 1];
        float2 delta = px - bond.yz;
        float invR2 = 1 / (56 * 56 * dpi * dpi);
        float weight = saturate(1 - dot(delta, delta) * invR2);
        float k = bond.w * weight * weight;
        if (k < 0.001) continue;
        float3 b = rounded(px - other.xy, other.zw, bond.x);
        float h = saturate(0.5 + 0.5 * (own.x - b.x) / k);
        float d = lerp(own.x, b.x, h) - k * h * (1 - h);
        float side = saturate(3 + (b.x - own.x) / dpi);
        alpha = max(alpha, saturate(0.5 - d) * side);
        if (d < field.x) {
            // Differentiate the taper as well as the smooth minimum. This
            // carries the highlight around the waist instead of across it.
            float2 gradK = -4 * bond.w * weight * invR2 * delta;
            float2 grad = lerp(own.yz, b.yz, h) - h * (1 - h) * gradK;
            // Opposing normals cancel as two lips meet. Normalizing the
            // residual as a full-strength bevel gives a pair of white spikes
            // and flips the sampled wallpaper through the centre of the join.
            float norm2 = dot(grad, grad);
            saddle = 1 - smoothstep(0.06, 0.62, norm2);
            field = float3(d, grad * rsqrt(max(norm2, 0.36)));
            // Both halves need the same optical centre and thickness too.
            // Otherwise a capsule's zoom meets a panel's flatter face in a line.
            p = px - lerp(origin + extent * 0.5, other.xy, h);
            size = lerp(extent, 2 * other.zw, h);
            r = lerp(radius, bond.x, h);
        }
    }
    return alpha;
}

// Both stages need the same rounded, joined, pressed surface. px and all
// contact points are in the same frame (screen for D3D11, pane for DXR).
float indent(float2 px, float contactX, float amount, inout float3 field, out float touch) {
    float reach = clamp(0.58 * extent.x / dpi, 44, 84);
    float u = (px.x - contactX) / reach;
    float curve = saturate(1 - u * u);
    float weight = amount;
    [loop] for (int j = 0; j < (int)joinCount; ++j) {
        weight *= smoothstep(32, 54, length(px - joins[2 * j + 1].yz) / dpi);
    }
    float dent = 1.65 * max(0, weight) * curve * curve;
    field.x += dent * dpi;
    field.y -= 6.6 * max(0, weight) * curve * u / reach;
    field.yz *= rsqrt(max(dot(field.yz, field.yz), 1.0));
    touch = weight * curve * curve;
    return dent;
}
