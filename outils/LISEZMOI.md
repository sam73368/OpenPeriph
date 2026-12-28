# Outils de développement

Ils ont servi à produire `pilotes/*.toml` et les traces de `tests/reference`. Les chemins en tête de
chaque fichier sont ceux de la machine de développement : adapte-les avant de les relancer.

`revue_openrgb.cpp` ouvre chaque pilote USB d'OpenRGB sur un faux USB, choisit son mode « Direct » et lui
envoie des images codées. `analyse.py` retrouve la place de chaque couleur dans les messages, puis vérifie
sa déduction sur trois autres images. Un appareil est écarté si :

- OpenRGB indique que son mode enregistre tout seul, ou s'il envoie la commande d'enregistrement ;
- ses messages changent selon les réponses de l'appareil (le vrai appareil pourrait répondre autrement) ;
- c'est une mémoire vive, une carte graphique, un refroidissement, un stockage, un écran ou un portable.
