// Smooth's lens. Coordinates are physical monitor pixels, including during a morph.
// The compositor clips ordinary lenses. A joining lens also draws outside its clip.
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
    float padding;
    float joinCount;
    float2 travel; // x on the display, signed strength (top or bottom)
    float4 joins[8];  // centre.xy, halfSize.xy / radius, contact.xy, blend radius
    float3 pressure; // physical click position and signed spring displacement
    float clearAmount;
    float smoothPreset;
    float blurAmount;
    float fringeAmount;
    float blurStep;
    float4 drawUV; // normalized origin and span of the updated surface rectangle
    float adaptiveMotion;
    float2 transportOrigin;
    float reserved;
};

Texture2D<float4> backdrop : register(t0);
Texture2D<float4> softBackdrop : register(t1);
Texture2D<float4> rayTransport : register(t2);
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

// The default is sigma 26 DIP, sampled on an 8 DIP grid. Run once per backdrop change,
// horizontally then vertically. The two passes share the lens constants.
float4 gaussian(float2 uv, float2 axis, float level) {
    float3 c = backdrop.SampleLevel(linearClamp, uv, level).rgb;
    float sum = 1;
    [unroll] for (int i = 1; i <= 9; ++i) {
        float w = exp(-0.5 * (i * i) / (3.25 * 3.25));
        float2 offset = axis * i;
        c += w * (backdrop.SampleLevel(linearClamp, uv + offset, level).rgb
                + backdrop.SampleLevel(linearClamp, uv - offset, level).rgb);
        sum += 2 * w;
    }
    return float4(c / sum, 1);
}

float4 horizontal(Vertex v) : SV_Target {
    return gaussian(v.uv, float2(blurStep * dpi * invSourceExtent.x, 0), max(0, log2(blurStep * dpi * texelsPerPixel)));
}

float4 vertical(Vertex v) : SV_Target {
    return gaussian(v.uv, float2(0, blurStep * dpi * invSourceExtent.y), 0);
}

// Four equally spaced points on a ring in monitor coordinates.
float3 ring(float2 uv, float2 radius, float level) {
    float2 a = radius * invSourceExtent;
    float2 b = float2(-radius.y, radius.x) * invSourceExtent;
    float3 sum = backdrop.SampleLevel(linearClamp, uv + a, level).rgb;
    sum += backdrop.SampleLevel(linearClamp, uv - a, level).rgb;
    sum += backdrop.SampleLevel(linearClamp, uv + b, level).rgb;
    sum += backdrop.SampleLevel(linearClamp, uv - b, level).rgb;
    return sum;
}

// Integrate a soft disc at a finer mip than its radius. Stagger the taps
// so that narrow parallel strokes don't reappear as bands under a label.
float3 frost(float2 uv, float footprint, float feather) {
    float level = max(0, log2(footprint * texelsPerPixel) - 1.5 + 1.4 * feather);
    float3 inner = ring(uv, footprint * float2(0.42, 0.14), level);
    float3 outer = ring(uv, footprint * float2(0.32, 0.86), level)
                 + ring(uv, footprint * float2(0.70, 0.62), level);
    return (inner + outer * 0.5) / 8;
}

static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);

// Keep the colour of the picture. The accent is only a trace in neutral glass.
// Compress the bright end for light labels and lift the shadows for dark labels.
// A soft knee keeps adjacent tones distinct as a window passes behind the glass.
float3 body(float3 image, float4 tint, float panel) {
    float y = dot(image, LUMA);
    float3 ink = lerp(dot(tint.rgb, LUMA).xxx, tint.rgb, 0.28);
    float contrast = lerp(1 - y, y, dark);
    float solid = smoothstep(0.72, 0.97, tint.a);
    float density = saturate(tint.a * (0.49 + 0.41 * contrast) + 0.10 * panel + 0.16 * solid - 0.065);
    // Let the last part of the tint control cover bright wallpaper as
    // well as saturated midtones while preserving the narrow clear bevel.
    density += (1 - density) * (0.58 * smoothstep(0.67, 0.97, tint.a));
    // At the clear endpoint preserve the hue and brightness of an already
    // legible background. Only the contrast shoulder remains on difficult walls.
    float3 c = lerp(saturate(y + (image - y) * 1.22), ink, density);
    c = lerp(c, image, clearAmount);
    if (dark > 0) {
        float shade = saturate(1 - 2 * y);
        c += 0.068 * shade * shade * (1 - clearAmount);
        // Use the RMS to account for saturated green as well as neutral white.
        float value = sqrt(dot(c * c, LUMA));
        // A panel also has to accommodate secondary text on raised controls.
        float knee = lerp(lerp(0.29, 0.237, panel), lerp(0.35, 0.28, panel), clearAmount);
        float shoulder = lerp(lerp(0.135, 0.115, panel), lerp(0.067, 0.058, panel), clearAmount);
        float excess = max(0, value - knee);
        c *= 1 - excess * excess / ((knee + excess) * (shoulder + excess));
    } else {
        float knee = lerp(lerp(0.70, 0.77, panel), lerp(0.62, 0.74, panel), clearAmount);
        float shoulder = lerp(0.18, lerp(0.10, 0.07, panel), clearAmount);
        float luma = dot(c, LUMA);
        float deficit = max(0, knee - luma);
        float lift = deficit * deficit / ((1 - knee + deficit) * (shoulder + deficit));
        // Lift dark colours in the light theme without covering them in
        // white. Limit the chroma recovery to the available channel range.
        float3 raised = lerp(c, 1, lift);
        float peak = max(c.r, max(c.g, c.b));
        float room = (1 - peak) * (1 - lift) / max(0.001, peak - luma);
        c = raised + (c - luma) * min(room, 0.50 * clearAmount * lift);
    }
    return c;
}

// A moving reflection is elongated along the tangent of the bevel. Shortening
// it across the normal keeps a narrow capsule's far lip out of the spotlight.
float glint(float2 screenPx, float2 n, float shortSide) {
    float2 d = (screenPx - pointerPx) / dpi;
    float2 q = float2(dot(d, float2(-n.y, n.x)) / 88, dot(d, n) / min(54, 0.82 * shortSide));
    float light = saturate(1 - dot(q, q));
    return hasPointer * light * light;
}

// A curved rim looks farther out at grazing incidence. Both soft samples fit
// inside the existing 32 DIP margin of the optional desktop texture.
float3 reflection(float2 screenPx, float2 n, float depth, float band) {
    float2 rim = (screenPx - sourceOrigin + n * depth) * invSourceExtent;
    float2 reach = n * (23 * dpi * band) * invSourceExtent;
    float lod = max(0, log2(3.5 * dpi * texelsPerPixel));
    return lerp(backdrop.SampleLevel(linearClamp, rim + 0.48 * reach, lod).rgb,
                backdrop.SampleLevel(linearClamp, rim + reach, lod).rgb, 0.6);
}

#include "liquid/profile.hlsl"

// Smooth (basarersek/smooth 0.8.1, lens.rs) scales nested rounded clips.
// Evaluate the same quadratic bend continuously instead of rounding to a ring.
float2 smoothUV(float2 px, float2 p, float2 halfSize, float depth, float bend) {
    float2 inner = max(halfSize - depth, 1);
    float2 scaled = p * inner / (inner + bend);
    return (px - sourceOrigin + scaled - p) * invSourceExtent;
}

// A display pixel on the curved lip may span several backdrop texels.
// Limit the transmitted spectrum to that bandwidth before applying tint.
float rayFootprint(float2 uv) {
    float2 texels = uv * (texelsPerPixel / invSourceExtent);
    float2 dx = ddx(texels);
    float2 dy = ddy(texels);
    return min(8 * dpi * texelsPerPixel, sqrt(max(dot(dx, dx), dot(dy, dy))));
}

float3 smoothGlass(float2 px, float2 p, float2 size, float depth, float saddle, float touch, float4 tint, bool ultra) {
    float shortSide = min(size.x, size.y) / dpi;
    float band = max(1, min(44, shortSide * 0.38) * dpi);
    float ringDepth = 44 * saturate(depth / band);
    float u = 1 - ringDepth / 44;
    float bend = 52 * dpi * strength * u * u * (1 - saddle) * (1 + 0.22 * touch);
    float2 halfSize = size * 0.5;
    float2 uv = smoothUV(px, p, halfSize, depth, bend);
    float sharpness = max(0, log2(0.75 * dpi * texelsPerPixel));
    if (ultra) sharpness = max(sharpness, log2(max(1, rayFootprint(uv))));
    float3 image = backdrop.SampleLevel(linearClamp, uv, sharpness).rgb;
    float softness = 0;
    if (blurAmount > 0) {
        float distance = (ringDepth - 12 / min(1, max(blurAmount, 0.25))) / (4.5 * max(0.25, blurAmount));
        softness = saturate((1 / (1 + exp(-1.7 * distance)) - 0.05) / 0.90);
        softness *= smoothstep(0, 0.5, blurAmount);
        softness = lerp(softness, 1, saddle * min(1, blurAmount));
    }
    if (fringeAmount > 0 && bend > 0 && softness < 1) {
        float spread = 0.13 * fringeAmount;
        float3 warm = backdrop.SampleLevel(linearClamp, smoothUV(px, p, halfSize, depth, bend * (1 - spread)), sharpness).rgb;
        float3 cold = backdrop.SampleLevel(linearClamp, smoothUV(px, p, halfSize, depth, bend * (1 + spread)), sharpness).rgb;
        image = warm * float3(0.8, 0.2, 0) + image * float3(0.2, 0.6, 0.2) + cold * float3(0, 0.2, 0.8);
    }
    image = lerp(image, softBackdrop.SampleLevel(linearClamp, uv, 0).rgb, softness);
    // Keep the text contrast of the current theme, including on a moving desktop.
    float3 c = body(image, tint, smoothstep(56, 180, shortSide));
    // The thin outer edge is more transmissive than the frosted face.
    float rimClear = (1 - smoothstep(0, 0.78, ringDepth / 44)) * (1 - saddle);
    c = lerp(c, image, rimClear * 0.58);
    float rim = 1 - smoothstep(0.25, 1.3, depth / dpi);
    float light = rim * (0.32 + 0.36 * saturate(0.5 - p.y / size.y) + 0.18 * touch);
    return lerp(c, float3(0.98, 0.995, 1), saturate(light) * (1 - saddle));
}

// Average a narrow arc of incident light. The footprint widens at a
// curved grazing angle. A neutral source produces no colour shift.
float3 ultraRim(float3 c, float2 px, float2 n, float depth, float r, float saddle, float spot) {
    float curvature = saturate(16 * dpi / max(dpi,r));
    float width = (3.4 + 1.8 * curvature + 1.5 * spot) * dpi;
    float band = 1 - smoothstep(0, width, depth);
    [branch] if (band > 0 && saddle < 1) {
        float2 tangent = float2(-n.y,n.x);
        float2 centre = (px - sourceOrigin + n * (depth + (14 + 8 * band) * dpi)) * invSourceExtent;
        float2 arc = tangent * (3 + 4 * curvature) * dpi * invSourceExtent;
        float lod = max(0,log2(2.5 * dpi * texelsPerPixel));
        float3 incident = (backdrop.SampleLevel(linearClamp,centre-arc,lod).rgb +
                           2 * backdrop.SampleLevel(linearClamp,centre,lod).rgb +
                           backdrop.SampleLevel(linearClamp,centre+arc,lod).rgb) * 0.25;
        float luminance = dot(incident,LUMA);
        float3 reflected = saturate(incident + 0.18 * (incident - luminance));
        float weight = (0.32 + 0.23 * spot) * band * band * (1-saddle);
        c = lerp(c,reflected,weight * (1 - 0.74 * smoothstep(0.65,1,luminance)));
    }
    return c;
}

// Only the opt-in variants contain a t2 load. The map has the exact viewport
// of this draw, including partial glint updates in a shared compositor atlas.
float3 rayGlass(float3 base, Vertex v, float2 screenPx, float2 n, float depth, float r, float saddle) {
    float width = max(1,min(15*dpi,0.80*r));
    if (depth >= width || strength <= 0) return base;
    float4 path = rayTransport.Load(int3(int2(v.position.xy - transportOrigin),0));
    if (path.w == 0) return base;
    float2 uv = (screenPx - sourceOrigin) * invSourceExtent;
    float2 scale = n * min(16*dpi,width) * invSourceExtent * strength;
    // Filter the grazing rays on moving silhouettes. Preserve the thin
    // highlight from the colour pass along the outer antialiased edge.
    float grazing = 1 - smoothstep(0, 0.28, depth / width);
    float level = max(0,log2(dpi*texelsPerPixel)) + 0.65 * grazing;
    float3 direct = backdrop.SampleLevel(linearClamp,uv - scale*path.x,level).rgb;
    float3 bounce = backdrop.SampleLevel(linearClamp,uv - scale*path.y,level+0.65).rgb;
    float3 through = lerp(direct,bounce,saturate(path.z));
    float edge = smoothstep(0, min(1.6*dpi, 0.32*width), depth);
    float weight = 0.74*edge*saturate(strength*1.6)*(1-saddle)*(1-smoothstep(0.52,1,depth/width));
    return lerp(base,through,weight);
}

float4 lens(Vertex v, bool ultra, bool rtx) {
    v.uv = drawUV.xy + v.uv * drawUV.zw;
    float2 localPx = v.uv * (extent + 2 * padding) - padding;
    float2 screenPx = origin + localPx;
    float2 p = localPx - extent * 0.5;
    float2 size = extent;
    float r = clamp(radius, 0, min(extent.x, extent.y) * 0.5);
    float3 field = rounded(p, extent * 0.5, r);
    float alpha = 1;
    float saddle = 0;
    [branch] if (joinCount > 0) {
        alpha = neck(screenPx, field, p, size, r, saddle);
        if (alpha <= 0) return 0;
    }
    float touch = 0;
    [branch] if (pressure.z != 0) {
        // A local indentation of both lips leaves the midline fixed. Protect
        // the shared contour so the other half of a join sees the same field.
        float2 delta = (screenPx - pressure.xy) / dpi;
        float dent = indent(screenPx, pressure.x, pressure.z, field, touch);
        alpha *= lerp(1, saturate(0.5 - field.x), saturate(2 * dent * dpi));
        if (alpha <= 0) return 0;
        touch *= (1 - 0.65 * smoothstep(0, 40, abs(delta.y)));
    }
    float2 faceUV = p / size + 0.5;
    float shortSide = min(size.x, size.y) / dpi;
    float panel = smoothstep(56, 180, shortSide);
    float depth = max(0, -field.x);
    float2 n = field.yz;
    float4 tint = lerp(tintTop, tintBottom, saturate(faceUV.y));
    [branch] if (smoothPreset > 0) {
        float3 glass = smoothGlass(screenPx, p, size, depth, saddle, touch, tint, ultra);
        if (ultra) glass = ultraRim(glass, screenPx, n, depth, r, saddle, glint(screenPx,n,shortSide));
        if (rtx) glass = rayGlass(glass,v,screenPx,n,depth,r,saddle);
        return float4(saturate(glass) * alpha, alpha);
    }

    // Keep a little optical power across the face of a capsule. Limit the
    // pull on long taskbars and ease it out as a capsule unfolds into a page.
    float bevel = max(1, min(15 * dpi, 0.80 * r));
    // Past the bevel on a full panel, refraction and rim lighting have
    // zero weight. Use the already cached full-quality blur directly.
    [branch] if (panel == 1 && depth >= bevel && blurAmount >= 0.5 && touch == 0) {
        float3 interior = softBackdrop.SampleLevel(linearClamp,(screenPx-sourceOrigin)*invSourceExtent,0).rgb;
        return float4(saturate(body(interior,tint,1))*alpha,alpha);
    }
    float t = saturate(depth / bevel);
    t = lerp(t, 1, saddle * smoothstep(0, 0.29, t));
    float slope = 1 - t;
    float z = sqrt(max(0, 1 - slope * slope));
    float spot = glint(screenPx, n, shortSide);
    float2 zoom = -p * min(1, 260 * dpi / size) * (0.07 * (1 - panel) * smoothstep(0, 0.84, t));

    // Snell refraction through the rounded lip. The optical path tapers
    // towards the face, so a line turns back sharply and then straightens.
    float3 ray = refract(float3(0, 0, -1), float3(n * slope, z), 1.0 / 1.49);
    float pull = bevel * (2.38 + 0.28 * z) * slope * (1 + 0.14 * spot) / max(0.1, -ray.z);
    float2 offset = (zoom + ray.xy * pull) * strength * (1 - saddle);
    offset += (screenPx - pressure.xy) * (0.055 * touch * strength);
    float2 uv = (screenPx - sourceOrigin + offset) * invSourceExtent;
    // Soften the transition on the inside only. Use a broader mip under
    // the tint, leaving the outer reflection and the central face intact.
    float edge = 1 - smoothstep(0.02, 0.79, t);
    float feather = smoothstep(0.085, 0.51, t) * (1 - smoothstep(0.68, 0.98, t));
    float blur = smoothstep(lerp(0.175, 0.15, panel), lerp(0.51, 0.72, panel), t);
    float footprint = lerp(0.65, lerp(12.0, 20.0, panel), blur) * dpi * max(0.02, blurAmount);
    // Keep detail in the curved edge. The broad interior of a fully open
    // window needs just one sample, even when the pointer is moving.
    float softness = panel * smoothstep(0.14, 0.84, t) * smoothstep(0, 0.5, blurAmount);
    if (ultra) footprint = max(footprint, rayFootprint(uv) / texelsPerPixel * edge);
    float3 image = softBackdrop.SampleLevel(linearClamp, uv, 0).rgb;
    [branch] if (softness < 1) {
        float3 frosted;
        [branch] if (adaptiveMotion > 0 && t > 0.8) {
            float lod = max(0,log2(footprint * texelsPerPixel) - 0.55);
            frosted = 0.25 * ring(uv,footprint * float2(0.55,0.28),lod);
        } else {
            frosted = frost(uv,footprint,feather*panel);
        }
        image = lerp(frosted, image, softness);
    }
    float3 c = body(image, tint, panel);

    [branch] if (edge > 0) {
        // Disperse only the steep part of the bend. The centre, text and
        // foreground icons never acquire coloured outlines.
        float dispersion = min(0.72, 0.047 * strength * pull * length(ray.xy) / dpi) * fringeAmount;
        float2 spread = -n * dispersion * dpi * invSourceExtent;
        float lod = max(0, log2(footprint * texelsPerPixel));
        // All three channels need the same filter. Mixing sharp red/blue
        // with frosted green would colour even a completely flat lens.
        float3 spectrum;
        spectrum.r = backdrop.SampleLevel(linearClamp, uv + spread, lod).r;
        spectrum.g = backdrop.SampleLevel(linearClamp, uv, lod).g;
        spectrum.b = backdrop.SampleLevel(linearClamp, uv - spread, lod).b;
        float3 transmitted = lerp(image, spectrum, 0.75 * smoothstep(0.03, 0.4, dispersion) * (1 - feather));
        // On a bright document a wide transparent band reads as a white
        // halo. Keep the thin reflection but tint its shoulder earlier.
        float luminance = dot(image, LUMA);
        float glare = smoothstep(0.54, 0.96, lerp(1 - luminance, luminance, dark));
        float clarity = 0.85 - 0.55 * glare * smoothstep(0.06, 0.30, t);
        c = lerp(c, transmitted, edge * clarity * (1 - saddle) * (1 - 0.53 * feather));

        // A ribbon of reflected colour on the facing edge, independent of
        // the light passing through it. A flat background gives zero delta.
        float band = saturate(1 - depth / (0.53 * bevel));
        float3 outside = reflection(screenPx, n, depth, band);
        c += (outside - image) * (0.30 * band * band * (1 - saddle));

        // Curve the lighting normal slightly along long, straight sides.
        // An upper-left strip light and its lower-right return break up the
        // outline instead of painting a continuous white stroke.
        float2 tangent = float2(-n.y, n.x);
        float tilt = dot(faceUV * 2 - 1, tangent) * 0.80;
        float2 face = (n + tilt * tangent) * rsqrt(1 + tilt * tilt);
        float facing = dot(face, float2(-0.61, -0.7924));
        float key = pow(saturate(facing), 5);
        float bounce = pow(saturate(-facing), 5);
        float shine = key + 0.86 * bounce;
        float aa = ultra ? clamp((abs(n.x) + abs(n.y)) / dpi, 0.45, 1.5) : 0;
        float rim = 1 - smoothstep(0.34-0.42*aa, 1.28+0.58*aa, depth / dpi);
        float fresnel = pow(1 - z, 4);
        float shoulder = 1 - smoothstep(0, 0.28, abs(t - 0.28));
        float focus = 1 - smoothstep(0, 0.20, abs(t - 0.42));
        c *= 1 - shoulder * edge * (0.13 - 0.07 * shine);
        c += float3(1, 0.92, 0.82) * (focus * (0.025 + 0.08 * bounce) * saturate(n.y));
        float light = rim * (0.095 + 0.72 * shine) + edge * (0.02 + 0.13 * shine + 0.31 * fresnel);
        light += spot * (0.34 * rim + 0.27 * edge);
        light += touch * (0.22 * rim + 0.16 * edge);
        // The highlight moves inside the selected lip. It never distorts
        // the silhouette or samples pixels from a third pane.
        if (travel.y != 0) {
            float2 at = float2(travel.x, origin.y + (travel.y > 0 ? extent.y : 0));
            float2 q = (screenPx - at) / (float2(58, 9) * dpi);
            float glow = saturate(1 - dot(q, q));
            light += abs(travel.y) * glow * glow * (0.14 * rim + 0.095 * edge);
        }
        c = lerp(c, float3(0.98, 0.995, 1), saturate(light) * (1 - 0.84 * saddle));
    }
    if (ultra) c = ultraRim(c,screenPx,n,depth,r,saddle,spot);
    if (rtx) c = rayGlass(c,v,screenPx,n,depth,r,saddle);
    return float4(saturate(c) * alpha, alpha);
}

float4 ps(Vertex v) : SV_Target { return lens(v,false,false); }
float4 psUltra(Vertex v) : SV_Target { return lens(v,true,false); }

float4 psRtx(Vertex v) : SV_Target { return lens(v,false,true); }
float4 psRtxUltra(Vertex v) : SV_Target { return lens(v,true,true); }
