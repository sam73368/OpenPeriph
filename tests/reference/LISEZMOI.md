# Traces de référence

Octets envoyés par le **vrai code d'OpenRGB** (C++, GPL-2.0-or-later), compilé sans modification et
branché sur un faux USB. Les tests d'OpenPeriph exigent les mêmes octets.

| Fichier | Contenu | Produit par |
|---|---|---|
| `openrgb.txt` | SteelSeries, Razer, Gigabyte, Logitech G502 | `outils/banc_openrgb.cpp` |
| `normes.txt` | Logitech récents (HID++ 2.0) et norme LampArray | `outils/banc_normes.cpp` |
| `marques.txt` | une fiche par pilote de `pilotes/*.toml` | `outils/revue_openrgb.cpp`, puis `analyse.py` et `genere_pilotes.py` |
| `gpu.txt` | les 8 familles de puces des cartes graphiques NVIDIA | `outils/banc_gpu.cpp` |

Dans `gpu.txt`, chaque ligne est `w adresse registre valeur`, avec `-` quand les octets partent sans registre.

Format : `= appareil`, `# étape`, puis `w` (écriture) ou `f` (« feature »), taille, octets sans les zéros de fin.

`faux-pont-*.cle` et `.cert` : clés sans valeur, créées pour le faux pont Hue des tests.

`dualsense.txt` vient du vrai code de ZerkSense5 (`outils/banc_dualsense`) : gâchettes (`g`), mods DSX (`d`), messages
Bluetooth (`b`, `v`), boutons (`l`), vibrations tirées du son (`h`) et gyroscope (`y`).
