"""Écrit src/drivers/gpu/table.rs d'après OpenRGB (GPL-2.0-or-later).
   python3 genere_gpu.py /chemin/vers/OpenRGB"""
import glob, re, sys, pathlib
R = pathlib.Path(sys.argv[1])
FAMILLES = {'DetectMSIGPUControllers': 'Msi', 'DetectEVGATuringGPUControllers': 'Evga', 'DetectGigabyteRGBFusionGPUControllers': 'Fusion',
            'DetectGigabyteRGBFusion2GPUControllers': 'Fusion2', 'DetectAsusAuraGPUControllers': 'Aura', 'DetectPalitGPUv2Controllers': 'Palit',
            'DetectZotacTuringGPUControllers': 'Zotac', 'DetectColorfulTuringGPUControllers': 'Colorful'}
ids = {m[1]: int(m[2], 16) for m in re.finditer(r'#define\s+(\w+)\s+(0x[0-9A-Fa-f]+)', (R / 'pci_ids/pci_ids.h').read_text())}
t = {}
for f in glob.glob(str(R / 'Controllers/*GPU*/**/*Detect*.cpp'), recursive=True):
    for m in re.finditer(r'^\s*REGISTER_I2C_PCI_DETECTOR\s*\(\s*"([^"]+)"\s*,\s*(\w+)\s*,\s*(\w+)\s*,\s*(\w+)\s*,\s*(\w+)\s*,\s*(\w+)\s*,\s*(0x\w+)', open(f).read(), re.M):
        nom, fn, *v = m.groups()
        v, adr = [ids.get(x) for x in v[:4]], int(v[4], 16)
        # NVIDIA seulement : les cartes AMD passent par un autre pilote. À 0x48, OpenRGB ne sait pas
        # vérifier que la puce est la bonne : on s'abstient.
        if fn not in FAMILLES or None in v or v[0] != 0x10DE or (FAMILLES[fn] == 'Fusion' and adr == 0x48):
            continue
        nom = nom.replace('iGame', 'Colorful iGame').strip()
        t.setdefault((v[1], v[2], v[3], FAMILLES[fn], adr), nom)
# Certaines cartes ont deux lignes : la signature de la puce dira laquelle est la bonne.
o = ["//! Cartes graphiques NVIDIA dont OpenRGB connaît la puce d'éclairage (GPL-2.0-or-later).",
     "//! Généré par outils/genere_gpu.py : ne pas modifier à la main.", "", "use super::{Chip::*, Model};", "", "#[rustfmt::skip]",
     "pub const CARDS: &[Model] = &["]
for (d, sv, sd, fam, a), n in sorted(t.items(), key=lambda x: (x[1], x[0])):
    o.append(f'    Model {{ dev: 0x{d:04X}, sub: (0x{sv:04X}, 0x{sd:04X}), chip: {fam}, addr: 0x{a:02X}, name: "{n}" }},')
o += ["];", ""]
p = pathlib.Path(__file__).parent.parent / 'src/drivers/gpu'
p.mkdir(exist_ok=True)
(p / 'table.rs').write_text('\n'.join(o))
print(len(t), 'lignes,', len({k[:3] for k in t}), 'cartes')
