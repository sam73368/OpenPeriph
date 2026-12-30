"""Casques d'OpenPeriph, modélisés et rendus avec Blender.
Usage : python casque.py <anneau|arceau|chat> <échantillons> <sortie> [échelle]"""
import sys, math, os
import bpy
from mathutils import Matrix, Vector
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from studio import rendu
NOM, SPP, OUT = sys.argv[1], int(sys.argv[2]), sys.argv[3]
ECH = float(sys.argv[4]) if len(sys.argv) > 4 else 1.0
bpy.ops.wm.read_factory_settings(use_empty=True)
sc = bpy.context.scene
FORCES = {0: [], 1: []}

def mat(nom, c, r, m=0.0, vernis=0.0, tissu=None, zone=None):
    q = bpy.data.materials.new(nom); q.use_nodes = True
    N, L = q.node_tree.nodes, q.node_tree.links
    b = next(n for n in N if n.type == 'BSDF_PRINCIPLED')
    b.inputs['Base Color'].default_value = (c * .97, c * .98, c * 1.05, 1); b.inputs['Roughness'].default_value = r; b.inputs['Metallic'].default_value = m; b.inputs['Coat Weight'].default_value = vernis; b.inputs['Coat Roughness'].default_value = .08
    tc = N.new('ShaderNodeTexCoord')
    bu = N.new('ShaderNodeBump'); L.new(bu.outputs[0], b.inputs['Normal'])
    if tissu == 'maille':
        # Tissu respirant : petites alvéoles régulières.
        v = N.new('ShaderNodeTexVoronoi'); v.inputs['Scale'].default_value = 7.5; v.inputs['Randomness'].default_value = .25
        L.new(tc.outputs['Object'], v.inputs['Vector']); L.new(v.outputs['Distance'], bu.inputs['Height']); bu.inputs['Strength'].default_value = .55; bu.inputs['Distance'].default_value = .06
        b.inputs['Sheen Weight'].default_value = .35
    elif tissu == 'cuir':
        n = N.new('ShaderNodeTexNoise'); n.inputs['Scale'].default_value = 9; n.inputs['Detail'].default_value = 6
        L.new(tc.outputs['Object'], n.inputs['Vector']); L.new(n.outputs[0], bu.inputs['Height']); bu.inputs['Strength'].default_value = .28; bu.inputs['Distance'].default_value = .05
    else:
        n = N.new('ShaderNodeTexNoise'); n.inputs['Scale'].default_value = 55; L.new(tc.outputs['Object'], n.inputs['Vector']); L.new(n.outputs[0], bu.inputs['Height'])
        bu.inputs['Strength'].default_value = .08; bu.inputs['Distance'].default_value = .01
    if zone is not None:
        k = [0, 0, 0]; k[zone % 3] = 1
        b.inputs['Emission Color'].default_value = (*k, 1); b.inputs['Emission Strength'].default_value = 0
        FORCES[zone // 3].append(b.inputs['Emission Strength'])
    return q

M = dict(coque=mat('coque', .030, .40), laque=mat('laque', .008, .10, 0, 1), metal=mat('metal', .42, .26, 1), acier=mat('acier', .16, .32, 1), gomme=mat('gomme', .016, .65),
         tissu=mat('tissu', .026, .85, tissu='maille'), cuir=mat('cuir', .022, .44, tissu='cuir'), sombre=mat('sombre', .006, .6), fil=mat('fil', .16, .6))
LAMPE = [mat(f'lampe{i}', .30, .32, 0, .3, zone=i) for i in range(4)]

def objet(v, f, m, T=Matrix(), lisse=40):
    me = bpy.data.meshes.new('o'); me.from_pydata([tuple(T @ Vector(p)) for p in v], [], f); me.update()
    ob = bpy.data.objects.new('o', me); sc.collection.objects.link(ob); me.materials.append(m)
    if T.determinant() < 0: me.flip_normals()
    me.shade_smooth(); me.set_sharp_from_angle(angle=math.radians(lisse))
    return ob

def biseau(ob, w=.05, seg=3, angle=35):
    b = ob.modifiers.new('b', 'BEVEL'); b.width = w; b.segments = seg; b.limit_method = 'ANGLE'; b.angle_limit = math.radians(angle); b.harden_normals = False
    return ob

def tour(profil, m, T, ex=2.5, sy=1.12, n=128, ferme=True):
    """Révolution sur une superellipse : profil [(rayon, hauteur)] de l'intérieur vers le dehors."""
    v = []; f = []
    for i in range(n):
        a = 2 * math.pi * i / n; c, s = math.cos(a), math.sin(a)
        k = (abs(c) ** ex + abs(s) ** ex) ** (-1 / ex)
        for r, h in profil: v.append((r * k * c, r * k * s * sy, h))
    p = len(profil)
    for i in range(n):
        j = (i + 1) % n
        for q in range(p - 1 if not ferme else p):
            w = (q + 1) % p
            f.append((i * p + q, j * p + q, j * p + w, i * p + w))
    return objet(v, f, m, T)

def rond(r0, r1, h0, h1, e=.08, seg=4):
    """Profil d'anneau à arêtes arrondies."""
    pts = []
    for (cx, cy, a0) in [(r1 - e, h0 + e, -90), (r1 - e, h1 - e, 0), (r0 + e, h1 - e, 90), (r0 + e, h0 + e, 180)]:
        for i in range(seg + 1):
            a = math.radians(a0 + 90 * i / seg); pts.append((cx + e * math.cos(a), cy + e * math.sin(a)))
    return pts

def balaie(chemin, coupe, m, T=Matrix(), ferme=False, normale=None):
    """Fait glisser une coupe 2D le long d'un chemin. coupe(t) -> [(dehors, travers)]."""
    n = len(chemin); v = []; f = []
    for i, p in enumerate(chemin):
        p = Vector(p); t = (Vector(chemin[min(i + 1, n - 1)]) - Vector(chemin[max(i - 1, 0)])).normalized()
        b = Vector(normale) if normale else Vector((0, 0, 1)); o = t.cross(b).normalized(); b = o.cross(t).normalized()
        c = coupe(i / (n - 1))
        for x, z in c: v.append(tuple(p + o * x + b * z))
    k = len(c)
    for i in range(n - 1):
        for j in range(k): f.append((i * k + j, i * k + (j + 1) % k, (i + 1) * k + (j + 1) % k, (i + 1) * k + j))
    f += [tuple(range(k))[::-1], tuple((n - 1) * k + j for j in range(k))]
    return objet(v, f, m, T)

def rect(x0, x1, z, r=.12, seg=5):
    pts = []
    for cx, cz, a0 in [(x1 - r, z - r, 0), (x0 + r, z - r, 90), (x0 + r, -z + r, 180), (x1 - r, -z + r, 270)]:
        for i in range(seg + 1):
            a = math.radians(a0 + 90 * i / seg); pts.append((cx + r * math.cos(a), cz + r * math.sin(a)))
    return pts

def tube(pts, r, m, T=Matrix()):
    cu = bpy.data.curves.new('c', 'CURVE'); cu.dimensions = '3D'; cu.bevel_depth = r; cu.bevel_resolution = 6; cu.resolution_u = 24
    s = cu.splines.new('NURBS'); s.points.add(len(pts) - 1)
    for q, p in zip(s.points, pts): q.co = (*(T @ Vector(p)), 1)
    s.use_endpoint_u = True; s.order_u = 4
    o = bpy.data.objects.new('t', cu); sc.collection.objects.link(o); cu.materials.append(m); return o

def boite(w, h, d, m, T, b=.06):
    v = [(x * w / 2, y * h / 2, z * d / 2) for x in (-1, 1) for y in (-1, 1) for z in (-1, 1)]
    return biseau(objet(v, [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)], m, T), b)

def cyl(r, h, m, T, n=48, b=.05):
    v = [(r * math.cos(2 * math.pi * i / n), r * math.sin(2 * math.pi * i / n), z) for z in (-h / 2, h / 2) for i in range(n)]
    f = [(i, (i + 1) % n, n + (i + 1) % n, n + i) for i in range(n)] + [tuple(range(n))[::-1], tuple(range(n, 2 * n))]
    return biseau(objet(v, f, m, T), b)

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
