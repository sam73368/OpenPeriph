"""Casques d'OpenPeriph, modélisés et rendus avec Blender.
Usage : python casque.py <anneau|arceau|chat> <échantillons> <sortie> [échelle]"""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pieces import *

# ------------------------------------------------------------------- Écouteurs
CX, CY, CZ = 6.25, -4.0, 5.4
ANG = math.radians(46)      # tournés vers nous : on voit la coque et son coussinet
anneau = NOM == 'anneau'
for cote in (-1, 1):
    zone = 0 if cote < 0 else 1
    T = Matrix.Translation((cote * CX, CY, CZ)) @ Matrix.Rotation(cote * (math.pi / 2 - ANG), 4, 'Y') @ Matrix.Rotation(math.radians(-4 * cote), 4, 'Z')
    ex, sy = (2.35, 1.16) if anneau else (2.1, 1.10)
    # Coussinet : un boudin souple avec sa couture.
    prof = []
    for i in range(40):
        a = 2 * math.pi * i / 40
        c, s = math.cos(a), math.sin(a)
        prof.append((3.40 + 1.22 * math.copysign(abs(c) ** .70, c), -2.35 + 1.28 * math.copysign(abs(s) ** .8, s)))
    tour(prof, M['tissu' if anneau else 'cuir'], T, ex, sy)
    tour(rond(3.9, 4.42, -1.28, -1.02, .09), M['gomme'], T, ex, sy)
    # Coque : flanc bombé, gorge, façade.
    tour([(1.0, -1.0), (4.25, -1.0), (4.50, -.80), (4.60, -.45), (4.62, -.05), (4.55, .35), (4.36, .72), (4.10, .98), (3.84, 1.12), (3.76, 1.12), (3.72, 1.02), (1.0, 1.02)], M['coque'], T, ex, sy)
    if anneau:
        tour(rond(3.36, 3.70, .95, 1.16, .07), LAMPE[zone], T, ex, sy)
        tour(rond(3.08, 3.33, .95, 1.22, .05), M['acier'], T, ex, sy)
        tour([(.02, 1.20), (1.2, 1.20), (2.3, 1.16), (2.9, 1.05), (3.02, .98), (3.04, .80), (.02, .80)], M['laque'], T, ex, sy)
        # Emblème : deux chevrons emboîtés.
        for k, (a, b) in enumerate([(1.25, .22), (.62, .22)]):
            for s in (-1, 1):
                boite(b, a, .10, M['acier'], T @ Matrix.Translation((s * a * .30, 0, 1.22)) @ Matrix.Rotation(s * math.radians(35), 4, 'Z'), .03)
    else:
        tour(rond(3.30, 3.70, .92, 1.24, .10), M['metal'], T, ex, sy)
        tour(rond(3.00, 3.26, .92, 1.12, .06), LAMPE[zone], T, ex, sy)
        # Grille : plaque percée devant un fond noir.
        tour([(.02, .92), (2.96, .92), (2.96, .80), (.02, .80)], M['sombre'], T, ex, sy)
        tour(rond(2.62, 2.94, .90, 1.16, .07), M['coque'], T, ex, sy)
        for j in range(-8, 9):
            for i in range(-8, 9):
                x, y = (i + (j % 2) / 2) * .40, j * .346
                if math.hypot(x, y / sy) < 2.55:
                    tour(rond(.125, .215, 0, .10, .02, 2), M['acier'], T @ Matrix.Translation((x, y, .98)), 2, 1, 14)
        cyl(.85, .16, M['laque'], T @ Matrix.Translation((0, 0, 1.10))); tour(rond(.84, .97, 1.0, 1.24, .03), M['metal'], T, 2, 1)
    # Fourche : un demi-cercle de métal, deux pivots.
    R0 = 4.98
    pts = []
    for i in range(61):
        a = math.radians(-8 + 196 * i / 60); c, s = math.cos(a), math.sin(a)
        k = (abs(c) ** ex + abs(s) ** ex) ** (-1 / ex)
        pts.append((R0 * k * c, R0 * k * s * sy, -.25))
    # Large et en plastique : ce sont ces deux bras qui portent l'écouteur.
    large = 1.02 if anneau else .80
    balaie(pts, lambda t: rect(-.24, .24, large - (large - .52) * abs(2 * t - 1) ** 2.2, .16), M['coque'], T)
    if not anneau:
        balaie([(x * 1.052, y * 1.052, z) for x, y, z in pts[6:-6]], lambda t: rect(-.05, .05, .34 - .14 * abs(2 * t - 1) ** 2, .04), M['acier'], T)
    for s in (-1, 1):
        cyl(.40, .22, M['acier'], T @ Matrix.Translation((s * (R0 + .20), 0, -.25)) @ Matrix.Rotation(math.pi / 2, 4, 'Y'))
    if cote < 0:   # molette de volume et touche du micro
        for q, (a, w) in enumerate([(-132, .55), (-152, .30)]):
            a = math.radians(a)
            cyl(.52 if q == 0 else .30, .5 if q == 0 else .3, M['gomme'], T @ Matrix.Translation((4.42 * math.cos(a), 4.42 * sy * math.sin(a), .05)) @ Matrix.Rotation(a, 4, 'Z') @ Matrix.Rotation(math.pi / 2, 4, 'Y'), 22, .04)

# --------------------------------------------------------------------- Arceau
TOP = CY + 4.98 * 1.13
BX, BY, H = 6.25, TOP + .7, 6.5
def arc(dx=0.0, dy=0.0, a0=0.0, a1=180.0, n=90):
    return [((BX + dx) * math.copysign(abs(math.cos(a)) ** .86, math.cos(a)), BY + (H + dy) * abs(math.sin(a)) ** .92, CZ - .25) for a in (math.radians(a0 + (a1 - a0) * i / n) for i in range(n + 1))]
for s in (-1, 1):
    # Tige réglable, gravée de crans, puis le fourreau de l'arceau.
    boite(.34, 2.6, 1.7, M['metal'], Matrix.Translation((s * BX, TOP + .75, CZ - .25)), .08)
    boite(.80, 2.4, 2.9, M['coque'], Matrix.Translation((s * BX, BY + 1.0, CZ - .25)), .16)
    boite(.10, 1.2, .9, M['acier'], Matrix.Translation((s * (BX + .40), BY + 1.0, CZ - .25)), .03)
if anneau:
    balaie(arc(), lambda t: rect(-.20, .24, 1.62, .18), M['coque'])
    balaie(arc(.20, .20, 14, 166), lambda t: rect(-.02, .10, 1.05, .05), M['laque'])
    # Bandeau souple tendu sous l'arceau : c'est lui qui repose sur la tête.
    b = [(5.75 * math.cos(a), BY + 1.2 + 4.05 * math.sin(a) ** .9, CZ - .25) for a in (math.radians(4 + 172 * i / 80) for i in range(81))]
    balaie(b, lambda t: rect(-.20, .20, .95 + .75 * math.sin(math.pi * t) ** .5, .14), M['tissu'])
    for s in (-1, 1): boite(.5, .5, 1.5, M['gomme'], Matrix.Translation((s * 5.80, BY + 1.5, CZ - .25)), .1)
else:
    # Un seul gros boudin de cuir : plat dessus, généreux dessous, trois coutures.
    def coussin(t):
        fin = min(1, min(t, 1 - t) * 11) ** .5
        creux = sum(math.exp(-((t - q) / .006) ** 2) for q in (.26, .5, .74))
        return rect(-(.34 + .72 * fin) + .16 * creux, .34 - .05 * creux, 1.45 + .32 * fin - .06 * creux, .30)
    balaie(arc(0, 0, 9, 171, 420), coussin, M['cuir'])
    for z in (-1.42, 1.42):   # surpiqûres
        p = arc(.35, .35, 14, 166, 170)
        for i in range(0, 170, 2):
            tube([(*p[i][:2], p[i][2] + z), (*p[i + 1][:2], p[i + 1][2] + z), (*p[i + 1][:2], p[i + 1][2] + z)], .035, M['fil'])
if NOM == 'chat':
    # Oreilles : triangle arrondi, cadre brillant et cœur lumineux.
    for s in (-1, 1):
        a = math.radians(90 - s * 38)
        q = Vector((BX * math.copysign(abs(math.cos(a)) ** .86, math.cos(a)), BY + H * math.sin(a) ** .92, CZ - .25))
        def tri(k, z0, z1, m):
            n = 72; v = []
            for z, kk in ((z0, k), (z0 + (z1 - z0) * .75, k), (z1, k - .10)):
                for i in range(n):
                    a = 2 * math.pi * i / n
                    # Triangle arrondi : lissage par maximum souple de trois demi-plans
                    d = [math.cos(a - math.radians(w)) / l for w, l in ((-90, 1.15), (32, 1.02), (148, 1.02))]
                    r = kk / (sum(max(x, 0) ** 9 for x in d) ** (1 / 9))
                    v.append((r * math.cos(a), r * math.sin(a), z))
            f = [(j * n + i, j * n + (i + 1) % n, (j + 1) * n + (i + 1) % n, (j + 1) * n + i) for j in range(2) for i in range(n)] + [tuple(range(n))[::-1], tuple(range(2 * n, 3 * n))]
            return f, v
        Te = Matrix.Translation(q) @ Matrix.Rotation(-s * math.radians(24), 4, 'Z') @ Matrix.Translation((0, 1.25, 0))
        for k, z0, z1, m in ((1.32, -.62, .62, M['coque']), (.98, .50, .70, M['acier']), (.88, .55, .74, LAMPE[2 if s < 0 else 3])):
            f, v = tri(k, z0, z1, m); objet(v, f, m, Te, 50)

# ----------------------------------------------------------------------- Micro
T = Matrix.Translation((-CX, CY, CZ))
g = [(-.5, -4.9, .6), (-.2, -5.8, 1.2), (1.4, -6.35, 2.0), (3.4, -6.1, 2.4), (5.2, -5.6, 2.5)]
tube(g, .16, M['gomme'], T)
cyl(.42, .9, M['coque'], T @ Matrix.Translation((-.5, -4.75, .5)) @ Matrix.Rotation(math.pi / 2, 4, 'X'))
P = T @ Matrix.Translation((5.9, -5.42, 2.5)) @ Matrix.Rotation(math.radians(14), 4, 'Z') @ Matrix.Rotation(math.pi / 2, 4, 'Y')
tour([(.02, -.85), (.30, -.84), (.44, -.70), (.50, -.40), (.50, .40), (.44, .70), (.30, .84), (.02, .85)], M['tissu'], P, 2.6, .72, 48)
tour(rond(.36, .54, -.92, -.62, .04), M['acier'], P, 2.6, .74, 48)

def cam(co, cd):
    D, t = 80.0, math.radians(-10)      # vue d'un peu plus haut que le casque
    c = Vector((0, -.55 if NOM != 'chat' else 0, 3.6))
    co.location = c + Vector((0, -D * math.sin(t), D * math.cos(t))); co.rotation_euler = (t, 0, 0)
    cd.sensor_fit = 'VERTICAL'; cd.angle_y = 2 * math.atan((11.2 if NOM != 'chat' else 11.8) / D); cd.clip_end = 500
rendu(sc, OUT, 24, 24, int(700 * ECH), int(700 * ECH), SPP, [FORCES[0], FORCES[1]], 2 if NOM == 'chat' else 1, cam, 0.0, 1.5)
