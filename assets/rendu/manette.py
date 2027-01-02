"""Manette d'OpenPeriph, modélisée et rendue avec Blender. Forme inventée, sans marque ni symbole.
Usage : python manette.py manette <échantillons> <sortie> [échelle]"""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pieces import *
import numpy as np
from scipy.ndimage import distance_transform_edt as edt, gaussian_filter as flou
from scipy.interpolate import splprep, splev
from matplotlib.path import Path
P = lambda x, y, z: Matrix.Translation((x, y, z))

# Contour, moitié droite, du haut vers le bas.
D = [(0, 3.75), (2.6, 3.85), (4.3, 4.25), (6.0, 4.15), (7.15, 3.1), (7.85, 1.2), (8.35, -1.2), (8.7, -3.6), (8.45, -5.6), (7.55, -6.45), (6.35, -6.0), (5.4, -4.6), (4.6, -3.25), (3.3, -2.65), (1.4, -2.6)]
C = D + [(0, -2.6)] + [(-x, y) for x, y in D[::-1][:-1]]
tck, _ = splprep(np.array(C + [C[0]]).T, s=.05, per=True)
tour2 = np.array(splev(np.linspace(0, 1, 900), tck)).T
e = .03; X = np.arange(-9.3, 9.3, e); Y = np.arange(-7.2, 5.1, e)
G = np.stack(np.meshgrid(X, Y), -1)
dedans = Path(tour2).contains_points(G.reshape(-1, 2)).reshape(G.shape[:2])
d = edt(dedans) * e
# Dos bombé : arête ronde de 1,6 cm, poignées plus hautes que le centre.
R = 1.7; h = np.where(d < R, np.sqrt(np.maximum(0, 1 - (1 - d / R) ** 2)), 1)
xx, yy = G[..., 0], G[..., 1]
grip = np.exp(-((np.abs(xx) - 6.6) / 2.2) ** 2 - ((yy + 1.2) / 4.0) ** 2)
z = h * (2.0 + .75 * grip)
z = np.where(dedans, flou(np.where(dedans, z, 0), 1.2), 0)
# Sillon entre la façade et les poignées.
def limite(y):
    t = np.clip((y + 1.2) / 2.6, 0, 1); return 4.42 - .72 * t * t * (3 - 2 * t)
def sillon(x, y): return np.abs(np.abs(x) - limite(y))
facade = np.abs(xx) < limite(yy)
z -= .10 * np.exp(-(sillon(xx, yy) / .07) ** 2) * (d > .25)

def nappe(masque, m, dz=0.0):
    idx = -np.ones(masque.shape, int); idx[masque] = np.arange(masque.sum())
    v = [(x, y, q + dz) for x, y, q in zip(xx[masque], yy[masque], z[masque])]
    a, b, c, k = idx[:-1, :-1], idx[:-1, 1:], idx[1:, 1:], idx[1:, :-1]
    ok = (a >= 0) & (b >= 0) & (c >= 0) & (k >= 0)
    return objet(v, np.stack([a[ok], b[ok], c[ok], k[ok]], -1).tolist(), m, lisse=80)
gris = mat('poignee', .17, .42); noir = mat('facade', .016, .38)
plein = dedans & (d > .02)
g = np.zeros_like(facade); g[:-1, :-1] = True
bord = facade | (sillon(xx, yy) < e * 1.5)
nappe(plein & bord, noir); nappe(plein & ~facade, gris)
haut = lambda x, y: float(z[np.abs(Y - y).argmin(), np.abs(X - x).argmin()])

# Gâchettes et boutons du dessus, vus par la tranche.
for s in (-1, 1):
    boite(2.7, 1.7, 1.2, M['coque'], P(s * 5.2, 4.05, .75) @ Matrix.Rotation(-s * .13, 4, 'Z'), .55)
    boite(2.95, 1.0, 1.0, M['laque'], P(s * 5.15, 3.78, 1.15) @ Matrix.Rotation(-s * .13, 4, 'Z'), .36)
# Pavé tactile et barre lumineuse de chaque côté.
zc = haut(0, 2) + .05
def trapeze(w0, w1, y0, y1, k=.35, n=8):
    """Rectangle arrondi, plus large en haut."""
    pts = []
    for cx, cy, a0, w in [(1, y1 - k, 0, w1), (-1, y1 - k, 90, w1), (-1, y0 + k, 180, w0), (1, y0 + k, 270, w0)]:
        for i in range(n + 1):
            a = math.radians(a0 + 90 * i / n); pts.append((cx * (w - k) + k * math.cos(a), cy + k * math.sin(a)))
    return pts
def plaque(pts, z0, z1, m, b=.06):
    n = len(pts); v = [(x, y, q) for q in (z0, z1) for x, y in pts]
    return biseau(objet(v, [(i, (i + 1) % n, n + (i + 1) % n, n + i) for i in range(n)] + [tuple(range(n))[::-1], tuple(range(n, 2 * n))], m), b, 3, 40)
plaque(trapeze(2.70, 3.06, .55, 3.50), zc - .6, zc - .01, LAMPE[0], .03)
plaque(trapeze(2.48, 2.84, .46, 3.62), zc - .6, zc + .02, M['sombre'], .03)
plaque(trapeze(2.40, 2.76, .52, 3.55), zc - .6, zc + .06, mat('pave', .030, .30), .05)
# Grille du haut-parleur et voyants.
for i in range(5): cyl(.055, .06, mat(f'v{i}', .11, .5), P(-.64 + i * .32, .24, haut(0, .24) + .0), 16, .01)
for j, n in enumerate((6, 7, 6)):
    for i in range(n): cyl(.045, .05, M['sombre'], P((i - (n - 1) / 2) * .2, -.50 - j * .18, haut(0, -.6) + .01), 12, .0)
cyl(.34, .16, M['laque'], P(0, -1.38, haut(0, -1.38) + .03), 64, .05)
boite(.55, .17, .12, M['laque'], P(0, -1.98, haut(0, -1.98) + .03), .05)
# Create et Options.
for s in (-1, 1): boite(.20, .52, .2, M['coque'], P(s * 3.38, 3.02, haut(s * 3.38, 3.02) + .05) @ Matrix.Rotation(-s * .18, 4, 'Z'), .09)
# Croix directionnelle : quatre touches.
cx, cy = -5.35, 1.45; zb = haut(cx, cy)
for k in range(4):
    T = P(cx, cy, zb + .05) @ Matrix.Rotation(k * math.pi / 2, 4, 'Z')
    plaque2 = [(-.33, .98), (-.33, .47), (0, .16), (.33, .47), (.33, .98)]
    v = [(x, y, q) for q in (-.3, .17) for x, y in plaque2]; n = 5
    biseau(objet(v, [((i + 1) % n, i, n + i, n + (i + 1) % n) for i in range(n)] + [tuple(range(n)), tuple(range(n, 2 * n))[::-1]], M['coque'], T), .09, 4, 30)
# Quatre boutons ronds.
cx = 5.35; zb = haut(cx, cy)
for x, y in ((0, 1.02), (1.02, 0), (0, -1.02), (-1.02, 0)):
    q = haut(cx + x, cy + y)
    tour(rond(.50, .60, -.2, .03, .02), M['sombre'], P(cx + x, cy + y, q), 2, 1)
    tour([(.01, .20), (.30, .19), (.42, .15), (.49, .05), (.49, -.3), (.01, -.3)], M['laque'], P(cx + x, cy + y, q), 2, 1)
# Sticks : puits, tige, capuchon creux.
for s in (-1, 1):
    x, y = s * 2.72, -1.05; q = haut(x, y)
    tour(rond(1.10, 1.42, -.25, .10, .05), M['laque'], P(x, y, q), 2, 1)
    tour([(.01, -.02), (1.12, -.02), (1.12, -.4), (.01, -.4)], M['sombre'], P(x, y, q), 2, 1)
    tour([(.01, .78), (.55, .80), (.74, .88), (.84, .98), (.95, 1.0), (1.02, .93), (1.03, .80), (.95, .68), (.5, .5), (.01, .5)], M['gomme'], P(x, y, q), 2, 1)
    for k in range(40):
        a = 2 * math.pi * k / 40; boite(.05, .05, .2, M['gomme'], P(x + 1.02 * math.cos(a), y + 1.02 * math.sin(a), q + .86), .0)
W, HT, PX, PY = 19.6, 13.6, 1120, 777
def cam(co, cd):
    L = 80.0; t = math.radians(3)
    co.location = (0, -.95 - L * math.sin(t), L * math.cos(t)); co.rotation_euler = (t, 0, 0)
    cd.sensor_fit = 'VERTICAL'; cd.angle_y = 2 * math.atan(HT / 2 / (L - 2)); cd.clip_end = 500
rendu(sc, OUT, W, HT, round(PX * ECH), round(PY * ECH), SPP, [FORCES[0]], 1, cam=cam)
