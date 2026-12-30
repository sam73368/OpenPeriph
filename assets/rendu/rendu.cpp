// Rendu 3D des appareils d'OpenPeriph, vus de dessus (lancer de chemins sur champs de distance).
// g++ -O3 -march=native -ffast-math -fopenmp rendu.cpp -o rendu && ./rendu casque 760 720 160 sortie
// Produit sortie_base.raw (RVBA, ombre comprise) et sortie_lum.raw (une zone lumineuse par canal).
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <vector>
#include <algorithm>
#include <functional>
#include <string>
struct V { float x, y, z; };
static inline V operator+(V a, V b) { return {a.x + b.x, a.y + b.y, a.z + b.z}; }
static inline V operator-(V a, V b) { return {a.x - b.x, a.y - b.y, a.z - b.z}; }
static inline V operator*(V a, float k) { return {a.x * k, a.y * k, a.z * k}; }
static inline V operator*(V a, V b) { return {a.x * b.x, a.y * b.y, a.z * b.z}; }
static inline float dot(V a, V b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
static inline float len(V a) { return sqrtf(dot(a, a)); }
static inline V norm(V a) { return a * (1.f / (len(a) + 1e-12f)); }
static inline V cross(V a, V b) { return {a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x}; }
static inline float cl(float x, float a = 0, float b = 1) { return x < a ? a : x > b ? b : x; }
static inline float mix(float a, float b, float t) { return a + (b - a) * t; }
static inline float hyp(float a, float b) { return sqrtf(a * a + b * b); }
static inline float smin(float a, float b, float k) { float h = std::max(k - fabsf(a - b), 0.f) / k; return std::min(a, b) - h * h * k * .25f; }
static inline float smax(float a, float b, float k) { return -smin(-a, -b, k); }
struct Rng { unsigned s; float operator()() { s ^= s << 13; s ^= s >> 17; s ^= s << 5; return (s >> 8) * (1.f / 16777216.f); } };

// ---------------------------------------------------------------- formes
static float box(V p, V c, V b, float r) { V q = {fabsf(p.x - c.x) - b.x + r, fabsf(p.y - c.y) - b.y + r, fabsf(p.z - c.z) - b.z + r};
    V m = {std::max(q.x, 0.f), std::max(q.y, 0.f), std::max(q.z, 0.f)}; return len(m) + std::min(std::max(q.x, std::max(q.y, q.z)), 0.f) - r; }
static float caps(V p, V a, V b, float r) { V pa = p - a, ba = b - a; float h = cl(dot(pa, ba) / dot(ba, ba)); return len(pa - ba * h) - r; }
// Volume à contour 2D d, entre z0 et z1, arêtes adoucies r
static float extr(float d, float z, float z0, float z1, float r) { float h = fabsf(z - (z0 + z1) * .5f) - (z1 - z0) * .5f + r; d += r;
    return std::min(std::max(d, h), 0.f) + hyp(std::max(d, 0.f), std::max(h, 0.f)) - r; }
static float ell(float x, float y, float a, float b) { float k = hyp(x / a, y / b), g = hyp(x / (a * a), y / (b * b)); return k < 1e-4f ? -std::min(a, b) : k * (k - 1) / g; }
static float seg2(float x, float y, float ax, float ay, float bx, float by) { float px = x - ax, py = y - ay, qx = bx - ax, qy = by - ay, h = cl((px * qx + py * qy) / (qx * qx + qy * qy)); return hyp(px - qx * h, py - qy * h); }
static float rect2(float x, float y, float cx, float cy, float w, float h, float r) { float a = fabsf(x - cx) - w + r, b = fabsf(y - cy) - h + r; return hyp(std::max(a, 0.f), std::max(b, 0.f)) + std::min(std::max(a, b), 0.f) - r; }
static float hexa(float x, float y, float r) { x = fabsf(x); y = fabsf(y); return std::max(x * .8660254f + y * .5f, y) - r; }

struct Mat { V alb; float rough, spec; int zone; };  // zone >= 0 : diffuseur lumineux
struct Hit { float d; int m; };
static inline void U(Hit &h, float d, int m) { if (d < h.d) h = {d, m}; }
struct Scene { Hit (*map)(V); std::vector<Mat> mats; std::vector<std::function<V(float, float)>> lamps; float half, cx, cy, power, top; };

// ---------------------------------------------------------------- casque, posé à plat, coques vers le haut
static Hit casque(V p) {
    Hit h = {1e9f, 0};
    float ax = fabsf(p.x);
    // Arceau : bande métallique
    float R = ell(p.x, p.y - .02f, .80f, .86f);
    float up = smax(R, -p.y - .16f, .02f);
    (void)up;
    float band = extr(std::max(fabsf(R) - .046f, -p.y - .12f), p.z, .10f, .40f, .026f);
    U(h, band, 0);
    // Sangle tissée sous l'arceau
    float S = ell(p.x, p.y + .06f, .665f, .745f);
    float cut = std::max(fabsf(S) - .020f, -p.y + .02f);
    float strap = extr(cut, p.z, .13f, .37f, .016f) - .0016f * sinf(p.x * 120) * sinf(p.y * 120);
    U(h, strap, 1);
    // Attaches de la sangle
    U(h, caps({ax, p.y, p.z}, {.655f, .02f, .25f}, {.775f, -.02f, .25f}, .042f), 2);
    // Étriers
    V q = {ax, p.y, p.z};
    float yoke = std::min(caps(q, {.80f, -.10f, .27f}, {.815f, -.26f, .30f}, .048f), 1e9f);
    float arc = fabsf(ell(ax - .80f, p.y + .60f, .365f, .425f)) - .024f;
    arc = std::max(arc, -(p.y + .60f) - .02f);
    yoke = smin(yoke, extr(arc, p.z, .22f, .31f, .02f), .05f);
    U(h, yoke, 0);
    // Coussinet
    float ex = ell(ax - .80f, p.y + .60f, .345f, .405f);
    V t = {std::max(ex + .10f, -1.f), 0, p.z - .115f};
    float cush = hyp(std::max(t.x, 0.f), t.z) - .10f; cush = std::max(cush, ex - .02f);
    cush -= .0012f * sinf(p.x * 95) * sinf(p.y * 95);
    U(h, cush, 1);
    // Coque
    float dome = .335f + .055f * (1 - cl((ex + .345f) / .345f) * cl((ex + .345f) / .345f));
    float cup = extr(ex + .035f, p.z, .17f, dome, .05f);
    float rr = ell(ax - .80f, p.y + .60f, .215f, .255f);
    // Gorge du voyant, puis plaque centrale en creux
    float groove = extr(fabsf(rr) - .021f, p.z, dome - .028f, 1.f, .004f);
    cup = smax(cup, -groove, .006f);
    float plate = extr(rr + .035f, p.z, dome - .012f, 1.f, .02f);
    cup = smax(cup, -plate, .01f);
    U(h, cup, 2);
    // Anneau lumineux
    U(h, extr(fabsf(rr) - .0165f, p.z, .2f, dome - .010f, .006f), p.x < 0 ? 5 : 6);
    // Plaque : fines rainures concentriques et relief hexagonal
    float disc = extr(rr + .042f, p.z, .2f, dome - .004f, .012f);
    float hx = hexa(ax - .80f, p.y + .60f, .085f);
    disc = std::max(disc, -extr(fabsf(hx) - .006f, p.z, dome - .012f, 1.f, .002f));
    U(h, disc, 3);
    // Vis des étriers
    U(h, extr(hyp(ax - .80f, p.y + .165f) - .026f, p.z, .2f, .352f, .008f), 4);
    // Molette de volume et bouton, sur la coque gauche
    if (p.x < 0) {
        float a = atan2f(p.y + .60f, p.x + .80f);
        U(h, extr(hyp(p.x + 1.115f, p.y + .60f) - .05f - .003f * sinf(a * 0 + atan2f(p.y + .60f, p.x + 1.115f) * 26), p.z, .19f, .25f, .008f), 4);
        // Micro : tige souple et bonnette
        float m = 1e9f;
        V a0 = {-.70f, -.95f, .20f};
        V k[] = {a0, {-.655f, -1.065f, .19f}, {-.56f, -1.14f, .18f}, {-.43f, -1.175f, .17f}, {-.30f, -1.18f, .165f}};
        for (int i = 0; i < 4; i++) m = smin(m, caps(p, k[i], k[i + 1], .021f + .0025f * sinf(120 * (p.x + p.y * .6f))), .01f);
        U(h, m, 2);
        U(h, caps(p, {-.30f, -1.18f, .165f}, {-.18f, -1.175f, .165f}, .047f) - .002f * sinf(p.x * 150) * sinf(p.y * 150) , 1);
    }
    return h;
}

// ---------------------------------------------------------------- souris ergonomique
static Hit souris(V p) {
    Hit h = {1e9f, 0};
    // Contour vu de dessus : taille resserrée, dos large
    float t = cl((p.y + .95f) / 1.9f);                        // 0 arrière, 1 avant
    float wl = .455f + .05f * sinf(t * 5.2f + .4f) - .09f * powf(t, 5.f);
    float wr = .455f + .055f * sinf(t * 5.2f + .4f) - .07f * powf(t, 5.f);
    float w = p.x < 0 ? wl : wr;
    float e = powf(powf(fabsf(p.x) / w, 2.6f) + powf(fabsf(p.y) / .95f, 3.4f), 1.f / 2.8f);
    float out = (e - 1) * .42f;
    // Dos bombé
    float back = .47f * expf(-powf((p.y + .30f) / .62f, 2.f)) + .15f + .07f * t;
    float hgt = back * powf(std::max(1 - powf(cl(e), 3.2f), 0.f), .42f);
    float body = std::max(out, (p.z - hgt) * .55f);
    body = std::max(body, -p.z + .02f);
    // Repose-pouce
    float th = ell(p.x + .43f, p.y + .13f, .255f, .47f);
    float wing = extr(th, p.z, .02f, .115f + .05f * cl((p.x + .7f) * 2), .045f);
    float shell = smin(body, wing, .10f);
    float raw = shell;
    // Joints entre les pièces
    float g1 = extr(fabsf(p.x + .005f) - .0075f, p.z, .05f, 1, .001f); g1 = std::max(g1, -(p.y - .16f));
    float yb = .13f + .10f * fabsf(p.x);
    float g2 = std::max(fabsf(p.y - yb) - .0075f, fabsf(p.x) - .43f);
    float side = fabsf(p.x + .335f + .05f * sinf(p.y * 3 + .6f)) - .0065f; side = std::max(side, fabsf(p.y + .02f) - .74f);
    float side2 = fabsf(p.x - .345f - .045f * sinf(p.y * 3 + .6f)) - .0065f; side2 = std::max(side2, fabsf(p.y + .1f) - .72f);
    float gr = std::min(std::min(g1, g2), std::min(side, side2));
    float inner = shell + .022f;
    shell = smax(shell, -std::max(gr, -inner), .010f);
    int m = 0;
    if (p.x < -.335f - .05f * sinf(p.y * 3 + .6f)) m = 1; else if (p.x > .345f + .045f * sinf(p.y * 3 + .6f)) m = 1; else if (p.y > yb) m = 2;
    // Caoutchouc strié sous le pouce
    if (m == 1 && p.z < .36f) shell += .004f * (sinf((p.x * .5f + p.y) * 85) > .2f ? 1.f : 0.f) * cl((p.x < 0 ? -p.x - .42f : -1) * 12);
    // Logement de la molette
    float slot = rect2(p.x + .005f, p.y - .55f, 0, 0, .066f, .20f, .06f);
    shell = smax(shell, -extr(slot, p.z, .08f, 1, .01f), .014f);
    U(h, shell, m);
    // Cadre lumineux autour de la molette
    U(h, extr(fabsf(slot + .010f) - .007f, p.z, .1f, .235f, .003f), 6);
    // Molette métallique crantée
    float wy = p.y - .55f, wz = p.z - .165f, a = atan2f(wz, wy);
    float wheel = extr(hyp(wy, wz) - .145f - .004f * sinf(a * 34), p.x + .005f, -.038f, .038f, .012f);
    U(h, wheel, 4);
    // Boutons : panneaux qui suivent la courbe de la coque
    auto relief = [&](float d2, float up) { return smax(raw - up, d2, .010f); };
    for (int i = 0; i < 2; i++) { float cy = .10f - i * .255f, ed = -.372f - .05f * sinf(p.y * 3 + .6f); U(h, relief(rect2(p.x, p.y, ed, cy, .030f, .112f, .022f), .022f), 3); }
    U(h, relief(rect2(p.x, p.y, -.385f, .335f, .032f, .072f, .025f), .020f), 3);
    for (int i = 0; i < 2; i++) U(h, relief(rect2(p.x, p.y, -.318f + .012f * i, .515f + i * .155f, .024f, .062f, .014f), .016f), 3);
    U(h, relief(rect2(p.x, p.y, -.005f, .275f, .036f, .052f, .018f), .018f), 3);
    for (int i = 0; i < 3; i++) U(h, relief(rect2(p.x, p.y, -.225f, .035f - i * .050f, .040f, .0105f, .004f), .005f), 6);
    float hx = hexa(p.x + .005f, p.y + .44f, .105f);
    U(h, relief(std::max(hx, -(hx + .034f)), .004f), 5);
    // Câble tressé
    float cab = hyp(p.x + .005f + .03f * sinf((p.y - .9f) * 5), p.z - .09f) - .036f - .002f * sinf(p.y * 130);
    U(h, std::max(cab, .90f - p.y), 1);
    U(h, extr(hyp(p.x + .005f, p.z - .10f) - .062f, p.y, .86f, 1.02f, .02f), 1);
    return h;
}

// ---------------------------------------------------------------- autres familles de souris
// Formes génériques, sans marque : 1 ergonomique, 2 symétrique, 3 à pavé latéral, 4 ajourée
static int VAR = 1;
static Hit souris_v(V p) {
    Hit h = {1e9f, 0};
    const bool sym = VAR == 2 || VAR == 4, mmo = VAR == 3;
    if (!sym) p.x += .085f * (p.y * p.y - .30f);  // l'ergonomique est cintrée
    float t = cl((p.y + .95f) / 1.9f), s = sinf(t * 5.2f + .4f);
    float wl = sym ? .425f + .040f * s - .05f * powf(t, 5.f) : .47f + .040f * s - .10f * powf(t, 4.f);
    float wr = sym ? wl : .485f + .050f * s - .06f * powf(t, 5.f);
    if (mmo) wl -= .075f;
    float w = p.x < 0 ? wl : wr;
    float e = powf(powf(fabsf(p.x) / w, 2.6f) + powf(fabsf(p.y) / .95f, sym ? 3.0f : 3.4f), 1.f / 2.8f);
    float out = (e - 1) * .42f;
    float back = (sym ? .36f : .50f) * expf(-powf((p.y + (sym ? .18f : .34f)) / .62f, 2.f)) + .15f + .07f * t;
    if (!sym) back *= 1 - .16f * p.x;  // penchée vers la droite, comme la main
    float hgt = back * powf(std::max(1 - powf(cl(e), 3.2f), 0.f), .42f);
    float body = std::max(std::max(out, (p.z - hgt) * .55f), -p.z + .02f);
    if (!sym) body = smax(body, -(hyp(hyp((p.x + .66f) * 1.0f, (p.y + .02f) * .42f), (p.z - .30f) * .8f) - .20f), .09f);  // creux du pouce
    float shell = body, wing = 1e9f, wt = 0;
    if (mmo) {
        // Panneau du pouce, incliné vers l'extérieur
        wt = .20f + .22f * (p.x + .62f);
        wing = std::max(smax(ell(p.x + .43f, p.y - .01f, .255f, .66f), fabsf(p.y - .01f) - .50f, .12f), (p.z - wt) * .9f); wing = std::max(wing, -p.z + .02f);
        shell = smin(shell, wing - .01f, .13f);
    }
    float raw = shell;
    float ed = sym ? .315f : .335f;
    float g1 = extr(fabsf(p.x + .005f) - .0075f, p.z, .05f, 1, .001f); g1 = std::max(g1, -(p.y - (sym ? .10f : .16f)));
    float yb = (sym ? .08f : .13f) + .10f * fabsf(p.x);
    float g2 = std::max(fabsf(p.y - yb) - .0075f, fabsf(p.x) - .43f);
    float sl = ed + .045f * sinf(p.y * 3 + .6f);
    float side = std::max(fabsf(fabsf(p.x) - sl) - .0065f, fabsf(p.y + .02f) - .72f);
    float gr = std::min(std::min(g1, g2), side), inner = shell + .022f;
    shell = smax(shell, -std::max(gr, -inner), .010f);
    int m = fabsf(p.x) > sl ? 1 : p.y > yb ? 2 : 0;
    if (VAR == 4 && p.y < yb - .06f && fabsf(p.x) < sl - .05f) {
        // Coque ajourée : alvéoles hexagonales
        float sx = .118f, sy = .102f, r = floorf(p.y / sy + .5f), ox = (((int)r) & 1) ? sx * .5f : 0;
        float cx = (floorf((p.x - ox) / sx + .5f)) * sx + ox, cy = r * sy;
        bool near = hyp(cx, (cy + .47f)) < .17f || cy > yb - .10f || cy < -.74f || fabsf(cx) > sl - .075f;
        if (!near) { float hx = hexa(p.y - cy, p.x - cx, .040f); shell = smax(shell, -std::max(hx, -(shell + .10f)), .010f); }
    }
    if (m == 1 && !mmo && p.z < .34f) shell += .0035f * (sinf((fabsf(p.x) * .5f + p.y) * 85) > .2f ? 1.f : 0.f) * cl((fabsf(p.x) - .40f) * 12);
    float slot = rect2(p.x + .005f, p.y - .55f, 0, 0, .066f, .20f, .06f);
    shell = smax(shell, -extr(slot, p.z, .08f, 1, .01f), .014f);
    U(h, shell, m);
    U(h, extr(fabsf(slot + .010f) - .007f, p.z, .1f, .235f, .003f), 6);
    float wy = p.y - .55f, wz = p.z - .165f, a = atan2f(wz, wy);
    U(h, extr(hyp(wy, wz) - .145f - .004f * sinf(a * 34), p.x + .005f, -.038f, .038f, .012f), 4);
    auto relief = [&](float d2, float up) { return smax(raw - up, d2, .010f); };
    if (mmo) {
        for (int r = 0; r < 4; r++) for (int c = 0; c < 3; c++) {
            float d2 = rect2(p.x, p.y, -.600f + c * .092f, .265f - r * .158f, .037f, .064f, .018f);
            U(h, std::max(d2, fabsf(p.z - wt + .02f) * .9f - .050f), 3);
            U(h, std::max(fabsf(d2 - .010f) - .006f, fabsf(p.z - wt + .01f) * .9f - .020f), 7);
        }
    } else for (int i = 0; i < 2; i++) U(h, relief(rect2(p.x, p.y, -sl - .032f, .16f - i * .27f, .026f, .118f, .020f), .020f), 3);
    U(h, relief(rect2(p.x, p.y, -.005f, .275f, .036f, .052f, .018f), .018f), 3);
    if (mmo) U(h, relief(rect2(p.x, p.y, -.005f, .165f, .036f, .036f, .018f), .018f), 3);
    // Emblème neutre : un simple cercle
    float ly = sym ? .47f : .44f, ci = hyp(p.x + .005f, p.y + ly) - .085f;
    U(h, relief(std::max(ci, -(ci + .030f)), .004f), 5);
    float cab = hyp(p.x + .005f + .03f * sinf((p.y - .9f) * 5), p.z - .09f) - .034f - .002f * sinf(p.y * 130);
    U(h, std::max(cab, .90f - p.y), 1);
    U(h, extr(hyp(p.x + .005f, p.z - .10f) - .058f, p.y, .86f, 1.0f, .02f), 1);
    return h;
}

// ---------------------------------------------------------------- casque à arceau rembourré, avec ou sans oreilles de chat
static bool CHAT = false;
static Hit arceau(V p) {
    Hit h = {1e9f, 0};
    float ax = fabsf(p.x); V q = {ax, p.y, p.z};
    // Arceau épais, coussin dessous, couture au milieu
    float R = ell(p.x, p.y - .02f, .80f, .84f);
    float band = extr(std::max(fabsf(R) - .070f, -p.y - .02f), p.z, .08f, .44f, .06f);
    band = smax(band, -std::max(fabsf(R - .012f) - .006f, .40f - p.z), .01f);
    U(h, band, 0);
    float pad = extr(std::max(fabsf(R + .105f) - .055f, -p.y + .16f), p.z, .10f, .42f, .05f) - .0014f * sinf(p.x * 90) * sinf(p.y * 90);
    U(h, pad, 1);
    // Glissières métalliques et fourches
    U(h, caps(q, {.795f, .06f, .26f}, {.80f, -.24f, .28f}, .040f), 4);
    float fork = fabsf(ell(ax - .80f, p.y + .62f, .385f, .400f)) - .030f; fork = std::max(fork, -(p.y + .62f) + .02f);
    U(h, extr(fork, p.z, .20f, .32f, .03f), 0);
    // Coussinet rond et épais, puis coque
    float ex = ell(ax - .80f, p.y + .62f, .372f, .388f);
    float cush = hyp(std::max(ex + .11f, 0.f), p.z - .13f) - .115f; cush = std::max(cush, ex - .025f) - .0012f * sinf(p.x * 95) * sinf(p.y * 95);
    U(h, cush, 1);
    float k = cl((ex + .37f) / .37f), dome = .36f + .05f * (1 - k * k);
    float rr = ell(ax - .80f, p.y + .62f, .262f, .272f);
    float cup = extr(ex + .045f, p.z, .17f, dome, .07f);
    cup = smax(cup, -extr(fabsf(rr) - .017f, p.z, dome - .026f, 1.f, .004f), .006f);
    U(h, cup, 2);
    U(h, extr(fabsf(rr) - .0130f, p.z, .2f, dome - .009f, .005f), p.x < 0 ? 5 : 6);
    // Grille perforée au centre
    float disc = extr(rr + .045f, p.z, .2f, dome + .006f, .02f);
    float gx = ax - .80f, gy = p.y + .62f, sx = .044f, r = floorf(gy / (sx * .87f) + .5f), ox = (((int)r) & 1) ? sx * .5f : 0;
    float cx = floorf((gx - ox) / sx + .5f) * sx + ox;
    if (rr < -.075f) disc = std::max(disc, -extr(hyp(gx - cx, gy - r * sx * .87f) - .0125f, p.z, dome - .02f, 1.f, .002f));
    U(h, disc, 3);
    if (CHAT) {
        // Oreilles : deux triangles arrondis, cœur lumineux
        float ex2 = ax - .50f, ey = p.y - .80f, ca = .80f, sa = -.60f, u = ex2 * ca + ey * sa, v = -ex2 * sa + ey * ca;
        auto tri = [&](float r2) { float d1 = u * .8f + v * .6f, d2 = -u * .8f + v * .6f; return smax(smax(d1, d2, .10f) - r2, -v - .06f, .08f); };
        U(h, extr(tri(.20f), p.z, .10f, .42f, .05f), 2);
        U(h, extr(tri(.115f), p.z, .2f, .432f, .012f), p.x < 0 ? 7 : 8);
    }
    if (p.x < 0) {
        V k0[] = {{-.72f, -.98f, .20f}, {-.665f, -1.085f, .19f}, {-.565f, -1.15f, .18f}, {-.43f, -1.18f, .17f}, {-.30f, -1.185f, .165f}};
        float m = 1e9f; for (int i = 0; i < 4; i++) m = smin(m, caps(p, k0[i], k0[i + 1], .021f + .0025f * sinf(120 * (p.x + p.y * .6f))), .01f);
        U(h, m, 2);
        U(h, caps(p, {-.31f, -1.185f, .165f}, {-.20f, -1.18f, .165f}, .050f) - .002f * sinf(p.x * 150) * sinf(p.y * 150), 1);
    }
    return h;
}

// ---------------------------------------------------------------- carte mère
static Hit carte(V p) {
    Hit h = {1e9f, 0};
    U(h, box(p, {0, 0, .03f}, {.80f, .96f, .025f}, .012f), 0);
    // Pistes gravées
    // Capot des ports et bande lumineuse
    float io = box(p, {-.655f, .49f, .22f}, {.125f, .42f, .19f}, .035f);
    float dg = p.x * .7071f + p.y * .7071f;
    io = std::max(io, -std::max(fabsf(dg - floorf(dg / .11f + .5f) * .11f) - .009f, .395f - p.z - .0f * p.x));
    U(h, io, 1);
    U(h, box(p, {-.515f, .49f, .28f}, {.012f, .36f, .10f}, .006f), 5);
    // Radiateurs d'alimentation à ailettes
    auto fins = [&](V c, V b, int axis) { float d = box(p, c, b, .02f), u = axis ? p.y - c.y : p.x - c.x; float g = fabsf(u - floorf(u / .052f + .5f) * .052f) - .011f; return std::max(d, -std::max(g, c.z + b.z * .1f - p.z)); };
    U(h, fins({-.38f, .46f, .15f}, {.075f, .30f, .12f}, 1), 2);
    U(h, fins({-.10f, .855f, .15f}, {.24f, .06f, .12f}, 0), 2);
    // Ventilateur du processeur
    float fx = p.x + .06f, fy = p.y - .45f, r = hyp(fx, fy), a = atan2f(fy, fx);
    U(h, extr(rect2(fx, fy, 0, 0, .265f, .265f, .05f), p.z, .05f, .20f, .02f), 2);
    U(h, extr(fabsf(r - .235f) - .020f, p.z, .10f, .36f, .010f), 1);
    U(h, extr(fabsf(r - .235f) - .0085f, p.z, .2f, .368f, .004f), 6);
    float sw = a * 7 + r * 9; float blade = sinf(sw);
    U(h, std::max((std::max(r - .207f, fabsf(p.z - .27f - .045f * blade) - .010f)) * .5f, .06f - r), 3);
    U(h, extr(r - .075f, p.z, .1f, .345f, .02f), 1);
    // Barrettes de mémoire
    for (int i = 0; i < 4; i++) { float x = .36f + i * .085f; U(h, box(p, {x, .42f, .20f}, {.021f, .40f, .16f}, .008f), i & 1 ? 1 : 2); U(h, box(p, {x, .42f, .08f}, {.032f, .44f, .05f}, .008f), 3); }
    // Connecteur d'alimentation, bande à droite
    U(h, box(p, {.735f, .35f, .11f}, {.035f, .20f, .08f}, .008f), 3);
    U(h, box(p, {.775f, -.30f, .07f}, {.010f, .30f, .025f}, .006f), 8);
    // Ports PCI-Express et capots SSD
    for (int i = 0; i < 2; i++) { float y = -.17f - i * .42f;
        U(h, box(p, {-.14f, y, .11f}, {.46f, .030f, .07f}, .010f), 4); U(h, box(p, {-.14f, y, .13f}, {.445f, .008f, .08f}, .003f), 3);
        U(h, box(p, {-.13f, y - .155f, .085f}, {.44f, .062f, .05f}, .014f), 2); }
    U(h, box(p, {-.13f, -.255f, .075f}, {.44f, .009f, .035f}, .005f), 7);
    // Puce principale
    float ch = box(p, {.55f, -.42f, .12f}, {.17f, .24f, .09f}, .025f); float d2 = (p.x - .55f) * .8f - (p.y + .42f) * .6f;
    ch = std::max(ch, -std::max(fabsf(d2 - floorf(d2 / .085f + .5f) * .085f) - .007f, .195f - p.z));
    U(h, ch, 2);
    // Prises adressables, haut et bas
    U(h, box(p, {.02f, .945f, .075f}, {.32f, .010f, .03f}, .005f), 9); U(h, box(p, {.02f, -.93f, .075f}, {.42f, .010f, .03f}, .005f), 10);
    // Condensateurs
    for (int i = 0; i < 7; i++) U(h, extr(hyp(p.x + .72f - i * .055f, p.y + .02f) - .020f, p.z, .04f, .15f, .006f), 4);
    for (int i = 0; i < 5; i++) U(h, extr(hyp(p.x + .72f, p.y + .28f + i * .11f) - .026f, p.z, .04f, .17f, .006f), i & 1 ? 2 : 4);
    for (int i = 0; i < 8; i++) U(h, box(p, {-.62f + i * .15f, -.86f, .07f}, {.05f, .022f, .04f}, .004f), 3);
    return h;
}

// ---------------------------------------------------------------- touche (sert de patron étirable) et châssis
static Hit touche(V p) {
    Hit h = {1e9f, 0};
    float z = p.z, k = cl(z / .55f);
    float d = rect2(p.x, p.y - .05f * k, 0, 0, .90f - .17f * k, .90f - .17f * k, .14f);
    float dish = .62f - .055f * (1 - cl(p.x * p.x * 1.6f));
    float b = smax(d * .9f, z - dish, .12f); b = std::max(b, -z - .1f);
    U(h, b, 0);
    return h;
}
static float KW = 23.2f;
static Hit chassis(V p) {
    Hit h = {1e9f, 0};
    float W = KW * .5f, H = 3.475f;
    float d = rect2(p.x, p.y, 0, 0, W, H, .32f);
    float b = extr(d, p.z, 0, .75f, .16f);
    // Plateau en creux sous les touches : aluminium brossé
    float in = rect2(p.x, p.y, 0, 0, W - .26f, H - .26f, .14f);
    b = smax(b, -extr(in, p.z, .52f, 3, .03f), .05f);
    U(h, b, p.z < .56f && in < 0 ? 1 : 0);
    if (KW > 20) {
        // Écran et molette
        float ox = -W + .35f, oy = H - .35f;
        U(h, extr(rect2(p.x, p.y, ox + 19.8f, oy - .5f, 1.36f, .42f, .10f), p.z, .4f, .80f, .05f), 2);
        U(h, extr(rect2(p.x, p.y, ox + 19.8f, oy - .5f, 1.27f, .335f, .05f), p.z, .4f, .82f, .02f), 3);
        U(h, extr(rect2(p.x, p.y, ox + 21.9f, oy - .5f, .46f, .38f, .09f), p.z, .4f, .74f, .05f), 2);
        float wy = p.y - (oy - .5f), wz = p.z - .55f;
        U(h, extr(hyp(wy, wz) - .36f - .012f * sinf(atan2f(wz, wy) * 30), p.x, ox + 21.6f, ox + 22.2f, .04f), 4);
    }
    return h;
}

// ---------------------------------------------------------------- éclairage du studio
struct Box { V dir, col; float cosw; };
static const Box BOX[3] = {{norm({-.45f, .62f, .75f}), {5.0f, 4.92f, 4.8f}, .84f}, {norm({.85f, -.1f, .45f}), {2.0f, 2.6f, 3.6f}, .925f}, {norm({-.8f, -.55f, .35f}), {1.3f, 1.05f, 1.75f}, .945f}};
static V fond(V d) { return V{.16f, .18f, .24f} * (.45f + .75f * cl(d.z)); }
static V sky(V d) { V b = fond(d); for (auto &x : BOX) b = b + x.col * cl((dot(d, x.dir) - x.cosw) / .03f + .5f); return b; }

static bool march(const Scene &S, V o, V d, float tmax, V &p, int &m) {
    float t = 0;
    for (int i = 0; i < 190; i++) {
        p = o + d * t; Hit h = S.map(p);
        if (h.d < 6e-4f) { m = h.m; return true; }
        t += h.d * .86f; if (t > tmax || (p.z > S.top && d.z > 0)) return false;
    }
    m = S.map(p).m; return true;
}
static V normal(const Scene &S, V p) { const float e = 7e-4f; V a = {1, -1, -1}, b = {-1, -1, 1}, c = {-1, 1, -1}, d = {1, 1, 1};
    return norm(a * S.map(p + a * e).d + b * S.map(p + b * e).d + c * S.map(p + c * e).d + d * S.map(p + d * e).d); }
static V hemi(V n, Rng &r) { float u = 6.2831853f * r(), z = 2 * r() - 1, s = sqrtf(std::max(0.f, 1 - z * z)); return norm(n + V{s * cosf(u), s * sinf(u), z} * .999f); }

// Marche contre les objets et la table (z = 0)
static int trace(const Scene &S, V o, V d, V &p, int &m) {
    float tf = d.z < -1e-5f ? -o.z / d.z : 1e9f;
    if (march(S, o, d, std::min(tf, 60.f), p, m)) return 1;
    if (tf < 60) { p = o + d * tf; return 2; }
    return 0;
}
static const V TABLE = {.14f, .15f, .19f};
static V direct(const Scene &S, V p, V n, Rng &r) {
    V sum = {0, 0, 0};
    for (auto &x : BOX) {
        float c = 1 - r() * (1 - x.cosw), s = sqrtf(1 - c * c), u = 6.2831853f * r();
        V a = norm(cross(x.dir, fabsf(x.dir.z) < .9f ? V{0, 0, 1} : V{1, 0, 0})), b = cross(x.dir, a), l = a * (s * cosf(u)) + b * (s * sinf(u)) + x.dir * c;
        float k = dot(n, l); if (k <= 0) continue;
        V q; int m; if (march(S, p, l, 6, q, m)) continue;
        sum = sum + x.col * (k * 2 * (1 - x.cosw));
    }
    return sum;
}
static V radiance(const Scene &S, V o, V d, Rng &r, int depth) {
    V thr = {1, 1, 1}, sum = {0, 0, 0}; bool diff = false;
    for (int k = 0; k < depth; k++) {
        V p; int m; int t = trace(S, o, d, p, m);
        if (!t) return sum + thr * (diff ? fond(d) : sky(d));
        V n; Mat M;
        if (t == 2) { n = {0, 0, 1}; M = {TABLE, .8f, .02f, -1}; } else { n = normal(S, p); M = S.mats[m]; if (M.zone >= 0) M.alb = {.30f, .32f, .36f}; }
        float c = cl(-dot(n, d)), F = M.spec + (1 - M.spec) * powf(1 - c, 5.f) * (1 - M.rough * .7f);
        V a = norm({r() - .5f, r() - .5f, r() - .5f});
        if (k == 0 && depth > 2 && M.spec < .3f) {
            // Premier contact : reflet et diffusion calculés tous les deux, le grain disparaît
            V d1 = norm(d - n * (2 * dot(d, n)) + a * (M.rough * M.rough * .9f * r()));
            if (dot(d1, n) > 0) { V q = radiance(S, p + n * 3e-3f, d1, r, 2); sum = sum + q * F; }
            thr = thr * M.alb * (1 - F); o = p + n * 3e-3f; sum = sum + thr * direct(S, o, n, r); d = hemi(n, r); diff = true; continue;
        }
        if (r() < F) { d = norm(d - n * (2 * dot(d, n)) + a * (M.rough * M.rough * .9f * r())); if (dot(d, n) <= 0) return sum; if (M.spec > .3f) thr = thr * M.alb * 1.25f; diff = false; }
        else { thr = thr * M.alb; o = p + n * 3e-3f; sum = sum + thr * direct(S, o, n, r); d = hemi(n, r); diff = true; }
        o = p + n * 3e-3f;
    }
    return sum;
}
// Lumière d'une zone reçue en p
static float lamp(const Scene &S, int z, V p, V n, Rng &r) {
    V e = S.lamps[z](r(), r()); V l = e - p; float d2 = dot(l, l), dl = sqrtf(d2); l = l * (1 / dl);
    float c = dot(n, l); if (c <= 0) return 0;
    V q; int m; if (march(S, p + n * 4e-3f, l, dl - .03f, q, m) && S.mats[m].zone < 0) return 0;
    return S.power * c / (d2 + .004f);
}

int main(int ac, char **av) {
    std::string n = av[1]; int W = atoi(av[2]), H = atoi(av[3]), spp = atoi(av[4]);
    const float T = 6.2831853f; Scene S;
    if (n == "casque") {
        S = {casque, {{{.055f, .060f, .072f}, .35f, .06f, -1}, {{.075f, .080f, .095f}, .95f, .02f, -1}, {{.050f, .054f, .066f}, .42f, .05f, -1}, {{.028f, .030f, .038f}, .22f, .07f, -1}, {{.42f, .45f, .52f}, .30f, .75f, -1}, {{0, 0, 0}, .4f, .05f, 0}, {{0, 0, 0}, .4f, .05f, 1}}, {}, 1.30f, 0, -.13f, .040f, .5f};
        for (int s : {-1, 1}) S.lamps.push_back([=](float u, float v) { return V{s * .80f + .215f * cosf(T * u), -.60f + .255f * sinf(T * u), .40f + .01f * v}; });
    } else if (n == "souris") {
        S = {souris, {{{.046f, .049f, .060f}, .72f, .022f, -1}, {{.034f, .036f, .045f}, .85f, .03f, -1}, {{.060f, .064f, .079f}, .66f, .026f, -1}, {{.13f, .14f, .17f}, .28f, .09f, -1}, {{.50f, .53f, .60f}, .28f, .7f, -1}, {{0, 0, 0}, .4f, .05f, 1}, {{0, 0, 0}, .4f, .05f, 0}}, {}, 1.12f, 0, .03f, .030f, .75f};
        S.lamps.push_back([=](float u, float v) { if (v < .3f) return V{-.225f, .035f - .05f * floorf(u * 3), .60f}; float a = T * u; return V{-.005f + .07f * cosf(a), .55f + .20f * sinf(a), .26f}; });
        S.lamps.push_back([=](float u, float v) { (void)v; return V{-.005f + .09f * cosf(T * u), -.44f + .09f * sinf(T * u), .66f}; });
    } else if (n == "ergo" || n == "symetrique" || n == "pave" || n == "ajouree") {
        VAR = n == "ergo" ? 1 : n == "symetrique" ? 2 : n == "pave" ? 3 : 4; bool sym = VAR == 2 || VAR == 4;
        S = {souris_v, {{{.046f, .049f, .060f}, .72f, .022f, -1}, {{.034f, .036f, .045f}, .85f, .03f, -1}, {{.060f, .064f, .079f}, .66f, .026f, -1}, {{.13f, .14f, .17f}, .28f, .09f, -1}, {{.50f, .53f, .60f}, .28f, .7f, -1}, {{0, 0, 0}, .4f, .05f, 1}, {{0, 0, 0}, .4f, .05f, 0}, {{0, 0, 0}, .4f, .05f, 2}}, {}, 1.12f, VAR == 3 ? -.08f : 0, .03f, .030f, .75f};
        S.lamps.push_back([=](float u, float v) { (void)v; float a = T * u; return V{-.005f + .07f * cosf(a), .55f + .20f * sinf(a), .26f}; });
        S.lamps.push_back([=](float u, float v) { (void)v; return V{-.005f + .075f * cosf(T * u), -(sym ? .47f : .44f) + .075f * sinf(T * u), sym ? .52f : .66f}; });
        if (VAR == 3) S.lamps.push_back([=](float u, float v) { return V{-.63f + .24f * u, -.25f + .56f * v, .32f}; });
    } else if (n == "arceau" || n == "chat") {
        CHAT = n == "chat";
        S = {arceau, {{{.055f, .060f, .072f}, .50f, .05f, -1}, {{.070f, .075f, .090f}, .95f, .02f, -1}, {{.050f, .054f, .066f}, .42f, .05f, -1}, {{.085f, .092f, .115f}, .30f, .25f, -1}, {{.42f, .45f, .52f}, .30f, .75f, -1}, {{0, 0, 0}, .4f, .05f, 0}, {{0, 0, 0}, .4f, .05f, 1}, {{0, 0, 0}, .4f, .05f, 2}, {{0, 0, 0}, .4f, .05f, 3}}, {}, CHAT ? 1.36f : 1.30f, 0, CHAT ? -.06f : -.13f, .040f, .55f};
        for (int s : {-1, 1}) S.lamps.push_back([=](float u, float v) { return V{s * .80f + .262f * cosf(T * u), -.62f + .272f * sinf(T * u), .42f + .01f * v}; });
        if (CHAT) for (int s : {-1, 1}) S.lamps.push_back([=](float u, float v) { return V{s * (.55f + .10f * (u - .5f)), .87f + .10f * (v - .5f), .46f}; });
    } else if (n == "carte") {
        S = {carte, {{{.030f, .033f, .042f}, .55f, .04f, -1}, {{.050f, .054f, .066f}, .35f, .06f, -1}, {{.30f, .33f, .39f}, .42f, .55f, -1}, {{.022f, .024f, .030f}, .5f, .04f, -1}, {{.20f, .22f, .27f}, .35f, .4f, -1}, {{}, .4f, .05f, 0}, {{}, .4f, .05f, 1}, {{}, .4f, .05f, 2}, {{}, .4f, .05f, 3}, {{}, .4f, .05f, 4}, {{}, .4f, .05f, 5}}, {}, 1.08f, 0, 0, .012f, .5f};
        S.lamps = {[=](float u, float v) { (void)v; return V{-.50f, .13f + .72f * u, .39f}; }, [=](float u, float v) { (void)v; return V{-.06f + .235f * cosf(T * u), .45f + .235f * sinf(T * u), .39f}; }, [=](float u, float v) { (void)v; return V{-.57f + .88f * u, -.255f, .125f}; },
                   [=](float u, float v) { (void)v; return V{.775f, -.60f + .60f * u, .11f}; }, [=](float u, float v) { (void)v; return V{-.30f + .64f * u, .945f, .12f}; }, [=](float u, float v) { (void)v; return V{-.40f + .84f * u, -.93f, .12f}; }};
    } else if (n == "touche") {
        S = {touche, {{{.052f, .056f, .068f}, .55f, .045f, -1}}, {}, 1.0f, 0, 0, 0, .8f};
    } else {
        if (n == "chassis_tkl") KW = 18.95f;
        S = {chassis, {{{.046f, .050f, .062f}, .45f, .05f, -1}, {{.10f, .11f, .135f}, .40f, .35f, -1}, {{.030f, .032f, .040f}, .35f, .05f, -1}, {{.004f, .004f, .006f}, .10f, .05f, -1}, {{.42f, .45f, .52f}, .3f, .7f, -1}}, {}, 3.475f + .6f, 0, 0, 0, 1.0f};
    }
    float px = 2 * S.half / H; int Z = S.lamps.size();
    std::vector<float> B(W * H * 4), L(W * H * std::max(Z, 1));
#pragma omp parallel for schedule(dynamic, 2)
    for (int y = 0; y < H; y++) for (int x = 0; x < W; x++) {
        Rng r{(unsigned)(y * W + x) * 2654435761u + 12345u}; r(); r(); r();
        V c = {0, 0, 0}; float cov = 0, sh = 0, shn = 0; std::vector<float> l(Z);
        for (int s = 0; s < spp; s++) {
            // Pixel suréchantillonné par une grille décalée
            float jx = (s % 8 + r()) / 8, jy = (s / 8 % 8 + r()) / 8;
            V o = {S.cx + (x + jx - W * .5f) * px, S.cy - (y + jy - H * .5f) * px, S.top + .3f}, d = {0, 0, -1}, p; int m;
            int t = trace(S, o, d, p, m); V nn = t == 1 ? normal(S, p) : V{0, 0, 1}; bool em = t == 1 && S.mats[m].zone >= 0;
            if (t == 1) { cov++; V q = radiance(S, o, d, r, 4); float k = std::max(q.x, std::max(q.y, q.z)); if (k > 3) q = q * (3 / k); c = c + q; }
            else { V d2 = hemi({0, 0, 1}, r), q, o2 = p + V{0, 0, 2e-3f}; int mm; bool hit = march(S, o2, d2, 6, q, mm); float k = fond(d2).y, full = 0; for (auto &x : BOX) full += x.col.y * x.dir.z * 2 * (1 - x.cosw); shn += k + full; sh += (hit ? .02f : k) + direct(S, o2, {0, 0, 1}, r).y; }
            V al = t == 1 ? S.mats[m].alb : TABLE; float av3 = (al.x + al.y + al.z) / 3 + .02f;
            for (int z = 0; z < Z; z++) {
                if (s % 2) continue;
                if (em) { if (S.mats[m].zone == z) l[z] += 1.15f; else l[z] += .05f * lamp(S, z, p, nn, r); }
                else l[z] += av3 * 4 * lamp(S, z, p, nn, r);
            }
        }
        float a = cov / spp; float *b = &B[(y * W + x) * 4]; float shadow = shn > 0 ? cl(1 - sh / shn) : 0;
        if (cov > 0) { b[0] = c.x / cov; b[1] = c.y / cov; b[2] = c.z / cov; }
        b[3] = a; float A = a + (1 - a) * shadow * .85f; if (A > 1e-4f) for (int k = 0; k < 3; k++) b[k] *= a / A; b[3] = A;
        for (int z = 0; z < Z; z++) L[(y * W + x) * Z + z] = 2 * l[z] / spp;
    }
    std::string o = av[5]; FILE *f = fopen((o + "_base.raw").c_str(), "wb"); fwrite(B.data(), 4, B.size(), f); fclose(f);
    if (Z) { f = fopen((o + "_lum.raw").c_str(), "wb"); fwrite(L.data(), 4, L.size(), f); fclose(f); }
    printf("%s %dx%d zones %d\n", n.c_str(), W, H, Z);
}
