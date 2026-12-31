"""Matières et pièces communes aux casques, micros et enceintes."""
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

