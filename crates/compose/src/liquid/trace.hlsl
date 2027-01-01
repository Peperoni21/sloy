// Coordinates in the DXR mesh are measured in bevel widths. The mesh contains
// both faces and the curved lip. Rotate this normal section into each pixel's
// outward direction, so a change of radius or DPI never requires a BLAS rebuild.
RaytracingAccelerationStructure glass : register(t0);
RWTexture2D<float4> transport : register(u0);
cbuffer Pane : register(b0) {
    float2 extent;
    float radius;
    float dpi;
    float2 localOrigin;
    float2 pixelStep;
    uint2 outputSize;
    float2 pointer;
    float lightWeight;
    float joinCount;
    float contactX;
    float pressure;
    float4 joins[8];  // centre (relative to pane origin), half size / radius, contact, blend
};

static const float2 origin = 0;
#include "profile.hlsl"

float hit(float3 p, float3 direction) {
    RayDesc ray;
    ray.Origin = p;
    ray.Direction = direction;
    ray.TMin = 0.00015;
    ray.TMax = 18.0;
    RayQuery<RAY_FLAG_FORCE_OPAQUE> q;
    q.TraceRayInline(glass, RAY_FLAG_NONE, 255, ray);
    while (q.Proceed()) {}
    return q.CommittedStatus() == COMMITTED_TRIANGLE_HIT ? q.CommittedRayT() : -1;
}

float3 normalAt(float3 p) {
    return normalize(float3(min(0, p.x - 1), 0, p.z / (0.62 * 0.62)));
}

float projection(float3 p, float3 d, float x) {
    float plane = d.z < 0 ? -1.32 : 1.65;
    return clamp(p.x - x + d.x * abs(plane - p.z) / max(0.20, abs(d.z)), -2.0, 2.0);
}

float fresnel(float cosine) {
    return 0.039 + 0.961 * pow(1 - saturate(cosine), 5);
}

[RootSignature("RootConstants(num32BitConstants=48,b0), SRV(t0), DescriptorTable(UAV(u0))")]
[numthreads(8,8,1)]
void trace(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= outputSize)) return;
    float2 local = localOrigin + (float2(id.xy) + 0.5) * pixelStep;
    float2 p = local - extent * 0.5;
    float3 field = rounded(p, extent * 0.5, radius);
    float r = radius;
    if (joinCount > 0) {
        float2 size = extent;
        float saddle;
        neck(local, field, p, size, r, saddle);
    }
    float width = max(1, min(15 * dpi, r * 0.80));
    // The D3D11 lens only reads the bevel. Leave the untouched interior
    // alone; allow for the pressure displacement and the separate join field.
    if (joinCount == 0 && field.x < -width - 4*dpi) return;
    if (pressure > 0) {
        float touch;
        indent(local, contactX, pressure, field, touch);
    }
    float x = -field.x / width;
    float4 result = 0;
    if (x > 0.001 && x < 0.999) {
        float2 n = field.yz;
        float z = 0.62 * sqrt(saturate(1 - (x-1)*(x-1)));
        float2 pointerDelta = (local - pointer)/(84*dpi);
        float tilt = saturate(1-dot(pointerDelta,pointerDelta))*lightWeight * clamp(dot(local - pointer, n) / (90 * dpi), -1, 1) * 0.09;
        float3 incident = normalize(float3(tilt,0,-1));
        float3 start = float3(x,0,z) - incident * 1.5;
        float entryT = hit(start, incident);
        if (entryT > 0) {
            float3 entry = start + incident * entryT;
            float3 front = normalAt(entry);
            float3 inside = refract(incident, front, 1.0 / 1.49);
            float backT = hit(entry, inside);
            if (backT > 0) {
                float3 back = entry + backT * inside;
                float3 rear = normalAt(back);
                float3 transmit = refract(inside, -rear, 1.49);
                bool trapped = dot(transmit,transmit) < 0.5;
                float primary = trapped ? 0 : projection(back, transmit, x);
                float secondary = projection(entry, reflect(incident,front), x);
                float reflected = fresnel(-dot(incident,front));
                float3 bounce = reflect(inside,rear);
                float bounceT = hit(back,bounce);
                if (bounceT > 0) {
                    float3 next = back + bounceT * bounce;
                    float3 exitRay = refract(bounce,-normalAt(next),1.49);
                    if (dot(exitRay,exitRay) > 0.5) {
                        secondary = projection(next,exitRay,x);
                        reflected = trapped ? 0.8 : saturate(reflected + fresnel(dot(inside,rear)));
                        if (trapped) primary = secondary;
                    }
                }
                // Outside the first lip a reflected ray may meet a neighbouring
                // curved surface during a join. Refract at its measured profile.
                float2 reflectedAt = local - n * secondary * width;
                for (uint j=0; j<(uint)joinCount; ++j) {
                    float4 neighbour = joins[2*j];
                    float4 bond = joins[2*j+1];
                    float2 delta = (local - bond.yz) / (56 * dpi);
                    float taper = saturate(1 - dot(delta, delta));
                    float blend = smoothstep(0, 12 * dpi, bond.w * taper * taper);
                    if (blend <= 0) continue;
                    float nr = min(bond.x,min(neighbour.z,neighbour.w));
                    float3 nf = rounded(reflectedAt-neighbour.xy,neighbour.zw,nr);
                    float nw = max(1,min(15*dpi,0.8*nr));
                    float nx = -nf.x/nw;
                    if (nx > 0.001 && nx < 0.999) {
                        float3 o = float3(nx,0,2);
                        float nh = hit(o,float3(0,0,-1));
                        if (nh > 0) {
                            float3 ne = o + float3(0,0,-nh);
                            float3 nd = refract(float3(0,0,-1),normalAt(ne),1/1.49);
                            float nt = hit(ne,nd);
                            if (nt > 0) secondary += blend * dot(n,nf.yz) * nd.x * nt * nw / width;
                        }
                        break;
                    }
                }
                result = float4(primary, clamp(secondary,-2,2), reflected, 1);
            }
        }
    }
    transport[id.xy] = result;
}
