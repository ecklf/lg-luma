#define PROBE_PERSPECTIVE
uniform vec3 u_perspective;
// Project every layer around the same card centre. Varying clip-space W
// keeps texture coordinates and vector artwork in the same plane.
vec4 projectCard(vec2 p) {
    float dw = (p.x - u_perspective.x) * u_perspective.z;
    vec2 q = p + u_perspective.xy * dw;
    float w = 1.0 + dw;
    return vec4(q.x / 960.0 - w, w - q.y / 540.0, 0.0, w);
}
