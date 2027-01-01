"""Écrit src/drivers/gigabyte_zones.txt d'après OpenRGB (GPL-2.0-or-later) : les zones de chaque carte mère.
   python3 genere_cartes_meres.py /chemin/vers/OpenRGB"""
import re, sys, pathlib
t = (pathlib.Path(sys.argv[1]) / 'Controllers/GigabyteRGBFusion2USBController/GigabyteFusion2USB_Devices.cpp').read_text()
IDX = {**{f'LED{i}': i - 1 for i in range(1, 12)}, 'HDR_D_LED1': 5, 'HDR_D_LED2': 6}
zones = {}
for m in re.finditer(r'gb_fusion2_zone (\w+)\s*=\s*\{\s*(\w+)\s*,[^"}]*"([^"]*)"', t):
    zones[m[1]] = (IDX.get(m[2]), m[3])
plans = {m[1]: [zones[z] for z in re.findall(r'&(\w+)', m[2])] for m in re.finditer(r'gb_fusion2_layout (\w+)\s*=\s*\{([^}]*)\}', t)}
appareils = {m[1]: (m[2], m[3], m[4]) for m in re.finditer(r'gb_fusion2_device (\w+)\s*=\s*\{\s*&(\w+),\s*0x\w+,\s*(\d)[^"]*"([^"]+)"', t)}
listes = {m[1]: re.findall(r'&(\w+)', m[2]) for m in re.finditer(r'gb_fusion2_device\*\s*(?:const\s*)?(\w+)\[\]\s*=\s*\{([^}]*)\}', t)}
carte_de = {}
for nom, l in listes.items():
    if not re.search('8297|5702', nom): continue
    for d in l:
        plan, puce, carte = appareils[d]
        z = plans[plan]
        # Les puces prises en charge n'ont que huit sorties.
        # Certaines cartes ont une deuxième puce : OpenPeriph commande la première.
        if carte.startswith('GENERIC') or puce != '0' or any(i is None or i > 7 for i, _ in z): continue
        if len(z) > len(carte_de.get(carte, [])): carte_de[carte] = z
par = {}
for carte, z in carte_de.items(): par.setdefault(';'.join(f'{i}={n}' for i, n in z), set()).add(carte)
o = ['# Zones des cartes mères Gigabyte (puces IT8297 et IT5702), tirées d\'OpenRGB. Généré par outils/genere_cartes_meres.py.']
o += [f'{z}|{",".join(sorted(c))}' for z, c in sorted(par.items())]
(pathlib.Path(__file__).parent.parent / 'src/drivers/gigabyte_zones.txt').write_text('\n'.join(o) + '\n')
print(list(listes), sum(map(len, par.values())), 'cartes', len(par), 'dispositions', sorted({n for z in par for n in re.findall(r'=([^;]+)', z)}))
