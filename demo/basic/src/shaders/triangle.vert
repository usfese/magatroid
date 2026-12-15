#version 450

const vec2 positions[3] = vec2[](
    vec2(0.0, -0.6),
    vec2(0.6, 0.6),
    vec2(-0.6, 0.6)
);
const vec3 colors[3] = vec3[](
    vec3(1.0, 0.1, 0.1),
    vec3(0.1, 1.0, 0.1),
    vec3(0.1, 0.1, 1.0)
);

layout(location = 0) out vec3 color;

layout(push_constant) uniform Position {
    vec2 offset;
} position;

void main() {
    gl_Position = vec4(positions[gl_VertexIndex] + position.offset, 0.0, 1.0);
    color = colors[gl_VertexIndex];
}
