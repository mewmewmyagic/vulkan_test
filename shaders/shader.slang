struct UniformBuffer {
    float4x4 model;
    float4x4 view;
    float4x4 proj;
};
ConstantBuffer<UniformBuffer> ubo;

struct VSInput {
    float3 in_position;
    float3 in_color;      // no longer used, can stay for now
}


struct VSOutput {
    float4 sv_position : SV_Position;
    float3 color;
};

[shader("vertex")]
VSOutput vertMain(VSInput input) {
    VSOutput output;

    float4 model = mul(ubo.model, float4(input.in_position, 1.0));
    output.sv_position = mul(ubo.proj, mul(ubo.view, model));

    output.color = float3(0.5 + input.in_position.x, 0.5 + input.in_position.y, 0.5 + input.in_position.z);  // -0.5..0.5  ->  0..1

    return output;
}
    
[shader("fragment")]
float4 fragMain(VSOutput inVert) : SV_Target
{
    return float4(inVert.color, 1.0);
}