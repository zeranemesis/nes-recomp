// The filters on the graphics card: the same as in filter.rs, and a finer television, which would cost a processor too much.
// Every pass is one triangle over the whole target.
Texture2D<float4> game : register(t0);
Texture2D<float4> before : register(t1); // what the first pass made
cbuffer Sizes : register(b0) { float2 size; float2 target; float2 middle; float curved; float grid; float force; float turn; float turns; float light_; };
// `force`: how much xBR smooths. `turn` of `turns`: which refresh of the screen, for `roll`; `light_`: how bright that makes the picture.

float4 all_over(uint n : SV_VertexID) : SV_Position { return float4(n == 1 ? 3 : -1, n == 2 ? -3 : 1, 0, 1); }
float3 at(float2 p) { return game.Load(int3(clamp(p, 0, size - 1), 0)).rgb; }

// ---- Sharp dots, only their edges mixed ----
float4 place(float2 p, float2 from) {
    float2 q = p / target * from - 0.5;
    return float4(floor(q), saturate((frac(q) - 0.5) * max(target / from, 1) + 0.5));
}
float4 sharp(float4 p : SV_Position) : SV_Target {
    float4 q = place(p.xy, size);
    float3 c = lerp(lerp(at(q.xy), at(q.xy + float2(1, 0)), q.z), lerp(at(q.xy + float2(0, 1)), at(q.xy + 1), q.z), q.w);
    // Liquid crystals: a thin dark line after each dot.
    float2 t = floor(p.xy);
    if (grid > 0 && any(floor((t + 1) * size / target) != floor(t * size / target))) c *= 0.6875;
    return float4(c, 1);
}
float3 made(float2 p) { return before.Load(int3(clamp(p, 0, middle - 1), 0)).rgb; }
/// From the picture that `smooth` made.
float4 last(float4 p : SV_Position) : SV_Target {
    float4 q = place(p.xy, middle);
    return float4(lerp(lerp(made(q.xy), made(q.xy + float2(1, 0)), q.z), lerp(made(q.xy + float2(0, 1)), made(q.xy + 1), q.z), q.w), 1);
}

// ---- Hyllian's xBR, four dots for one ----
float apart(float3 a, float3 b) {
    float3 d = round((a - b) * 255);
    return floor(dot(abs(float3(dot(d, float3(299, 587, 114)), dot(d, float3(-169, -331, 500)), dot(d, float3(500, -419, -81)))), float3(48, 7, 6)) / 1000);
}
bool like(float3 a, float3 b) { return apart(a, b) < 155; }
bool same(float3 a, float3 b) { return all(a == b); }
float4 smooth(float4 p : SV_Position) : SV_Target {
    float2 t = floor(p.xy), o = floor(t / 4), cell = (t - o * 4) * 2 - 3;
    float3 e = at(o), c = e;
    // The corner studied is the bottom right one; the others come from quarter turns of the axes.
    float2 u = float2(1, 0), v = float2(0, 1);
    [unroll] for (int turn = 0; turn < 4; turn++) {
        float3 f = at(o + u), h = at(o + v);
        // Where the dot made here falls, seen from that corner: 0 to 3 both ways.
        float x = (dot(cell, u) + 3) / 2, y = (dot(cell, v) + 3) / 2, k = y * 4 + x;
        float3 b = at(o - v), cc = at(o + u - v), d = at(o - u), g = at(o - u + v), i = at(o + u + v);
        float3 f4 = at(o + 2 * u), i4 = at(o + 2 * u + v), h5 = at(o + 2 * v), i5 = at(o + u + 2 * v);
        float along = apart(e, cc) + apart(e, g) + apart(i, h5) + apart(i, f4) + 4 * apart(h, f);
        float across = apart(h, d) + apart(h, i5) + apart(f, i4) + apart(f, b) + 4 * apart(e, i);
        bool edge = along < across && ((!like(f, b) && !like(h, d)) || (like(e, i) && !like(f, i4) && !like(h, i5)) || like(e, g) || like(e, cc));
        float ke = apart(f, g), ki = apart(h, cc);
        bool low = 2 * ke <= ki && !same(e, g) && !same(d, g), steep = ke >= 2 * ki && !same(e, cc) && !same(b, cc);
        float n = 0;
        if (k == 15) n = edge ? 1 : 0.5;
        else if (edge) {
            if (k == 10) n = low || steep ? 0.25 : 0;
            else if (k == 14) n = low ? 1 : steep ? 0.75 : 0.5;
            else if (k == 11) n = steep ? 1 : low ? 0.75 : 0.5;
            else if (k == 13) n = low ? 0.75 : 0;
            else if (k == 7) n = steep ? 0.75 : 0;
            else if (k == 12) n = low ? 0.25 : 0;
            else if (k == 3) n = steep ? 0.25 : 0;
        }
        if (same(f, e) || same(h, e) || along > across) n = 0;
        c = lerp(c, apart(e, f) <= apart(e, h) ? f : h, n * force);
        float2 w = u; u = v; v = -w;
    }
    return float4(c, 1);
}

// ---- A television ----
float3 light(float3 c) { return pow(max(c, 0), 2.4); }
/// The light that the glass spreads around bright places.
float4 halo(float4 p : SV_Position) : SV_Target {
    float2 o = floor(p.xy);
    float3 sum = 0;
    float all = 0;
    [unroll] for (int y = -3; y <= 3; y++) [unroll] for (int x = -3; x <= 3; x++) { float w = exp(-(x * x + y * y) / 5.0); sum += light(at(o + float2(x, y))) * w; all += w; }
    return float4(sum / all, 1);
}
/// A line of the picture at the place `x`, from one dot to the next without a step.
float3 beam(float x, float y) {
    if (y < 0 || y >= size.y) return 0;
    float f = frac(x);
    return lerp(light(at(float2(floor(x), y))), light(at(float2(floor(x) + 1, y))), f * f * (3 - 2 * f));
}
float4 tube(float4 p : SV_Position) : SV_Target {
    float2 uv = p.xy / target;
    float seen = 1;
    if (curved > 0) {
        float2 c = uv * 2 - 1;
        c *= 1 + c.yx * c.yx * float2(0.030, 0.042);
        uv = c * 0.5 + 0.5;
        // Rounded corners, then a little less light far from the middle.
        float2 q = max(abs(c) - 0.94, 0) / 0.06;
        seen = saturate((1 - length(q)) * 0.06 * target.y * 0.5) * (1 - 0.16 * dot(c, c) * 0.5);
    }
    float2 q = uv * size - 0.5;
    float first = floor(q.y);
    float3 sum = 0;
    // The brighter a line, the wider.
    [unroll] for (int k = -1; k <= 2; k++) {
        float3 c = beam(q.x, first + k), wide = lerp(0.25, 0.40, sqrt(c));
        float d = q.y - first - k;
        sum += c * exp(-d * d / (2 * wide * wide));
    }
    float2 f = frac(q), o = floor(q);
    float3 around = lerp(lerp(made(o), made(o + float2(1, 0)), f.x), lerp(made(o + float2(0, 1)), made(o + 1), f.x), f.y);
    sum = sum * 1.05 + around * 0.16;
    // Red, green and blue strips of the glass, when the window has dots enough for them.
    float strip = floor(max(target.y / 1080, 1) + 0.5), n = fmod(floor(p.x / strip), 3);
    float3 mask = float3(n == 0, n == 1, n == 2);
    sum *= lerp(0.80, 1.40, mask);
    return float4(pow(saturate(sum * seen), 1 / 2.2), 1);
}

// ---- The beam of a television, on a screen quick enough to show each picture several times ----
// Each place is lit when the beam passes, for as long as its light takes, then goes dark: the eye sees moving things sharp.
// The idea is that of the simulator of Blur Busters. `game` is the finished picture here, `before` the one shown before it.
float3 lit(float3 c, float from) { float3 end = from + light(c) * light_ * turns; return max(min(end, turn + 1) - max(from, turn), 0); }
float4 roll(float4 p : SV_Position) : SV_Target {
    int3 o = int3(p.xy, 0);
    float from = p.y / target.y * turns;
    float3 sum = lit(game.Load(o).rgb, from) + lit(before.Load(o).rgb, from - turns);
    return float4(pow(saturate(sum), 1 / 2.4), 1);
}
