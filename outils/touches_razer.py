"""Range la sortie de touches_razer.cpp dans src/drivers/razer/touches.txt."""
import re, sys
devs, cur = {}, None
for line in open(sys.argv[1], encoding='utf-8'):
    p = line.rstrip('\n').split('|')
    if p[0] == 'D': cur = devs[p[1]] = {'n': int(p[4]) * int(p[5]), 'k0': {}, 'k1': {}, 'z': {}}
    elif p[0] == 'Z':
        n = int(p[2]) * int(p[3])
        if p[1] not in ('Keyboard', 'Keypad', 'Void'):
            for i in range(n): cur['z'][int(p[4]) + i] = p[1] + (f' {i + 1}' if n > 1 else '')
    else: cur['k' + p[0][1]][int(p[1])] = p[2].removeprefix('Key: ')
known = set(re.findall(r'pid: 0x([0-9A-F]{4})', open('src/drivers/razer/table.rs').read()))
same = {}
for pid, d in devs.items():
    if pid not in known: continue
    cells = {**d['k1'], **d['k0'], **{i: n for i, n in d['z'].items() if i < d['n']}}
    if cells: same.setdefault(';'.join(f'{i}={n.replace(";", "PV")}' for i, n in sorted(cells.items())), []).append(pid)
with open('src/drivers/razer/touches.txt', 'w', encoding='utf-8') as f:
    f.write("# Nom de chaque lumière, relevé en faisant tourner le code d'OpenRGB (GPL-2.0-or-later).\n# Généré par outils/touches_razer.py, ne pas modifier à la main.\n")
    for cells, pids in same.items(): f.write(','.join(pids) + '|' + cells + '\n')
print(len(same), sum(map(len, same.values())))
