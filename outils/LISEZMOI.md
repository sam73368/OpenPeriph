# Outils de développement

Ils ont servi à produire `pilotes/*.toml` et les traces de `tests/reference`. Les chemins en tête de
chaque fichier sont ceux de la machine de développement : adapte-les avant de les relancer.

`revue_openrgb.cpp` ouvre chaque pilote USB d'OpenRGB sur un faux USB, choisit son mode « Direct » et lui
envoie des images codées. `analyse.py` retrouve la place de chaque couleur dans les messages, puis vérifie
sa déduction sur trois autres images. Un appareil est écarté si :

- OpenRGB indique que son mode enregistre tout seul, ou s'il envoie la commande d'enregistrement ;
- ses messages changent selon les réponses de l'appareil (le vrai appareil pourrait répondre autrement) ;
- c'est une mémoire vive, une carte graphique, un refroidissement, un stockage, un écran ou un portable.

`genere_gpu.py` écrit la table des cartes graphiques (`src/drivers/gpu/table.rs`) et `genere_cartes_meres.py` les zones
des cartes mères Gigabyte (`src/drivers/gigabyte_zones.txt`), à partir d'une copie d'OpenRGB. `banc_gpu.cpp` branche les
vrais contrôleurs d'OpenRGB sur un faux bus et note ce qu'ils écrivent.

`banc_dualsense/` fait tourner le vrai code de ZerkSense5 avec .NET 8. Y copier, depuis `Core/`, StateData, Crc, Triggers,
GyroAim, InputMapper, HapticsMixer, AudioHaptics, DsxServer, RumbleEngine et UsbDescriptors, plus un `Bt.cs` avec l'interface
`IController` et la classe `StateRepeats` de DualSenseBt.cs, puis `dotnet run > tests/reference/dualsense.txt`.

`banc_usb/` fait de même avec son serveur USB/IP. Y copier UsbIpServer, UsbDescriptors, VirtualDualSense, VirtualDualShock4,
VirtualXbox360, StateData et AudioBridge, plus un `Controller.cs` avec l'interface `IController` ; enlever les deux appels à
`timeBeginPeriod` sous Linux. La première ligne du fichier de référence (`pc nom`) donne le nom de l'ordinateur du banc.
