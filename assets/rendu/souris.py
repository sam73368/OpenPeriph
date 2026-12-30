"""Souris d'OpenPeriph, modélisées et rendues avec Blender (pip install bpy numpy scipy pillow).
Usage : python souris.py <ailee|ergo|symetrique|pave|ajouree> <échantillons> <sortie> [échelle]
Des formes originales : aucune copie d'un produit, aucun logo de marque."""
import sys, math
import numpy as np
from PIL import Image, ImageDraw
from scipy.ndimage import distance_transform_edt as edt, gaussian_filter as blur
from scipy.interpolate import splprep, splev, PchipInterpolator as pchip
import bpy

NOM, SPP, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
ECH = float(sys.argv[4]) if len(sys.argv) > 4 else 1.0
R = 9.0  # points par millimètre
W, H = 112.0, 140.0
nx, ny = int(W * R), int(H * R)
X, Y = np.meshgrid((np.arange(nx) + .5) / R - W / 2, H / 2 - (np.arange(ny) + .5) / R)

def courbe(pts, n=600):
    p = np.array(pts + [pts[0]], float)
    t, _ = splprep(p.T, s=0, per=1)
    return list(zip(*splev(np.linspace(0, 1, n), t)))

def masque(poly):
    s = 3
    im = Image.new('L', (nx * s, ny * s))
    ImageDraw.Draw(im).polygon([((x + W / 2) * R * s, (H / 2 - y) * R * s) for x, y in poly], fill=255)
    return np.asarray(im.resize((nx, ny), Image.BOX)) > 127

def boite(cx, cy, w, h, r, a=0.0):
    c, s = math.cos(math.radians(a)), math.sin(math.radians(a))
    x, y = (X - cx) * c + (Y - cy) * s, -(X - cx) * s + (Y - cy) * c
    qx, qy = np.abs(x) - w / 2 + r, np.abs(y) - h / 2 + r
    return np.hypot(np.maximum(qx, 0), np.maximum(qy, 0)) + np.minimum(np.maximum(qx, qy), 0) - r

def dist(m):
    return (edt(m) - edt(~m)) / R

def lisse(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)

def miroir(pts):
    return pts + [(-x, y) for x, y in reversed(pts) if abs(x) > .01]

# ------------------------------------------------------------------ Matières
MAT = dict(  # couleur, rugosité, métal, vernis
    mat=(.024, .40, 0, .0), coque=(.032, .36, 0, .0), laque=(.006, .10, 0, 1.), gomme=(.017, .66, 0, 0), metal=(.42, .24, 1, 0), sombre=(.004, .6, 0, 0),
    bouton=(.045, .30, 0, .1), lampe=(.30, .32, 0, .3), gris=(.12, .38, 0, 0), acier=(.20, .30, 1, 0))
coul = np.zeros((ny, nx)); rug = np.ones((ny, nx)) * .5; met = np.zeros((ny, nx)); vern = np.zeros((ny, nx)); lum = np.zeros((ny, nx, 3))
Z = np.full((ny, nx), -1.0)

def peint(m, mat, k=1.0):
    c, r, me, v = MAT[mat]
    coul[m] = c * k; rug[m] = r; met[m] = me; vern[m] = v

def panneaux(z, corps, regions, fente=.55, prof=2.6, arrondi=1.0):
    """regions : [(masque, matière, relief)]. Chaque panneau est séparé des autres par une vraie fente."""
    lab = np.full((ny, nx), -1)
    for i, (m, _, _) in enumerate(regions):
        lab[m & corps] = i
    b = np.zeros((ny, nx), bool)
    b[:-1] |= (lab[:-1] != lab[1:]) & corps[:-1] & corps[1:]
    b[:, :-1] |= (lab[:, :-1] != lab[:, 1:]) & corps[:, :-1] & corps[:, 1:]
    d = edt(~b) / R
    for i, (_, mat, rel) in enumerate(regions):
        m = lab == i
        z[m] += rel
        peint(m, mat)
    t = np.clip((d - fente / 2) / arrondi, 0, 1)
    z -= np.where(corps, .75 * (1 - np.sqrt(1 - (1 - t) ** 2)), 0)
    g = corps & (d < fente / 2)
    z[g] -= prof
    peint(g, 'sombre')
    return lab

def ajoute(z, sd, mat, relief, arrondi=.6, fente=.35, prof=1.6, base=None):
    """Pièce rapportée : un bouton, un emblème, une bande."""
    m = sd < 0
    f = (sd >= 0) & (sd < fente)
    z0 = blur(z, 1.2 * R) if base is None else base
    z[f] -= prof; peint(f, 'sombre')
    t = np.clip(-sd / arrondi, 0, 1)
    z[m] = (z0 + relief - .8 * arrondi * (1 - np.sqrt(1 - (1 - t) ** 2)))[m]
    peint(m, mat)
    return m

def lampe(m, zone):
    peint(m, 'lampe'); lum[m] = 0; lum[m, zone] = 1

def galbe(corps, haut, n=2.6, m=.55, biais=0.0):
    """Coque : hauteur le long de y, flancs arrondis."""
    lig = np.where(corps.any(1), corps.argmax(1), 0); fin = np.where(corps.any(1), nx - 1 - corps[:, ::-1].argmax(1), 1)
    ys = np.nonzero(corps.any(1))[0]; a, b = ys[0], ys[-1] + 1
    xl, xr = X[0, lig].copy(), X[0, fin].copy()
    # Bords lissés : au pixel près, chaque ligne laisserait une strie visible dans les reflets.
    for q in (xl, xr):
        q[a:b] = blur(q[a:b], 9, mode='nearest')
        q[:a], q[b:] = q[a], q[b - 1]
    c, h = ((xl + xr) / 2)[:, None], np.maximum((xr - xl) / 2, .5)[:, None]
    u = np.clip((X - c) / h, -1, 1)
    u = np.clip(u + biais * (1 - u * u), -1, 1)
    return haut(Y) * (1 - np.abs(u) ** n) ** m, u

def molette(z, cy, w=8.2, lon=27, haut=0, zone=0, metal=True):
    puits = boite(0, cy, w + 3.4, lon + 5, (w + 3.4) / 2 - .4)
    z0 = blur(z, 2.5 * R)
    fond = z0 - 9
    m = puits < 0
    z[m] = fond[m]; peint(m, 'sombre')
    bord = (puits < 0) & (puits > -1.0)      # jonc du puits
    z[bord] = (z0 + .15)[bord]; peint(bord, 'laque')
    r = lon / 2
    yy = Y - cy
    roue = (np.abs(X) < w / 2) & (np.abs(yy) < r)
    ang = np.arcsin(np.clip(yy / r, -1, 1))
    prof = np.sqrt(np.maximum(r * r - yy * yy, 0)) - r + haut + 1.6
    za = z0 + prof
    e = np.abs(X)
    # Bandage cranté au centre, jantes brillantes, puis anneaux lumineux.
    crans = np.abs(((ang / (math.pi / 26)) % 1) - .5) * 2
    tread = e < w * .27
    za = za - np.where(tread, .75 * lisse(.45, .75, crans), 0) + np.where(tread, .5, 0)
    za -= np.where(e > w * .42, 1.2 * ((e - w * .42) / (w * .08)) ** 2, 0)
    z[roue] = np.maximum(za, fond)[roue]
    peint(roue & tread, 'gomme'); peint(roue & ~tread, 'metal' if metal else 'gris')
    a = roue & (e > w * .29) & (e < w * .37)
    lampe(a, zone)

def chiffre(t, x, y, h):
    from PIL import ImageFont
    im = Image.new('L', (nx, ny))
    f = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSansCondensed-Bold.ttf', int(h * R * .92))
    ImageDraw.Draw(im).text(((x + W / 2) * R, (H / 2 - y) * R), t, fill=255, font=f, anchor='mm')
    return np.asarray(im) > 110

def cable(z, x0, y0):
    xc = x0 + 1.6 * np.sin((Y - y0) / 9)
    m = (np.abs(X - xc) < 1.7) & (Y > y0)
    t = (X - xc) / 1.7
    tresse = .22 * (np.sin((Y + X) * 4.2) * np.sin((Y - X) * 4.2))
    z[m] = (2.2 + 1.7 * np.sqrt(np.maximum(1 - t * t, 0)) + tresse)[m]; peint(m, 'gomme')
    s = boite(x0, y0 + 2.5, 6.4, 13, 2.4)
    m = s < 0
    an = np.abs(((Y - y0) / 1.9) % 1 - .5)
    zz = 7.5 * np.sqrt(np.clip(-s / 3.2, 0, 1)) + 1 - .7 * (an < .17)
    z[m] = np.maximum(zz, z)[m]; peint(m & (zz >= z - .01), 'gomme')

def grip(z, m, motif='triangle', pas=2.6, prof=.45):
    if motif == 'triangle':
        a = X / pas; b = (X * .5 + Y * .866) / pas; c = (X * .5 - Y * .866) / pas
        d = np.minimum.reduce([np.abs((v % 1) - .5) for v in (a, b, c)]) * pas
        rel = lisse(.12, .42, d)
    elif motif == 'ligne':
        rel = lisse(.18, .5, np.abs((((Y - X * .45) / pas) % 1) - .5) * pas)
    else:
        gx, gy = (X / pas) % 1 - .5, ((Y / pas) % 1) - .5
        rel = 1 - lisse(.2, .34, np.hypot(gx, gy))
    f = lisse(.6, 1.8, dist(m))
    z[m] -= (prof * (1 - rel) * f)[m]
    coul[m] *= (.75 + .25 * rel)[m]

# ------------------------------------------------------------------- Modèles
def deux_boutons(z, corps, y0, ouvert, creux=9.0, cote=None):
    """Partage la coque : deux clics séparés, la paume, les flancs."""
    ligne = y0 - ouvert * np.abs(X) / 28.0
    ep = 1.0
    g = (Y > ligne) & (X < -ep) ; d = (Y > ligne) & (X > ep)
    return g, d, ~(g | d)

def souris():
    global Z
    if NOM == 'ailee':
        pts = [(-1.5, 60), (-9, 63.5), (-25, 62.5), (-29.5, 58), (-29.5, 40), (-28, 22), (-28.5, 5), (-31, -14), (-32, -32), (-26, -50), (-11, -60.5), (7, -61.5), (24, -54), (33.5, -36), (35, -14), (32, 10), (29.5, 32), (30, 54), (26, 61), (10, 62.5), (1.5, 60)]
        haut = pchip([-63, -58, -48, -28, -8, 15, 40, 64], [6, 16, 28, 38, 39.5, 34, 25, 17])
    elif NOM == 'ergo':
        pts = [(-1.2, 60), (-10, 62), (-21, 60), (-27.5, 53), (-29, 37), (-27.2, 17), (-27, -4), (-31, -24), (-30, -42), (-20, -57), (-2, -62.5), (17, -59), (30, -46), (34.5, -26), (33, -2), (30, 20), (30.2, 40), (29.4, 52), (23.5, 59.5), (11, 61.6), (1.2, 60)]
        haut = pchip([-64, -59, -48, -28, -8, 15, 40, 64], [6, 17, 31, 42, 43, 36, 25, 15])
    elif NOM == 'pave':
        pts = [(-1.2, 57), (-10, 59), (-22, 57), (-27, 51), (-30, 38), (-37, 28), (-39.5, 10), (-39.5, -14), (-37, -32), (-29, -48), (-14, -58), (6, -59.5), (24, -52), (34, -36), (36, -12), (32.5, 12), (31, 36), (31, 50), (26, 57), (11, 59), (1.2, 57)]
        haut = pchip([-61, -56, -46, -28, -8, 15, 40, 60], [6, 17, 30, 40, 41, 35, 25, 16])
    else:
        l = 0 if NOM == 'symetrique' else 1.0
        pts = miroir([(-.8, 59.5), (-9, 62), (-21 - l, 60.5), (-27.6 - l, 54), (-29 - l, 40), (-27.4 - l, 20), (-26.8 - l, 2), (-29.8 - l, -20), (-29 - l, -40), (-20, -56), (0, -62)])
        haut = pchip([-64, -59, -48, -28, -8, 15, 40, 64], [6, 15, 27, 37, 38.5, 33, 23, 14])
    contour = courbe(pts) if NOM != 'x' else pts
    corps = masque(contour)
    z, u = galbe(corps, haut, 2.7, .52, {'ergo': .10, 'pave': .12, 'ailee': .06}.get(NOM, 0))
    z = blur(z, 2.0)
    dc = dist(corps)
    z = np.where(corps, z, 0)
    cy = {'ailee': 36, 'pave': 34}.get(NOM, 37)

    if NOM == 'ailee':
        # Grands plans francs plutôt qu'un œuf : une arête de chaque côté du dos.
        for s in (-1, 1):
            ar = s * X - (17 + .10 * (Y + 10) * (Y > -10) - .0045 * np.minimum(Y + 10, 0) ** 2)
            z -= np.where(corps, .62 * np.maximum(ar, 0) * np.exp(-np.maximum(ar, 0) / 15), 0)
        y0 = 6
        ax = np.abs(X)
        ligne = np.where(ax < 7.5, 4.0, np.where(ax < 20, 4 + (ax - 7.5) * .95, 15.9 + (ax - 20) * .1))
        ligne = blur(ligne, 3)
        clicG = (Y > ligne) & (X < -7.0 + .05 * (Y - 30)); clicD = (Y > ligne) & (X > 7.0 - .05 * (Y - 30))
        bas = pchip([-62, -40, -10, 10, 30, 64], [15, 11, 8.5, 7.5, 7, 7])
        epine = ax < bas(np.clip(Y, -62, 64))
        flG = X < -(23.4 + .0016 * (Y + 20) ** 2) ; flD = X > (25.6 + .0010 * (Y + 25) ** 2)
        tout = np.ones_like(corps)
        lab = panneaux(z, corps, [(tout, 'coque', 0), (epine, 'laque', -.9), (flG & (Y < 13), 'gomme', -.4), (flD & (Y < 13), 'gomme', -.4), (clicG, 'mat', .8), (clicD, 'mat', .8)])
        grip(z, (lab == 2) | (lab == 3), 'triangle', 3.0)
        # Repose-pouce : une aile basse, striée.
        aile = masque(courbe([(-27, 14), (-34, 12), (-42.5, 2), (-46.5, -14), (-44, -31), (-36, -43), (-27, -47), (-24, -20)]))
        aile &= ~corps
        da = dist(aile | corps)
        za = 5.5 + 5.5 * lisse(0, 14, da) ** .5 * 1.0 - 3.0 * np.exp(-((X + 35) / 6) ** 2) * lisse(2, 8, da)
        z[aile] = (za * np.clip(da / 1.5, 0, 1) ** .5)[aile]; peint(aile, 'gomme')
        inn = aile & (da > 2.6) & (dist(~corps) > 1.6)
        jonc = aile & (da > 1.7) & (da <= 2.6)
        z[jonc] -= .8; peint(jonc, 'sombre')
        grip(z, inn, 'ligne', 3.2, .8)
        # Boutons de pouce, sur le flanc.
        zb = blur(z, 2 * R)
        for (x, y, h, a) in [(-26.6, 2.5, 15, 1), (-27.6, -15, 16.5, 5)]:
            ajoute(z, boite(x, y, 5.4, h, 1.9, a), 'bouton', 1.7, 1.2, base=zb)
        ajoute(z, boite(-27.9, 21.5, 4.6, 11.5, 1.8, 0), 'bouton', 1.5, 1.2, base=zb)
        # Clic gauche : deux petites touches de sensibilité sur le bord.
        for y in (46, 34.5):
            ajoute(z, boite(-27.3, y, 3.8, 9.6, 1.3, 0), 'gris', .9, .9)
        molette(z, cy, 8.8, 28, 1.0)
        ajoute(z, boite(0, 13.2, 7.2, 6.8, 1.5), 'acier', .8, .7)
        ajoute(z, boite(0, 4.4, 7.2, 6.8, 1.5), 'acier', .8, .7)
        # Trois témoins, puis l'emblème : un losange évidé.
        for i in range(3):
            m = boite(-4 + i * 4, -3.6, 2.4, .9, .4) < 0
            lampe(m, 1)
        cyl = -32
        los = (np.abs(X) / .86 + np.abs(Y - cyl)) - 9.4
        m = (los < 0) & (los > -3.1) & ~((np.abs(X) < 1.0) & (Y > cyl))
        pt = (los < -5.6)
        z[m | pt] += .12; lampe(m | pt, 1)
        for s in (-1, 1):     # filets lumineux le long de l'épine
            e = np.abs(s * X - bas(np.clip(Y, -62, 64)) + 1.7) < .42
            lampe(e & corps & (Y < -8) & (Y > -47), 1)
        cable(z, 0, 59)
        return z, corps | aile

    y0 = 8 if NOM != 'pave' else 7
    ax = np.abs(X)
    tout = np.ones_like(corps)
    if NOM == 'ergo':
        clG = (Y > 9 - .012 * (X + 0) ** 2 * 0 + .10 * X) & (X < 0); clD = (Y > 9 + .10 * X) & (X >= 0)
        cl = (Y > -3 + 0.012 * X * X)
        ep = ax < pchip([-64, -30, 5, 20, 64], [0.1, 0.1, 4.6, 5.8, 6.4])(np.clip(Y, -64, 64))
        flG = X < -(21.6 + .0032 * (Y - 5) ** 2 * (Y < 5) + .004 * (Y - 5) ** 2 * (Y >= 5)); flD = X > (25.2 + .0016 * (Y + 2) ** 2)
        lab = panneaux(z, corps, [(tout, 'coque', 0), (flG & (Y < 34), 'gomme', -.5), (flD & (Y < 34), 'gomme', -.5), (cl & (X < 0), 'coque', .5), (cl & (X >= 0), 'coque', .5), (ep & (Y > 1), 'laque', -.7)])
        grip(z, (lab == 1) | (lab == 2), 'point', 2.2, .4)
        zb = blur(z, 2 * R)
        ajoute(z, boite(-24.6, 14.5, 4.8, 17, 2.1, -3), 'laque', 1.6, 1.2, base=zb)
        ajoute(z, boite(-25.1, -5, 4.8, 18, 2.1, 5), 'laque', 1.6, 1.2, base=zb)
        molette(z, cy, 8.6, 27, .8, metal=False)
        ajoute(z, boite(0, 14.2, 5.6, 9.5, 2.0), 'bouton', .8, .8)
        r = np.hypot(X, Y + 33)
        a = np.degrees(np.arctan2(Y + 33, X))
        m = (r < 8.2) & (r > 6.1) & ~((a > 60) & (a < 120)); m |= (ax < 1.0) & (Y > -31) & (Y < -23.4)
        z[m] += .1; lampe(m, 1)
    elif NOM == 'pave':
        cl = Y > 6 + .006 * X * X
        ep = ax < 6.6
        flG = X < -(17.5 + .0035 * (Y + 4) ** 2); flD = X > (25.5 + .0016 * (Y + 2) ** 2)
        cote = flG & (Y < 33)
        lab = panneaux(z, corps, [(tout, 'coque', 0), (cote, 'laque', -1.0), (flD & (Y < 30), 'gomme', -.5), (cl & (X < -0) & ~cote, 'coque', .5), (cl & (X >= 0), 'coque', .5), (ep & (Y > 2), 'laque', -.7)])
        grip(z, lab == 2, 'ligne', 2.8, .5)
        zb = blur(z, 2.2 * R)
        # Douze touches sous le pouce : trois colonnes, quatre rangées.
        for c in range(3):
            for l in range(4):
                x, y = -34.6 + c * 6.0, 15.5 - l * 11.0
                x += .035 * (y + 2) * (1 - c * .3)
                sd = boite(x, y, 5.2, 9.9, 1.4, 3)
                ajoute(z, sd, 'bouton', 1.0 + .35 * (c == 1), 1.0, .3, 1.4, base=zb)
                lampe(chiffre(str(l * 3 + c + 1), x, y, 4.4), 2)
                h = (sd >= .05) & (sd < .40); lampe(h & (lab == 1), 2)
        molette(z, cy, 8.8, 27, .9)
        ajoute(z, boite(0, 12.5, 6.4, 6, 1.6), 'acier', .8, .7); ajoute(z, boite(0, 4.6, 6.4, 6, 1.6), 'acier', .8, .7)
        q = np.maximum(ax * .866 + np.abs(Y + 30) * .5, np.abs(Y + 30)) - 7.6
        m = (q < 0) & (q > -2.1); m |= (np.abs(X) < 3.4) & (np.abs(Y + 30 - .0) < 1.0)
        z[m] += .1; lampe(m, 1)
    else:
        aj = NOM == 'ajouree'
        cl = Y > (-4 if not aj else 6) + .010 * X * X
        ep = ax < (4.9 if aj else pchip([-64, -8, 6, 64], [5.8, 5.8, 5.8, 5.8])(np.clip(Y, -64, 64)))
        fl = ax > 23.0 + .0022 * (Y - 2) ** 2
        lab = panneaux(z, corps, [(tout, 'coque', 0), (fl & (Y < 30), 'mat' if aj else 'gomme', -.4), (cl & (X < 0), 'coque', .5), (cl & (X >= 0), 'coque', .5), (ep & (Y > (0 if not aj else 8)), 'laque', -.6)])
        if not aj:
            grip(z, lab == 1, 'triangle', 2.8, .45)
        zb = blur(z, 2 * R)
        ajoute(z, boite(-25.3 - aj, 14, 4.4, 16, 1.9, -3), 'bouton', 1.5, 1.1, base=zb)
        ajoute(z, boite(-25.5 - aj, -4.5, 4.4, 17, 1.9, 4), 'bouton', 1.5, 1.1, base=zb)
        molette(z, cy, 8.0 if aj else 8.4, 26, .8, metal=not aj)
        ajoute(z, boite(0, 14.5 if aj else 13.5, 5.2, 7, 1.7), 'bouton', .7, .7)
        if aj:
            # Coque ajourée : de vrais trous, plus petits vers les bords.
            pas = 7.2
            for j in range(-9, 9):
                for i in range(-6, 7):
                    x, y = (i + (j % 2) / 2) * pas, j * pas * .866 - 3
                    if abs(x) > 21 + .0 * y or y > 2 or y < -52 or math.hypot(x, (y + 34) * 1.0) < 12.5:
                        if not (12 < y < 26 + 0 and 9 < abs(x) < 23):
                            continue
                    if math.hypot(x / 27, (y + 14) / 45) > .98 and y < 0:
                        continue
                    q = np.maximum(np.abs(X - x) * .866 + np.abs(Y - y) * .5, np.abs(Y - y)) - 2.75
                    m = q < 0
                    z[m] = np.maximum(z[m] - 14, 1.5); peint(m, 'sombre')
                    b = (q >= 0) & (q < .5); z[b] -= (.45 * (1 - q / .5) ** 2)[b]
            r = np.hypot(X, Y + 34)
            m = (r < 7.6) & (r > 5.7); m |= r < 2.3
        else:
            m = np.zeros_like(corps)
            for k in range(3):    # trois chevrons
                v = (Y + 27 + k * 5.6) + ax * .62
                m |= (np.abs(v) < 1.15) & (ax < 7.4 - k * 1.7)
        z[m & corps] += .1; lampe(m & corps, 1)
    cable(z, 0, 57 if NOM == 'pave' else 59)
    return z, corps

z, plein = souris()
plein = z > .3
if NOM == 'ailee':
    pass
z = np.where(plein, z, -4)

# ---------------------------------------------------------------- Scène Blender
bpy.ops.wm.read_factory_settings(use_empty=True)
sc = bpy.context.scene
ys, xs = np.nonzero(plein | (edt(~plein) <= 1.5))
idx = np.full((ny, nx), -1); idx[ys, xs] = np.arange(len(ys))
v = np.stack([X[ys, xs], Y[ys, xs], np.maximum(z[ys, xs], -.5)], 1) / 10   # centimètres
a, b, c, d = idx[:-1, :-1], idx[1:, :-1], idx[1:, 1:], idx[:-1, 1:]
ok = (a >= 0) & (b >= 0) & (c >= 0) & (d >= 0)
f = np.stack([a[ok], b[ok], c[ok], d[ok]], 1)
me = bpy.data.meshes.new('souris')
me.vertices.add(len(v)); me.vertices.foreach_set('co', v.astype(np.float32).ravel())
me.loops.add(f.size); me.loops.foreach_set('vertex_index', f.astype(np.int32).ravel())
me.polygons.add(len(f)); me.polygons.foreach_set('loop_start', np.arange(0, f.size, 4, dtype=np.int32))
me.update(calc_edges=True)
me.shade_smooth()
def attr(nom, rgb):
    t = me.color_attributes.new(nom, 'FLOAT_COLOR', 'POINT')
    t.data.foreach_set('color', np.concatenate([rgb, np.ones((len(rgb), 1))], 1).astype(np.float32).ravel())
g = blur(np.random.default_rng(3).normal(size=(ny, nx)), .7); g /= g.std()
attr('base', np.repeat(coul[ys, xs][:, None], 3, 1) * np.array([.96, .98, 1.06]))
attr('surf', np.stack([rug[ys, xs], met[ys, xs], vern[ys, xs]], 1))
attr('lum', lum[ys, xs])
ob = bpy.data.objects.new('souris', me); sc.collection.objects.link(ob)

mt = bpy.data.materials.new('m'); mt.use_nodes = True
N, L = mt.node_tree.nodes, mt.node_tree.links
bs = N.get('Principled BSDF') or next(n for n in N if n.type == 'BSDF_PRINCIPLED')
def at(n):
    q = N.new('ShaderNodeAttribute'); q.attribute_name = n; return q
L.new(at('base').outputs['Color'], bs.inputs['Base Color'])
sp = N.new('ShaderNodeSeparateColor'); L.new(at('surf').outputs['Color'], sp.inputs[0])
L.new(sp.outputs[0], bs.inputs['Roughness']); L.new(sp.outputs[1], bs.inputs['Metallic']); L.new(sp.outputs[2], bs.inputs['Coat Weight'])
bs.inputs['Coat Roughness'].default_value = .08
# Grain très fin du plastique moulé
no = N.new('ShaderNodeTexNoise'); no.inputs['Scale'].default_value = 60; no.inputs['Detail'].default_value = 2
bu = N.new('ShaderNodeBump'); bu.inputs['Strength'].default_value = .10; bu.inputs['Distance'].default_value = .01
L.new(no.outputs[0], bu.inputs['Height']); L.new(bu.outputs[0], bs.inputs['Normal'])
L.new(at('lum').outputs['Color'], bs.inputs['Emission Color']); bs.inputs['Emission Strength'].default_value = 0
me.materials.append(mt)
import os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from studio import rendu
rendu(sc, OUT, W / 10, H / 10, int(560 * ECH), int(700 * ECH), SPP, [bs.inputs['Emission Strength']], 1)
