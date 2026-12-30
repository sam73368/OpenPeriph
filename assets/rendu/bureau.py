"""Plateau du bureau : bois foncé, lames et veinage, éclairé d'en haut à gauche."""
import sys, os, bpy, math
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from studio import panneau
bpy.ops.wm.read_factory_settings(use_empty=True); sc = bpy.context.scene
bpy.ops.mesh.primitive_plane_add(size=100); o = bpy.context.object
m = bpy.data.materials.new('bois'); m.use_nodes = True; N, L = m.node_tree.nodes, m.node_tree.links
b = next(n for n in N if n.type == 'BSDF_PRINCIPLED'); g = N.new('ShaderNodeNewGeometry')
mp = N.new('ShaderNodeMapping'); mp.inputs['Scale'].default_value = (.10, 1.5, 1); L.new(g.outputs['Position'], mp.inputs['Vector'])
br = N.new('ShaderNodeTexBrick'); br.inputs['Scale'].default_value = 1; br.inputs['Brick Width'].default_value = 34; br.inputs['Row Height'].default_value = 5.2; br.inputs['Mortar Size'].default_value = .018; br.inputs['Color1'].default_value = (0, 0, 0, 1); br.inputs['Color2'].default_value = (1, 1, 1, 1); br.inputs['Mortar'].default_value = (.5, .5, .5, 1)
L.new(g.outputs['Position'], br.inputs['Vector'])
ad = N.new('ShaderNodeVectorMath'); ad.operation = 'MULTIPLY_ADD'; ad.inputs[1].default_value = (37, 21, 5); L.new(br.outputs['Color'], ad.inputs[0]); L.new(mp.outputs[0], ad.inputs[2])
no = N.new('ShaderNodeTexNoise'); no.inputs['Scale'].default_value = 1.1; no.inputs['Detail'].default_value = 9; no.inputs['Roughness'].default_value = .62; no.inputs['Distortion'].default_value = .9; L.new(ad.outputs[0], no.inputs['Vector'])
r = N.new('ShaderNodeValToRGB'); e = r.color_ramp.elements
e[0].position = .30; e[0].color = (.012, .0075, .006, 1); e[1].position = .74; e[1].color = (.085, .047, .030, 1); k = e.new(.5); k.color = (.040, .022, .0145, 1)
L.new(no.outputs[0], r.inputs[0])
mx = N.new('ShaderNodeMix'); mx.data_type = 'RGBA'; mx.blend_type = 'MULTIPLY'; mx.inputs['Factor'].default_value = 1
c = N.new('ShaderNodeMath'); c.operation = 'MULTIPLY_ADD'; c.inputs[1].default_value = .55; c.inputs[2].default_value = .62; L.new(br.outputs['Color'], c.inputs[0])
L.new(r.outputs[0], mx.inputs[6]); L.new(c.outputs[0], mx.inputs[7]); L.new(mx.outputs[2], b.inputs['Base Color'])
b.inputs['Roughness'].default_value = .42
bu = N.new('ShaderNodeBump'); bu.inputs['Strength'].default_value = .30; bu.inputs['Distance'].default_value = .05; L.new(no.outputs[0], bu.inputs['Height'])
bu2 = N.new('ShaderNodeBump'); bu2.invert = True; bu2.inputs['Strength'].default_value = .8; bu2.inputs['Distance'].default_value = .06; L.new(br.outputs['Fac'], bu2.inputs['Height']); L.new(bu.outputs[0], bu2.inputs['Normal']); L.new(bu2.outputs[0], b.inputs['Normal'])
o.data.materials.append(m)
panneau(sc, (-26, 20, 22), (-6, 4, 0), (18, 18), 9500, (1, .95, .88)); panneau(sc, (30, 14, 12), (10, 0, 0), (4, 30), 700, (.62, .74, 1))
w = bpy.data.worlds.new('w'); sc.world = w; w.use_nodes = True; f = next(n for n in w.node_tree.nodes if n.type == 'BACKGROUND'); f.inputs[0].default_value = (.5, .6, 1, 1); f.inputs[1].default_value = .12
cd = bpy.data.cameras.new('c'); co = bpy.data.objects.new('c', cd); sc.collection.objects.link(co); sc.camera = co; co.location = (0, 0, 90); cd.sensor_fit = 'HORIZONTAL'; cd.angle_x = 2 * math.atan(32 / 90)
sc.render.engine = 'CYCLES'; sc.cycles.samples = 40; sc.cycles.use_denoising = True; sc.view_settings.view_transform = 'Standard'
sc.render.resolution_x, sc.render.resolution_y = 1800, 1000; sc.render.filepath = sys.argv[1]; bpy.ops.render.render(write_still=True)
