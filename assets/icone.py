"""Dessine l'icône d'OpenPeriph : un cristal dont chaque facette porte une couleur."""
import math, struct, io, sys
import cairocffi as cairo

F = ["#7A3CFF", "#2F7BFF", "#00D1FF", "#2BE37C", "#FFB020", "#FF3D7F"]
def rgb(h, k=0.0):
    c = [int(h[i:i+2], 16) / 255 for i in (1, 3, 5)]
    t = 1.0 if k > 0 else 0.0
    return [v + (t - v) * abs(k) for v in c]

def draw(n):
    s = cairo.ImageSurface(cairo.FORMAT_ARGB32, n, n)
    c = cairo.Context(s); c.scale(n / 256, n / 256)
    small = n <= 32
    def rr(x, y, w, h, r):
        c.new_sub_path()
        for a, (px, py) in enumerate([(x+w-r, y+r), (x+w-r, y+h-r), (x+r, y+h-r), (x+r, y+r)]):
            c.arc(px, py, r, math.pi/2*(a-1), math.pi/2*a)
        c.close_path()
    m = 4 if small else 10
    rr(m, m, 256-2*m, 256-2*m, 58)
    g = cairo.LinearGradient(0, 0, 0, 256)
    g.add_color_stop_rgb(0, .155, .165, .235); g.add_color_stop_rgb(1, .052, .058, .095)
    c.set_source(g); c.fill()
    if not small:
        rr(m+1.5, m+1.5, 253-2*m, 253-2*m, 56.5)
        g = cairo.LinearGradient(0, 0, 0, 256)
        g.add_color_stop_rgba(0, 1, 1, 1, .22); g.add_color_stop_rgba(.5, 1, 1, 1, .03)
        c.set_source(g); c.set_line_width(3); c.stroke()
        g = cairo.RadialGradient(128, 128, 20, 128, 128, 118)
        g.add_color_stop_rgba(0, .45, .35, 1, .5); g.add_color_stop_rgba(1, .45, .35, 1, 0)
        c.set_source(g); c.arc(128, 128, 118, 0, 7); c.fill()
    R = 100 if small else 88
    out = [(128 + R*math.sin(math.pi/3*i), 128 - R*math.cos(math.pi/3*i)) for i in range(6)]
    # Le sommet intérieur est décalé : le cristal prend du volume.
    top = (128, 104 if not small else 108)
    for i in range(6):
        a, b = out[i], out[(i+1) % 6]
        c.move_to(*top); c.line_to(*a); c.line_to(*b); c.close_path()
        mx, my = (a[0]+b[0])/2, (a[1]+b[1])/2
        g = cairo.LinearGradient(*top, mx, my)
        g.add_color_stop_rgb(0, *rgb(F[i], .42)); g.add_color_stop_rgb(1, *rgb(F[i], -.10))
        c.set_source(g); c.fill_preserve()
        c.set_source_rgb(*rgb(F[i])); c.set_line_width(.8); c.stroke()
    c.set_line_join(cairo.LINE_JOIN_ROUND)
    c.set_source_rgba(1, 1, 1, .55 if not small else .35); c.set_line_width(3 if not small else 6)
    for p in out:
        c.move_to(*top); c.line_to(*p)
    c.stroke()
    if not small:
        c.move_to(*out[0])
        for p in out[1:]: c.line_to(*p)
        c.close_path(); c.set_source_rgba(1, 1, 1, .8); c.set_line_width(4); c.stroke()
        c.set_source_rgb(1, 1, 1); c.arc(*top, 6, 0, 7); c.fill()
    s.flush()
    return s

def png(n):
    b = io.BytesIO(); draw(n).write_to_png(b); return b.getvalue()

d = sys.argv[1]
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
imgs = [png(n) for n in sizes]
off = 6 + 16 * len(sizes)
head = struct.pack('<HHH', 0, 1, len(sizes)); body = b''
for n, i in zip(sizes, imgs):
    head += struct.pack('<BBBBHHII', n % 256, n % 256, 0, 0, 1, 32, len(i), off + len(body)); body += i
open(d + '/openperiph.ico', 'wb').write(head + body)
open(d + '/openperiph-256.png', 'wb').write(png(256)); open(d + '/openperiph-64.png', 'wb').write(png(64)); open(d + '/openperiph-32.png', 'wb').write(png(32))
