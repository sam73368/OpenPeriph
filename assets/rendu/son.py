"""Micro, enceintes et barre de son d'OpenPeriph, modélisés et rendus avec Blender. Formes inventées, sans marque.
Usage : python son.py <micro|enceintes|barre> <échantillons> <sortie> [échelle]"""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pieces import *

def grille(r, y0, y1, m, n=64, e=.055):
    """Tube de fil tressé : on voit la lumière à travers."""
    k = max(2, int((y1 - y0) / (2 * math.pi * r / n) * .95)); v = []; f = []
    for j in range(k + 1):
        for i in range(n):
            a = 2 * math.pi * (i + (j % 2) / 2) / n; v.append((r * math.cos(a), y0 + (y1 - y0) * j / k, r * math.sin(a)))
    for j in range(k):
        for i in range(n):
            a, b = j * n + i, j * n + (i + 1) % n; c, d = a + n, b + n
            # Losanges : chaque rangée se décale d'une demi-maille.
            f += [(a, b, c), (b, d, c)] if j % 2 else [(a, b, d), (a, d, c)]
    ob = objet(v, f, m); w = ob.modifiers.new('w', 'WIREFRAME'); w.thickness = e; w.use_even_offset = False
    return ob

def tour_y(profil, m, n=96, z=0.0, x=0.0):
    """Révolution autour de l'axe vertical : profil [(rayon, hauteur)]."""
    return tour(profil, m, Matrix.Translation((x, 0, z)) @ Matrix.Rotation(-math.pi / 2, 4, 'X') @ Matrix.Scale(-1, 4, Vector((0, 1, 0))), 2, 1, n)

def planche(w, h, d, r, m, T, b=.10, seg=10):
    """Boîte aux coins ronds, face vers nous."""
    pts = []
    for cx, cy, a0 in [(w / 2 - r, h / 2 - r, 0), (-w / 2 + r, h / 2 - r, 90), (-w / 2 + r, -h / 2 + r, 180), (w / 2 - r, -h / 2 + r, 270)]:
        for i in range(seg + 1):
            a = math.radians(a0 + 90 * i / seg); pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    n = len(pts); v = [(x, y, z) for z in (-d / 2, d / 2) for x, y in pts]
    f = [(i, (i + 1) % n, n + (i + 1) % n, n + i) for i in range(n)] + [tuple(range(n))[::-1], tuple(range(n, 2 * n))]
    return biseau(objet(v, f, m, T), b, 4, 50)

if NOM == 'micro':
    Z = 4.2
    # Pied rond et lourd, tige, puis la suspension.
    tour_y([(.01, -9.1), (3.3, -9.1), (3.5, -8.95), (3.5, -8.70), (3.25, -8.45), (1.0, -8.15), (.55, -7.9), (.01, -7.9)], M['coque'], z=Z)
    tour_y([(3.05, -8.62), (3.42, -8.66), (3.44, -8.60), (3.05, -8.52)], M['acier'], z=Z)
    tour_y([(.01, -8.1), (.42, -8.1), (.42, -5.6), (.01, -5.6)], M['acier'], z=Z)
    boite(1.5, .9, 1.5, M['coque'], Matrix.Translation((0, -5.6, Z)), .18)
    # Berceau en U autour du corps.
    u = [(3.05 * math.cos(math.radians(a)), -1.9 + 3.35 * math.sin(math.radians(a)), Z) for a in range(180, 361, 4)]
    u = [(-3.05, 1.0, Z), (-3.05, -.6, Z)] + u + [(3.05, -.6, Z), (3.05, 1.0, Z)]
    balaie(u, lambda t: rect(-.20, .20, .62, .16), M['coque'])
    for s in (-1, 1):
        cyl(.55, .5, M['acier'], Matrix.Translation((s * 3.25, .75, Z)) @ Matrix.Rotation(math.pi / 2, 4, 'Y'))
        cyl(.30, .9, M['metal'], Matrix.Translation((s * 2.75, .75, Z)) @ Matrix.Rotation(math.pi / 2, 4, 'Y'))
    # Corps : trois étages de lumière derrière la grille.
    for i, (a, b) in enumerate([(3.35, 5.75), (.65, 3.05), (-2.05, .35)]):
        tour_y([(.01, a), (1.72, a), (1.72, b), (.01, b)], LAMPE[i], z=Z)
        tour_y([(.01, a - .32), (1.95, a - .32), (1.95, a - .02), (.01, a - .02)], M['sombre'], z=Z)
    grille(2.12, -2.2, 5.9, M['acier'])
    tour_y([(1.0, 5.85), (2.24, 5.85), (2.30, 6.05), (2.24, 6.5), (1.9, 6.95), (1.1, 7.22), (.01, 7.28), (.01, 5.85)], M['coque'], z=Z)
    tour_y([(.01, 7.26), (.95, 7.24), (.90, 7.36), (.01, 7.40)], M['laque'], z=Z)
    tour_y([(1.9, .42), (2.22, .42), (2.22, .60), (1.9, .60)], M['coque'], z=Z); tour_y([(1.9, 3.12), (2.22, 3.12), (2.22, 3.28), (1.9, 3.28)], M['coque'], z=Z)
    tour_y([(.01, -4.35), (1.7, -4.35), (2.10, -4.15), (2.28, -3.8), (2.30, -2.4), (2.24, -2.15), (1.0, -2.15), (.01, -2.15)], M['coque'], z=Z)
    tour_y([(1.9, -3.05), (2.34, -3.05), (2.34, -2.85), (1.9, -2.85)], M['metal'], z=Z)
    # Molette de gain sous le corps.
    tour_y([(.01, -5.0), (1.15, -5.0), (1.25, -4.9), (1.25, -4.45), (.01, -4.45)], M['gomme'], z=Z)
    W, HT, PX, PY, PASS = 12, 18.4, 560, 860, 3
elif NOM == 'enceintes':
    for s in (-1, 1):
        X, Z = s * 5.6, 2.2
        T = Matrix.Translation((X, .55, Z)) @ Matrix.Rotation(math.radians(-7 * s), 4, 'Y')
        P = lambda x, y, z: T @ Matrix.Translation((x, y, z))
        planche(5.8, 10.6, 3.4, 1.05, M['coque'], T, .22)
        planche(5.15, 9.95, .22, .85, M['laque'], P(0, 0, 1.72), .07)
        # Haut-parleur des graves : cuvette, suspension en caoutchouc, membrane, cache.
        G = P(0, -1.75, 1.84)
        tour(rond(2.10, 2.42, -.05, .16, .07), M['metal'], G, 2, 1)
        tour([(1.62, -.02), (1.72, .13), (1.88, .19), (2.04, .13), (2.12, -.02), (2.04, -.10), (1.7, -.10)], M['gomme'], G, 2, 1)
        tour([(.62, -.72), (1.0, -.52), (1.64, .02), (1.64, -.06), (.62, -.85)], M['cuir'], G, 2, 1)
        tour([(.01, -.40), (.30, -.42), (.55, -.52), (.72, -.74), (.01, -.80)], M['acier'], G, 2, 1)
        # Aigus : dôme derrière un petit pavillon.
        A = P(0, 2.75, 1.84)
        tour([(.62, -.35), (.9, -.10), (1.32, .10), (1.42, .10), (1.42, -.02), (.62, -.45)], M['coque'], A, 2, 1)
        tour([(.01, -.02), (.25, -.05), (.45, -.14), (.60, -.32), (.01, -.36)], M['metal'], A, 2, 1)
        tour(rond(1.40, 1.52, 0, .13, .04), M['acier'], A, 2, 1)
        boite(.9, .10, .05, M['acier'], P(0, 4.45, 1.86), .02)
        # Pied lumineux.
        planche(4.7, .50, 2.9, .22, LAMPE[0 if s < 0 else 2], Matrix.Translation((X, -5.10, Z - .1)), .10)
        planche(5.3, .62, 3.2, .28, M['coque'], Matrix.Translation((X, -5.72, Z - .1)), .10)
        # Lueur arrière : un cadre lumineux caché derrière le caisson, qui éclaire la table.
        for x, y, w, h in [(-2.98, 0, .16, 8.2), (2.98, 0, .16, 8.2), (0, 5.42, 3.6, .16)]:
            boite(w, h, .5, LAMPE[1 if s < 0 else 3], Matrix.Translation((X + x, .55 + y, 1.0)), .04)
    W, HT, PX, PY, PASS = 21, 15.2, 1080, 782, 4
else:
    planche(21, 2.5, 2.6, .75, M['coque'], Matrix.Translation((0, 0, 1.9)), .20)
    planche(20.2, 1.72, .30, .60, M['tissu'], Matrix.Translation((0, .08, 3.12)), .12)
    for x in (-10.05, 10.05): boite(.10, 1.5, .3, M['metal'], Matrix.Translation((x, .08, 3.12)), .03)
    for i in range(4): cyl(.13, .08, M['acier'], Matrix.Translation((-.9 + i * .6, .98, 3.24)), 20, .02)
    planche(19.4, .30, 1.6, .14, M['metal'], Matrix.Translation((0, -1.36, 1.5)), .06)
    W, HT, PX, PY, PASS = 24, 5.6, 1200, 280, 0

def cam(co, cd):
    D = 70.0; t = math.radians(-5)
    y = -.9 if NOM == 'micro' else -.3 if NOM == 'enceintes' else 0
    co.location = (0, y - D * math.sin(t), D * math.cos(t)); co.rotation_euler = (t, 0, 0)
    cd.sensor_fit = 'VERTICAL'; cd.angle_y = 2 * math.atan(HT / 2 / (D - 2)); cd.clip_end = 500
# Trois zones par image, une par canal.
zones = [FORCES[0], FORCES[1]][: (PASS + 2) // 3]
rendu(sc, OUT, W, HT, round(PX * ECH), round(PY * ECH), SPP, zones, len(zones), cam=cam)
