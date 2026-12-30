"""Lumières, caméra et sorties communes : l'objet éteint, puis ses zones lumineuses (une par canal)."""
import bpy, math
import numpy as np
from mathutils import Vector
from PIL import Image

def panneau(sc, pos, vers, taille, force, coul=(1, 1, 1)):
    l = bpy.data.lights.new('p', 'AREA'); l.shape = 'RECTANGLE'; l.size, l.size_y = taille; l.energy = force; l.color = coul
    o = bpy.data.objects.new('p', l); sc.collection.objects.link(o); o.location = pos
    o.rotation_euler = (Vector(vers) - Vector(pos)).to_track_quat('-Z', 'Y').to_euler()
    return o

def rendu(sc, out, w, h, px, py, spp, forces, passes, cam=None, sol=0.0, k=1.0):
    sc.render.engine = 'CYCLES'; c = sc.cycles
    c.samples = spp; c.use_denoising = True; c.denoiser = 'OPENIMAGEDENOISE'; c.use_adaptive_sampling = True; c.adaptive_threshold = .015
    c.max_bounces = 6; c.sample_clamp_indirect = 4
    sc.render.film_transparent = True
    sc.render.resolution_x, sc.render.resolution_y, sc.render.resolution_percentage = px, py, 100
    sc.view_settings.view_transform = 'AgX' if False else 'Standard'
    wd = bpy.data.worlds.new('w'); sc.world = wd; wd.use_nodes = True
    fond = next(n for n in wd.node_tree.nodes if n.type == 'BACKGROUND')
    fond.inputs[0].default_value = (.55, .65, 1, 1); fond.inputs[1].default_value = .22
    lampes = [
        panneau(sc, (-9, 9, 17), (0, 0, 2), (7, 12), 2100 * k, (1, .985, .96)),       # clé, en haut à gauche
        panneau(sc, (15, 3, 9), (0, 0, 2), (2.2, 16), 1300 * k, (.80, .88, 1)),       # filet froid à droite
        panneau(sc, (-16, -4, 7), (0, 0, 2), (2, 14), 700 * k, (1, .94, .9)),        # filet à gauche
        panneau(sc, (0, -17, 10), (0, 0, 2), (12, 2.5), 650 * k, (.9, .94, 1)),      # avant
    ]
    # Caméra au zénith, à peine inclinée : on voit l'épaisseur sans perdre la vue de dessus.
    cd = bpy.data.cameras.new('c'); co = bpy.data.objects.new('c', cd); sc.collection.objects.link(co); sc.camera = co
    if cam is None:
        D = 70.0
        t = math.radians(7)
        co.location = (0, -D * math.sin(t), D * math.cos(t)); co.rotation_euler = (t, 0, 0)
        cd.sensor_fit = 'VERTICAL'; cd.angle_y = 2 * math.atan(h / 2 / (D - 1.5))
        cd.clip_end = 500
    else:
        cam(co, cd)
    bpy.ops.mesh.primitive_plane_add(size=200, location=(0, 0, sol)); pl = bpy.context.object
    pm = bpy.data.materials.new('sol'); pm.use_nodes = True
    pb = next(n for n in pm.node_tree.nodes if n.type == 'BSDF_PRINCIPLED'); pb.inputs['Base Color'].default_value = (.03, .03, .03, 1); pb.inputs['Roughness'].default_value = .6
    pl.data.materials.append(pm); pl.is_shadow_catcher = True
    sc.render.image_settings.file_format = 'PNG'; sc.render.image_settings.color_mode = 'RGBA'
    sc.render.filepath = out + '.png'; bpy.ops.render.render(write_still=True)
    # Zones lumineuses : tout éteint sauf elles.
    for l in lampes: l.hide_render = True
    fond.inputs[1].default_value = 0; pl.is_shadow_catcher = False; sc.render.film_transparent = False
    pb.inputs['Base Color'].default_value = (.10, .10, .10, 1)
    for i in range(passes):
        for f in forces[i] if isinstance(forces[i], list) else [forces[i]]: f.default_value = 2.2
        sc.render.filepath = f'{out}_lum{i}.png'; bpy.ops.render.render(write_still=True)
        for f in forces[i] if isinstance(forces[i], list) else [forces[i]]: f.default_value = 0
        im = Image.open(f'{out}_lum{i}.png').convert('RGB'); im.save(f'{out}_lum{i}.png')
