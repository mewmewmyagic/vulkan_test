struct UniformBuffer {
    float4x4 model;
    float4x4 view;
    float4x4 proj;
};
ConstantBuffer<UniformBuffer> ubo;

struct VSInput {
    float2 in_position;
    float3 in_color;      // no longer used, can stay for now
}


struct VSOutput {
    float4 sv_position : SV_Position;
    float2 uv;
};

[shader("vertex")]
VSOutput vertMain(VSInput input) {
    VSOutput output;
    float4 model = mul(ubo.model, float4(input.in_position, 0.0, 1.0));
    output.sv_position = mul(ubo.proj, mul(ubo.view, model));
    output.uv = float2(model.x + 0.5, model.y + 0.5);   // -0.5..0.5  ->  0..1
    return output;
}

[shader("fragment")]
float4 fragMain(VSOutput inVert) : SV_Target
{
    float3 topLeft     = float3(1.0, 1.0, 0.0);   // yellow
    float3 topRight    = float3(0.0, 1.0, 1.0);   // cyan
    float3 bottomLeft  = float3(1.0, 0.0, 0.0);   // red
    float3 bottomRight = float3(0.0, 0.0, 1.0);   // blue

    float3 top    = lerp(topLeft,    topRight,    inVert.uv.x);
    float3 bottom = lerp(bottomLeft, bottomRight, inVert.uv.x);
    float3 color  = lerp(top, bottom, inVert.uv.y);

    return float4(color, 1.0);
}