#version 450

layout(location = 0) out vec2 uv;

// 六个顶点组成矩形，图像左上角对应 UV 原点。
const vec2 positions[6] = vec2[](
    vec2(-1, -1), vec2(1, -1), vec2(1, 1),
    vec2(-1, -1), vec2(1, 1), vec2(-1, 1)
);

void main() {
    vec2 position = positions[gl_VertexIndex];
    gl_Position = vec4(position, 0, 1);
    uv = (position + 1.0) * 0.5;
}
