"""Met les rendus de Blender dans l'appli : bords fondus, noirs francs, WebP.
Usage : python finir.py <dossier des rendus> <dossier assets/rendu>"""
import sys, os, numpy as np
from PIL import Image
src, dst = sys.argv[1:3]
def bord(n, part=.07):
    d = np.clip(np.minimum(np.arange(n), n - 1 - np.arange(n)) / (n * part), 0, 1); return d * d * (3 - 2 * d)
for n in ['ailee', 'ergo', 'symetrique', 'pave', 'ajouree', 'anneau', 'arceau', 'chat', 'micro', 'enceintes', 'barre', 'graphique', 'manette']:
    if not os.path.exists(f'{src}/{n}.png'): continue
    a = np.asarray(Image.open(f'{src}/{n}.png').convert('RGBA')).astype(float)
    w = a.shape[1]
    # Les deux enceintes s'affichent aussi une par une : chaque moitié a ses propres bords.
    f = np.outer(bord(a.shape[0]), np.concatenate([bord(w // 2), bord(w - w // 2)]) if n == 'enceintes' else bord(w, .22 if n == 'micro' else .07))
    # Seule l'ombre s'efface au bord ; l'appareil reste plein.
    plein = np.clip((a[..., 3] - 235) / 20, 0, 1)
    a[..., 3] *= plein + (1 - plein) * f
    Image.fromarray(a.astype(np.uint8)).save(f'{dst}/{n}.webp', quality=90)
    for i in range(2):
        if os.path.exists(p := f'{src}/{n}_lum{i}.png'):
            l = np.asarray(Image.open(p).convert('RGB')).astype(float)
            l = np.maximum(l - 4, 0) * 255 / 251 * f[..., None]
            Image.fromarray(l.astype(np.uint8)).save(f'{dst}/{n}_lum{i}.webp', quality=88)
