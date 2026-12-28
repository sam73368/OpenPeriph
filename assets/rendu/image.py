"""Convertit les rendus bruts en images : tons, débruitage léger, aperçu coloré."""
import sys, numpy as np, cv2
nom, W, H, src, dst = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4], sys.argv[5]
b = np.fromfile(src + '_base.raw', np.float32).reshape(H, W, 4)
def ton(x, e=1.0):
    x = np.maximum(x * e, 0); x = x * (2.51 * x + .03) / (x * (2.43 * x + .59) + .14)
    return np.clip(x, 0, 1) ** (1 / 2.2)
rgb = ton(b[..., :3], float(sys.argv[6]) if len(sys.argv) > 6 else 0.62)
im = np.dstack([rgb[..., ::-1], np.clip(b[..., 3], 0, 1)])
im = (im * 255 + .5).astype(np.uint8)
im[..., :3] = cv2.fastNlMeansDenoisingColored(im[..., :3], None, 3, 4, 5, 15)
a = cv2.GaussianBlur(im[..., 3], (0, 0), 1.6); im[..., 3] = np.where(b[..., 3] > .97, im[..., 3], np.where(b[..., :3].sum(2) > 0, im[..., 3], a))
# Les bords s'effacent : l'image se pose sur n'importe quel fond sans cadre visible.
def bord(n, m):
    d = np.minimum(np.arange(n), n - 1 - np.arange(n)) / m
    d = np.clip(d, 0, 1); return d * d * (3 - 2 * d)
fondu = np.outer(bord(H, H * .09), bord(W, W * .09))
if nom != 'touche':
    doux = np.where(b[..., 3] > .985, 1, fondu) if nom.startswith('chassis') else fondu
    im[..., 3] = (im[..., 3] * doux).astype(np.uint8)
cv2.imwrite(dst + '.png', im)
try:
    l = np.fromfile(src + '_lum.raw', np.float32).reshape(H, W, -1)
except FileNotFoundError:
    sys.exit()
Z = l.shape[2]
l = np.clip(1 - np.exp(-l * 1.5), 0, 1) ** (1 / 1.5)
g = (l * 255 + .5).astype(np.uint8); out = []
for z in range(Z):
    k = cv2.bilateralFilter(g[..., z], 7, 26, 2.2); out.append((np.maximum(k.astype(float) - 2, 0) * fondu).astype(np.uint8))
while len(out) % 3: out.append(np.zeros_like(out[0]))
for i in range(0, len(out), 3): cv2.imwrite(f'{dst}_lum{i//3}.png', np.dstack([out[i + 2], out[i + 1], out[i]]))
