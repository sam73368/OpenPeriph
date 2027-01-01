"""Carte graphique d'OpenPeriph, modélisée et rendue avec Blender. Forme inventée, sans marque.
Usage : python graphique.py graphique <échantillons> <sortie> [échelle]"""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pieces import *
LAMPE.append(mat('lampe4', .30, .32, 0, .3, zone=4))
OR = mat('or', .5, .3, 1)
next(n for n in OR.node_tree.nodes if n.type == 'BSDF_PRINCIPLED').inputs['Base Color'].default_value = (.75, .48, .14, 1)
P = lambda x, y, z: Matrix.Translation((x, y, z))

def plaque(pts, z0, z1, m, trous=(), b=.12):
    """Contour plein, percé de trous ronds [(x, y, rayon)]."""
    n = len(pts); v = [(x, y, z) for z in (z0, z1) for x, y in pts]
    ob = objet(v, [(i, (i + 1) % n, n + (i + 1) % n, n + i) for i in range(n)] + [tuple(range(n))[::-1], tuple(range(n, 2 * n))], m)
    for x, y, r in trous:
        c = cyl(r, 20, m, P(x, y, 0), 96, 0); c.hide_render = True; c.hide_viewport = True; c.modifiers.clear()
        k = ob.modifiers.new('t', 'BOOLEAN'); k.operation = 'DIFFERENCE'; k.object = c; k.solver = 'EXACT'
    return biseau(ob, b, 3, 40)

VENTS = [(-8.75, -.15), (0, -.15), (8.75, -.15)]; R = 4.12
# Circuit imprimé, contacts dorés et équerre.
boite(25.6, 9.6, .16, M['sombre'], P(-.3, -.5, .55), .03)
boite(8.6, .9, .16, M['sombre'], P(-6.2, -5.65, .55), .02)
for i in range(36):
    if i != 9: boite(.15, .62, .05, OR, P(-10.25 + i * .232, -5.72, .66), .01)
boite(.16, 11.6, 3.9, M['metal'], P(-13.75, -.1, 2.0), .05)
boite(.9, .9, .16, M['metal'], P(-13.9, 6.0, 3.85), .05)
# Ailettes du radiateur, visibles entre les pales et sur les bords.
for i in range(74): boite(.07, 9.9, 2.0, M['acier'], P(-12.9 + i * .352, -.1, 1.75), .0)
for y in (-2.6, -.9, .9, 2.6): cyl(.30, 25.4, M['metal'], P(0, y, 1.1) @ Matrix.Rotation(math.pi / 2, 4, 'Y'), 24, .0)
# Capot : angles coupés, trois ouvertures.
w, h = 13.35, 5.25
capot = [(-w, -h + 1.0), (-w + .9, -h), (-5.3, -h), (-4.5, -h + .5), (4.5, -h + .5), (5.3, -h), (w - 1.3, -h), (w, -h + 1.4), (w, h - .9), (w - .9, h), (5.3, h), (4.5, h - .45), (-4.5, h - .45), (-5.3, h), (-w + 1.3, h), (-w, h - 1.4)]
plaque(capot, 2.55, 3.75, M['coque'], [(x, y, R) for x, y in VENTS], .14)
# Renforts en relief qui relient les ouvertures.
for s in (-1, 1):
    for q, z in ((-1, 3), (1, 4)):
        x = s * 4.38
        if q != s: continue
        for t in (-1, 1):
            plaque([(x - 1.3, t * 4.35), (x - .35, t * 2.1), (x + .35, t * 2.1), (x + 1.3, t * 4.35)][::t], 3.70, 3.96, M['laque'], (), .06)
            boite(.17, 1.75, .14, LAMPE[z], P(x, t * 3.15, 3.99), .05)
for x, y in VENTS:
    T = P(x, y, 3.72)
    tour(rond(R - .02, R + .20, -.5, .16, .07), M['laque'], T, 2, 1)
    # Onze pales cintrées, prises dans un anneau.
    for k in range(11):
        v = []; f = []; n = 12
        for i in range(n + 1):
            r = 1.25 + (R - .30 - 1.25) * i / n; a0 = 2 * math.pi * k / 11 + .42 * (i / n) ** 1.3; l = .42 + .06 * i / n
            for j in range(7):
                a = a0 + l * (j / 6 - .5); u = (j / 6 - .5)
                v.append((r * math.cos(a), r * math.sin(a), -.45 + .62 * u - .5 * u * u))
        for i in range(n):
            for j in range(6): q = i * 7 + j; f.append((q, q + 7, q + 8, q + 1))
        ob = objet(v, f, M['coque'], T); so = ob.modifiers.new('s', 'SOLIDIFY'); so.thickness = .07
    tour(rond(R - .38, R - .24, -.75, -.25, .05), M['coque'], T, 2, 1)
    tour([(.01, -.02), (.95, -.03), (1.22, -.12), (1.34, -.32), (1.34, -.9), (.01, -.9)], M['coque'], T, 2, 1)
    tour(rond(.98, 1.06, -.06, .0, .02), M['metal'], T, 2, 1); tour([(.01, .0), (.80, -.01), (.80, -.06), (.01, -.06)], M['laque'], T, 2, 1)
# Tranche du dessus : trois segments lumineux.
for i, x in enumerate((-8.9, 0, 8.9)):
    l = 7.4 if i != 1 else 8.4; y = h + .30 if i != 1 else h - .15
    boite(l + .5, .62, .9, M['laque'], P(x, y, 3.0), .10)
    boite(l, .20, .30, LAMPE[i], P(x, y + .06, 3.45), .06)
# Prise d'alimentation et vis.
boite(2.5, .8, 1.0, M['sombre'], P(10.9, h + .72, 1.5), .06)
for x, y in [(-12.75, 3.6), (-12.75, -3.9), (12.75, 3.9), (12.75, -3.6), (-4.38, 0), (4.38, 0)]: cyl(.17, .12, M['acier'], P(x, y, 3.79), 20, .03)
W, HT, PX, PY = 30.5, 14.2, 1160, 540
def cam(co, cd):
    D = 70.0; t = math.radians(-4)
    co.location = (0, .15 - D * math.sin(t), D * math.cos(t)); co.rotation_euler = (t, 0, 0)
    cd.sensor_fit = 'VERTICAL'; cd.angle_y = 2 * math.atan(HT / 2 / (D - 2)); cd.clip_end = 500
rendu(sc, OUT, W, HT, round(PX * ECH), round(PY * ECH), SPP, [FORCES[0], FORCES[1]], 2, cam=cam)
