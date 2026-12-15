Texture2D<float4> original : register(t0);
Texture2D<float4> proxy : register(t1);
Texture2D<float4> enhanced : register(t2);
RWTexture2D<float4> target : register(u0);
SamplerState linearClamp : register(s0);

#define NR_ROOT "DescriptorTable(SRV(t0,numDescriptors=3),UAV(u0)),StaticSampler(s0,filter=FILTER_MIN_MAG_LINEAR_MIP_POINT,addressU=TEXTURE_ADDRESS_CLAMP,addressV=TEXTURE_ADDRESS_CLAMP,addressW=TEXTURE_ADDRESS_CLAMP)"

[RootSignature(NR_ROOT)]
[numthreads(8,8,1)]
void downsample(uint3 id : SV_DispatchThreadID) {
    uint w, h;
    target.GetDimensions(w, h);
    if (id.x >= w || id.y >= h) return;
    target[id.xy] = original.SampleLevel(linearClamp, (id.xy + 0.5) / float2(w, h), 0);
}

[RootSignature(NR_ROOT)]
[numthreads(8,8,1)]
void resolve(uint3 id : SV_DispatchThreadID) {
    uint w, h;
    target.GetDimensions(w, h);
    if (id.x >= w || id.y >= h) return;
    float2 uv = (id.xy + 0.5) / float2(w, h);
    float3 before = proxy.SampleLevel(linearClamp, uv, 0).rgb;
    float3 after = enhanced.SampleLevel(linearClamp, uv, 0).rgb;
    float4 p = original.Load(int3(id.xy, 0));
    // Use one display code value as the denominator floor near black.
    float3 ratio = after / max(before, 1.0 / 255.0);
    target[id.xy] = float4(p.rgb * clamp(ratio, 0.25, 4.0), p.a);
}
