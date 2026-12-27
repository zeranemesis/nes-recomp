// The filters on the graphics card: filter.hlsl, in the language of OpenGL. PASS is the one to make.
// known: size and target; middle, curved, grid; force, turn, turns, light.
uniform sampler2D picture0;
uniform sampler2D picture1; // what the first pass made
uniform vec4 known[3];
out vec4 made_;
vec2 size = known[0].xy, target = known[0].zw, middle = known[1].xy;

vec3 at(vec2 p) { return texelFetch(picture0, ivec2(clamp(p, vec2(0), size - 1.0)), 0).rgb; }
vec3 made(vec2 p) { return texelFetch(picture1, ivec2(clamp(p, vec2(0), middle - 1.0)), 0).rgb; }
float sat(float v) { return clamp(v, 0.0, 1.0); }

// ---- Sharp dots, only their edges mixed ----
vec4 place(vec2 p, vec2 from) {
    vec2 q = p / target * from - 0.5;
    return vec4(floor(q), clamp((fract(q) - 0.5) * max(target / from, 1.0) + 0.5, 0.0, 1.0));
}
vec3 sharp(vec2 p) {
    vec4 q = place(p, size);
    vec3 c = mix(mix(at(q.xy), at(q.xy + vec2(1, 0)), q.z), mix(at(q.xy + vec2(0, 1)), at(q.xy + 1.0), q.z), q.w);
    // Liquid crystals: a thin dark line after each dot.
    vec2 t = floor(p);
    if (known[1].w > 0.0 && any(notEqual(floor((t + 1.0) * size / target), floor(t * size / target)))) c *= 0.6875;
    return c;
}
/// From the picture that `xbr` made.
vec3 last(vec2 p) {
    vec4 q = place(p, middle);
    return mix(mix(made(q.xy), made(q.xy + vec2(1, 0)), q.z), mix(made(q.xy + vec2(0, 1)), made(q.xy + 1.0), q.z), q.w);
}

// ---- Hyllian's xBR, four dots for one ----
float apart(vec3 a, vec3 b) {
    vec3 d = round((a - b) * 255.0);
    return floor(dot(abs(vec3(dot(d, vec3(299, 587, 114)), dot(d, vec3(-169, -331, 500)), dot(d, vec3(500, -419, -81)))), vec3(48, 7, 6)) / 1000.0);
}
bool like(vec3 a, vec3 b) { return apart(a, b) < 155.0; }
vec3 xbr(vec2 p) {
    vec2 t = floor(p), o = floor(t / 4.0), cell = (t - o * 4.0) * 2.0 - 3.0;
    vec3 e = at(o), c = e;
    // The corner studied is the bottom right one; the others come from quarter turns of the axes.
    vec2 u = vec2(1, 0), v = vec2(0, 1);
    for (int turn = 0; turn < 4; turn++) {
        vec3 f = at(o + u), h = at(o + v);
        // Where the dot made here falls, seen from that corner: 0 to 3 both ways.
        int k = int(round((dot(cell, v) + 3.0) / 2.0 * 4.0 + (dot(cell, u) + 3.0) / 2.0));
        vec3 b = at(o - v), cc = at(o + u - v), d = at(o - u), g = at(o - u + v), i = at(o + u + v);
        vec3 f4 = at(o + 2.0 * u), i4 = at(o + 2.0 * u + v), h5 = at(o + 2.0 * v), i5 = at(o + u + 2.0 * v);
        float along = apart(e, cc) + apart(e, g) + apart(i, h5) + apart(i, f4) + 4.0 * apart(h, f);
        float across = apart(h, d) + apart(h, i5) + apart(f, i4) + apart(f, b) + 4.0 * apart(e, i);
        bool edge = along < across && ((!like(f, b) && !like(h, d)) || (like(e, i) && !like(f, i4) && !like(h, i5)) || like(e, g) || like(e, cc));
        float ke = apart(f, g), ki = apart(h, cc);
        bool low = 2.0 * ke <= ki && e != g && d != g, steep = ke >= 2.0 * ki && e != cc && b != cc;
        float n = 0.0;
        if (k == 15) n = edge ? 1.0 : 0.5;
        else if (edge) {
            if (k == 10) n = low || steep ? 0.25 : 0.0;
            else if (k == 14) n = low ? 1.0 : steep ? 0.75 : 0.5;
            else if (k == 11) n = steep ? 1.0 : low ? 0.75 : 0.5;
            else if (k == 13) n = low ? 0.75 : 0.0;
            else if (k == 7) n = steep ? 0.75 : 0.0;
            else if (k == 12) n = low ? 0.25 : 0.0;
            else if (k == 3) n = steep ? 0.25 : 0.0;
        }
        if (f == e || h == e || along > across) n = 0.0;
        c = mix(c, apart(e, f) <= apart(e, h) ? f : h, n * known[2].x);
        vec2 w = u; u = v; v = -w;
    }
    return c;
}

// ---- A television ----
vec3 light(vec3 c) { return pow(max(c, vec3(0)), vec3(2.4)); }
/// The light that the glass spreads around bright places.
vec3 halo(vec2 p) {
    vec2 o = floor(p);
    vec3 sum = vec3(0);
    float all = 0.0;
    for (int y = -3; y <= 3; y++) for (int x = -3; x <= 3; x++) { float w = exp(-float(x * x + y * y) / 5.0); sum += light(at(o + vec2(x, y))) * w; all += w; }
    return sum / all;
}
/// A line of the picture at the place `x`, from one dot to the next without a step.
vec3 beam(float x, float y) {
    if (y < 0.0 || y >= size.y) return vec3(0);
    float f = fract(x);
    return mix(light(at(vec2(floor(x), y))), light(at(vec2(floor(x) + 1.0, y))), f * f * (3.0 - 2.0 * f));
}
vec3 tube(vec2 p) {
    vec2 uv = p / target;
    float seen = 1.0;
    if (known[1].z > 0.0) {
        vec2 c = uv * 2.0 - 1.0;
        c *= 1.0 + c.yx * c.yx * vec2(0.030, 0.042);
        uv = c * 0.5 + 0.5;
        // Rounded corners, then a little less light far from the middle.
        vec2 q = max(abs(c) - 0.94, 0.0) / 0.06;
        seen = sat((1.0 - length(q)) * 0.06 * target.y * 0.5) * (1.0 - 0.16 * dot(c, c) * 0.5);
    }
    vec2 q = uv * size - 0.5;
    float first = floor(q.y);
    vec3 sum = vec3(0);
    // The brighter a line, the wider.
    for (int k = -1; k <= 2; k++) {
        vec3 c = beam(q.x, first + float(k)), wide = mix(vec3(0.25), vec3(0.40), sqrt(c));
        float d = q.y - first - float(k);
        sum += c * exp(-d * d / (2.0 * wide * wide));
    }
    vec2 f = fract(q), o = floor(q);
    vec3 around = mix(mix(made(o), made(o + vec2(1, 0)), f.x), mix(made(o + vec2(0, 1)), made(o + 1.0), f.x), f.y);
    sum = sum * 1.05 + around * 0.16;
    // Red, green and blue strips of the glass, when the window has dots enough for them.
    float strip = floor(max(target.y / 1080.0, 1.0) + 0.5), n = mod(floor(p.x / strip), 3.0);
    sum *= mix(vec3(0.80), vec3(1.40), vec3(n == 0.0, n == 1.0, n == 2.0));
    return pow(clamp(sum * seen, 0.0, 1.0), vec3(1.0 / 2.2));
}

// ---- The beam of a television: see filter.hlsl ----
vec3 lit(vec3 c, float from) { vec3 end = from + light(c) * known[2].w * known[2].z; return max(min(end, known[2].y + 1.0) - max(from, known[2].y), 0.0); }
vec3 roll(vec2 p) {
    ivec2 o = ivec2(p);
    float from = p.y / target.y * known[2].z;
    vec3 sum = lit(texelFetch(picture0, o, 0).rgb, from) + lit(texelFetch(picture1, o, 0).rgb, from - known[2].z);
    return pow(clamp(sum, 0.0, 1.0), vec3(1.0 / 2.4));
}
void main() { made_ = vec4(PASS(gl_FragCoord.xy), 1); }
