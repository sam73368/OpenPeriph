# OpenPeriph

*Appelée « Prisme » jusqu'à la version 1.4. Les réglages sont repris au premier démarrage.*

Une seule application pour l'éclairage et les réglages de tes périphériques PC. Elle remplace
SteelSeries GG, Razer Synapse et Logitech G HUB pour les fonctions ci-dessous.
100 % Rust, sans publicité, sans compte. OpenPeriph utilise le réseau pour deux choses : les lumières que tu
ajoutes, sur ton réseau local, et la recherche de nouvelles versions sur GitHub, une fois par jour (désactivable). La recherche
de pilotes, seulement quand tu la demandes, interroge NVIDIA, AMD, Intel et Microsoft : elle leur envoie le modèle des puces, rien d'autre. La recherche de logiciels passe par winget, de Microsoft. La télécommande, éteinte par défaut, ne répond qu'au réseau de la maison.

![OpenPeriph : le bureau, la vue d'ensemble du PC, la page du clavier et la recherche](docs/apercu.png)

## Télécharger

[**Dernière version**](https://github.com/sam73368/OpenPeriph/releases/latest) pour Windows 10 et 11, 64 bits :

- `OpenPeriph-Installation.exe` : installateur, sans droits d'administrateur.
- `OpenPeriph.exe` : version portable, rien à installer.

Les fichiers ne sont pas signés, donc Windows SmartScreen peut afficher un avertissement. Le mode `--demo` montre
toute l'application avec des appareils fictifs, sans rien envoyer au matériel.

> **Projet jeune.** Les messages envoyés sont comparés à ceux d'OpenRGB. En vrai, elle a été
> essayée sur un seul bureau : Apex 5, Arctis 5, G502 HERO, tapis Goliathus et carte mère Gigabyte. Logiciel fourni sans garantie, et sans lien avec les marques citées.

## Ce qu'elle fait

- **Ton bureau, en vrai :** l'accueil montre tes appareils avec leurs couleurs du moment. Un clic ouvre la page d'un appareil, où tout ce
  qui le concerne est réuni : couleurs, touches, petit écran, son, sensibilité, fiche. Un clic sur la table envoie une vague de lumière sur le vrai matériel.
- **Ton modèle, dessiné :** 487 modèles, dont 212 claviers : 167 avec la disposition documentée de leurs touches, les autres selon leur format. Les souris et casques suivent la
  forme de leur famille. Ce sont des dessins originaux, sans logo de marque.
- **Ta photo à la place du dessin :** prends ton appareil en photo, place les lumières dessus, et elles brillent en direct. Le fond uni
  s'efface tout seul. La photo reste sur ton PC.
- **Tes appareils en vrai :** 1 040 modèles, dont cartes mères et cartes graphiques, se montrent en photo, avec leurs zones RGB éclairées en direct. Les photos sont livrées avec
  l'appli ; elles ne sont pas sous licence GPL (voir `assets/photos/LISEZMOI.md`).
- **20 ambiances en un clic**, plus « Surprends-moi », qui en invente une nouvelle à chaque fois. La fenêtre s'accorde aux lumières.
- **Sept sections, un seul menu :** Bureau, Lumières, Manette, Son, Automatismes, Mon PC et Réglages (Ctrl + 1 à 7, onglets avec Ctrl + Tab). Un clic déplie, le suivant replie, et le menu se réduit aux icônes. Les boutons de côté de la souris, ou Alt + flèches, reviennent à la page précédente.
- **Recherche (Ctrl + K) et annulation (Ctrl + Z) :** tape « aurore », « dpi 1600 », « minuteur 10 » ou le nom d'un réglage : la page s'ouvre dessus.
- **Éclairage :** 24 effets, synchronisés sur tout le bureau. Chaque appareil peut garder ses propres couleurs, ou rester éteint. Jusqu'à 6 calques, chacun sur une
  partie du bureau ou quelques touches. Effets partageables par fichier. Mode nuit.
- **Clavier :** couleur de chaque touche, voyants Verr. Maj et micro coupé.
- **Écran OLED (Apex) :** heure, état du PC, musique en cours, spectre, profil, texte ou image.
- **Souris :** DPI, tes propres paliers sur le bouton de DPI, petites lumières du côté, fréquence, et boutons enregistrés dans la mémoire de la souris (avec copie de sécurité).
- **Manette PlayStation 5 (DualSense et Edge), par câble ou en Bluetooth :** barre lumineuse synchronisée avec tout le bureau, voyants de joueur et du micro,
  gâchettes adaptatives (8 effets réglables), vibrations tirées du son du jeu, boutons changés en touches, clics ou commandes, pavé tactile en souris,
  visée au gyroscope, batterie, mods DSX, test complet, et réglages différents par jeu. Simulé de bout en bout sur un vrai Windows, pas encore essayé sur une vraie manette.
- **Manette virtuelle, si tu l'actives :** les jeux voient une DualSense branchée par câble (gâchettes, vibrations fines, haut-parleur et micro, même en Bluetooth),
  une DualShock 4 ou une manette Xbox 360. Un bouton peut alors en devenir un autre, et le gyroscope bouger le stick droit. Il faut le pilote libre
  [usbip-win2](https://github.com/vadimgrn/usbip-win2), et [HidHide](https://github.com/nefarius/HidHide) pour cacher la vraie manette : OpenPeriph ne les contient pas
  et ne les télécharge, depuis leur page officielle, que si tu cliques.
- **Loupe :** Ctrl + molette agrandit la photo du clavier pour peindre une touche ou changer son rôle.
- **Carte mère Gigabyte :** reconnue par son modèle exact, avec ses vraies zones RGB Fusion 2 (361 modèles).
- **Carte graphique NVIDIA :** lumières de 339 modèles ASUS, Colorful, EVGA, Gainward, Gigabyte, MSI, Palit, PNY et ZOTAC, reconnues par leurs identifiants exacts. Pas encore essayé sur une vraie carte.
- **Maison :** rubans WLED, ampoules Philips Hue et lampes Govee synchronisés avec le bureau.
- **Webcam :** image en direct, luminosité, contraste, zoom, mise au point, exposition, anti-scintillement, remis au démarrage. Réglages cachés de certains modèles :
  témoin lumineux (Logitech), champ de vision (Brio, Kiyo Pro, WB7022, C310, OBSBOT Meet), HDR (Kiyo Pro, Facecam, Insta360 Link). Le témoin ne peut pas être éteint : il dit que la caméra filme.
- **Micros et enceintes :** couleurs des HyperX QuadCast et DuoCast, Razer Seiren, Leviathan et Nommo, SteelSeries Arena 7 et Logitech G560.
- **Bilan complet du PC :** plantages, disques, USB, écrans, pilotes et logiciels d'un seul coup, avec un rapport à garder ou à envoyer.
- **Plantages :** lit les journaux et les rapports d'écran bleu de Windows, nomme le pilote en cause et propose de remettre l'ancien.
- **Disques :** usure, température, secteurs abîmés, et un message avant la panne.
- **Écrans :** luminosité, contraste, entrée vidéo (DDC/CI) et fréquence, depuis l'appli, une touche ou une routine.
- **USB :** une carte du PC, de ses concentrateurs et de chaque appareil, avec la vitesse de chaque fil ; ce qui tourne au ralenti et ce qui se déconnecte tout seul.
- **Ménage :** fichiers inutiles, restes de SteelSeries GG, Synapse et G HUB, et ce qui prend de la place.
- **Copier du texte à l'écran :** encadre une image ou un message, le texte est copié. Le lecteur est celui de Windows, sur le PC.
- **Logiciels :** toutes les mises à jour en un clic, par winget, et la liste de ce qui se lance avec Windows.
- **Routines :** « quand Discord s'ouvre, le son passe sur le casque ». Programme, heure, appareil branché, verrouillage, absence.
- **Tests du matériel :** pixels morts, double clic fantôme, fréquence réelle de la souris, touches muettes.
- **Télécommande :** lumières, volume et profils depuis un téléphone du même Wi-Fi, avec un QR code. Éteinte par défaut.
- **Sauvegarde complète :** tous les réglages dans un seul fichier.
- **Extinction avec le PC :** à l'arrêt, en veille et au verrouillage.
- **Jeux en direct :** Counter-Strike 2, Dota 2, League of Legends et jeux compatibles SteelSeries GameSense.
- **Casque (Arctis 5) :** deux oreilles synchronisées entre elles et avec le bureau, égaliseur de la puce du casque, retour de voix, aide et test du son 3D.
- **Audio :** volume des appareils et des applications, une sortie par application, appareil par défaut, test du micro.
- **Pilotes :** compare chaque appareil du PC aux dernières versions de NVIDIA, d'AMD (chipset et Radeon) et d'Intel, au catalogue complet de
  Microsoft et à Windows Update. Un pilote n'est proposé que s'il nomme ton appareil exact. Les installateurs de NVIDIA et d'Intel sont
  vérifiés (signature du fabricant) avant de s'ouvrir ; ceux d'AMD se prennent sur sa page. Les BIOS et micrologiciels ne sont jamais installés.
- **Mon PC :** processeur, mémoire, carte graphique NVIDIA, réseau, disques.
- **Touches et macros :** clique sur une touche du clavier dessiné, comme dans PowerToys. Elle peut en devenir une autre, lancer une commande
  (éteindre toutes les lumières, par exemple), écrire un texte, ouvrir un programme ou jouer une
  suite enregistrée. Coupé en plein écran, sauf si tu l'autorises.
- **Testeur de touches :** montre en direct les touches enfoncées et tout ce que le clavier envoie, même les touches spéciales de la marque.
- **Alertes :** minuteur, application qui clignote dans la barre des tâches, processeur, mémoire ou carte graphique au-dessus d'une limite.
- **Raccourcis :** combinaisons actives partout dans Windows.
- **Logiciels en conflit :** OpenPeriph propose de fermer de force SteelSeries GG, Synapse, G HUB et d'autres, ou le fait seul au
  démarrage si tu l'actives. Rien n'est désinstallé.
- **Mises à jour :** OpenPeriph signale une nouvelle version et l'installe si tu acceptes.
- **Profils :** changement automatique selon le jeu ouvert, partage par fichier.

## Appareils

| Appareil | Éclairage | Autres réglages |
|---|---|---|
| SteelSeries Apex 5, 7, 7 TKL, Pro, Pro TKL 2023 et Gen 3 | touche par touche | écran OLED (Apex 5, 7 et Pro de première génération) |
| SteelSeries Arctis 5 | gauche et droite | égaliseur 5 bandes, retour de voix |
| SteelSeries QcK Prism | 2 zones | |
| Logitech G : 11 souris vérifiées, plus tout modèle qui suit le protocole HID++ 2.0, par câble ou récepteur | par zone ou par touche | DPI, fréquence, boutons |
| Manettes PlayStation DualSense et DualSense Edge | barre lumineuse et voyants | gâchettes, vibrations, boutons, pavé, gyroscope |
| Cartes mères Gigabyte (puces 048D:8297 et 048D:5702) | zones de chaque modèle | |
| Cartes graphiques NVIDIA, 339 modèles de 9 marques | 1 ou 5 zones | |
| Razer Chroma (177 modèles, dont Goliathus et Firefly) | par lumière | DPI de 52 souris, fréquence de la plupart |
| 299 autres modèles : Corsair, ASUS, HyperX, Cooler Master, Roccat, SteelSeries… (`pilotes/`) | par lumière ou par touche | |
| Micros : HyperX QuadCast S, QuadCast 2 S et DuoCast, Razer Seiren Emote et Seiren V3 Chroma | par lumière | volume et coupure par Windows |
| Enceintes : SteelSeries Arena 7, Razer Leviathan V2 et V2 X, Nommo Chroma et Pro, Logitech G560 | par lumière | |
| Toute webcam reconnue par Windows, dont Logitech C920 | témoin lumineux (Logitech) | image, zoom, mise au point ; voir plus haut |
| Tout appareil à la norme LampArray (éclairage dynamique de Windows) | par lumière | |
| WLED, Philips Hue, Govee (contrôle LAN) | par lumière, par ampoule, par lampe | |

Les protocoles sont portés d'OpenRGB, d'OpenRazer et de libratbag. Les tests comparent, octet par octet,
l'éclairage d'OpenPeriph à ce qu'envoie le vrai code d'OpenRGB branché sur un faux USB (`tests/reference`).
Le DPI des souris Razer suit le code d'OpenRazer, relu mais pas exécuté. L'égaliseur de l'Arctis 5 vient de deux
projets qui le décrivent sans l'avoir confirmé sur un casque. Arena 7, Seiren V3 Chroma et réglages cachés des webcams :
messages relus dans des projets ouverts (`pilotes/enceintes-micros.toml`, `src/webcam.rs`), sans comparaison possible. **Les autres
modèles du tableau n'ont pas été essayés en vrai.**

### Écarts voulus avec OpenRGB

Sur les Logitech récents, OpenRGB demande de garder l'extinction des zones et règle les délais de veille.
OpenPeriph ne fait ni l'un ni l'autre, pour ne rien laisser dans l'appareil.

Sur l'Arctis 5, OpenRGB applique une oreille, puis l'autre. OpenPeriph envoie les mêmes messages, mais prépare les deux
oreilles avant de les appliquer d'un coup, comme SteelSeries GG le fait sur le GameDAC (relevé par
[gamedacctl](https://github.com/AndreasDellrud/gamedacctl)). Il attend aussi les réponses du casque entre deux images.
Ce regroupement n'a pas été confirmé sur un vrai casque : « Une oreille à la fois » rend l'ordre d'OpenRGB.

Pas pris en charge : surround DTS (logiciel sous licence ; Windows Sonic le remplace), température
du processeur (exige un pilote au cœur de Windows), RGB de la mémoire vive
(bus SMBus, risque réel d'abîmer le matériel), refroidissement (les mêmes commandes règlent la pompe),
lumières des écrans et des portables d'autres marques.

## Précautions

- **Rien n'est envoyé sans accord.** Au premier lancement, OpenPeriph regarde seulement. Chaque appareil passe
  par un essai de 6 secondes, et n'est géré qu'ensuite si tu confirmes. Exception : une manette PS5 sert tout de suite, car rien
  de ce qu'elle reçoit n'est gardé une fois éteinte.
- **Garde-fou (`guard.rs`).** Chaque message doit figurer dans une liste courte de commandes sans mémoire
  permanente, et être déclaré par l'appareil dans son descripteur HID. Sinon, il est bloqué.

- Les couleurs restent en mémoire vive. Rien n'est écrit dans la mémoire permanente du clavier, de la carte mère ni de la carte graphique.
- Carte graphique : OpenPeriph passe par le pilote NVIDIA déjà installé. Il lit la puce d'éclairage pour confirmer que c'est la bonne,
  puis n'écrit que dans ses registres de couleur : ni ventilateurs, ni fréquences, ni tensions.
- Une souris Razer garde le DPI et la fréquence que tu choisis. OpenPeriph les envoie seulement quand tu les changes,
  une fois le geste terminé, et jamais si la souris a déjà la bonne valeur.
- Manette cachée par HidHide (ZerkSense5 le fait) : OpenPeriph le dit, et s'ajoute aux programmes autorisés seulement si tu cliques.
- Mode automatique de la manette : OpenPeriph demande à pcgamingwiki.com ce que chaque jeu sait faire, une fois par mois. Seul le nom ou le
  numéro Steam du jeu est envoyé.
- Manette virtuelle : éteinte tant que tu ne la choisis pas. Sa prise n'écoute que sur ton ordinateur (`127.0.0.1`), jamais sur le réseau.
  Les installateurs d'usbip-win2 et de HidHide viennent de GitHub ; leur empreinte et leur signature sont vérifiées, puis ils s'ouvrent devant toi.
  Un jeu ne peut pas écrire dans la mémoire de la manette par ce chemin.
- Pont Hue : la clé et l'empreinte du certificat restent dans `%APPDATA%\OpenPeriph`. Un autre appareil à la même
  adresse est refusé. À la fermeture, chaque lampe retrouve son état.
- La mémoire de la souris n'est écrite que sur demande confirmée, après une copie de l'ancien contenu
  dans `%APPDATA%\OpenPeriph\sauvegardes`, puis relue pour vérifier.
- Les effets « Réactif » et « Ondes de frappe » lisent l'état des touches seulement quand ils sont affichés. Rien n'est gardé.
- **Fermer un autre logiciel.** Seuls les programmes de la liste de `src/conflits.rs` peuvent être fermés, après
  confirmation. Certains tournent comme services de Windows : OpenPeriph demande alors l'accord d'un administrateur, le
  temps de cette action seulement. Ne ferme rien pendant la mise à jour d'un appareil.
- **Macros.** OpenPeriph n'écoute le clavier que s'il existe une touche reprogrammée, ou quand la page « Touches et macros »
  est ouverte au premier plan. Le testeur lit aussi les messages bruts des claviers, sans rien leur envoyer.
  Les frappes ne sont ni gardées ni envoyées. En plein écran, l'écoute s'arrête, et le plein écran est relu avant chaque
  frappe envoyée. Un jeu en fenêtre n'est pas reconnu. Certains jeux en ligne interdisent les macros.
- **Pilotes.** OpenPeriph n'en télécharge aucun lui-même : Windows Update le fait et vérifie la signature. Rien ne s'installe sans ton accord, puis
  celui d'un administrateur. Un point de restauration est demandé avant. Un pilote plus ancien que le tien n'est jamais proposé, et un micrologiciel
  ou un BIOS n'est jamais installé par OpenPeriph.
- **Alertes d'application.** OpenPeriph lit le nom du programme dont le bouton clignote, jamais le contenu d'une notification.
  Une application qui affiche une notification sans faire clignoter son bouton ne déclenche rien.
- **Ménage.** Rien ne s'efface avant que la liste ait été montrée et confirmée. Les liens ne sont jamais suivis, et le cache
  d'un navigateur ouvert est laissé. Les restes d'un logiciel vont à la corbeille, et seulement s'il n'est plus installé.
- **Écrans.** Quatre réglages seulement peuvent être envoyés : luminosité, contraste, volume et entrée. Une fréquence se teste
  15 secondes, puis l'ancienne revient si personne ne confirme.
- **Plantages et disques.** Tout est en lecture seule. La lecture complète demande un administrateur, parce que Windows lui réserve
  les rapports d'écran bleu.
- **Mises à jour.** OpenPeriph ne parle qu'à GitHub, en HTTPS, et refuse un fichier dont l'empreinte SHA-256 diffère de celle
  donnée par GitHub. L'exécutable n'a pas de signature numérique : la confiance repose sur le compte GitHub du projet.

## Publier une version

1. Mettre le projet dans un dépôt GitHub **public** (sans compte, OpenPeriph ne peut pas lire un dépôt privé).
2. Changer `version` dans `Cargo.toml` et les trois numéros dans `installateur/openperiph.nsi`, puis lancer `cargo check` pour `Cargo.lock`.
3. Pousser une étiquette du même numéro : `git tag v1.23.0 && git push origin v1.23.0`. Ou, sur GitHub, créer une version
   avec cette étiquette en cochant « pre-release » : les fichiers s'y ajoutent tout seuls, puis elle devient la dernière.

GitHub compile, teste, puis publie `OpenPeriph.exe` et `OpenPeriph-Installation.exe`. Une copie compilée là-bas sait où chercher
ses mises à jour. Pour une autre copie, écrire `nom/depot` dans Réglages.

## Compiler

Avec [Rust](https://rustup.rs) installé sous Windows :

```
cargo test
cargo build --release
```

Le programme se trouve dans `target\release\openperiph.exe`. Sur GitHub, le fichier
`.github/workflows/compiler.yml` le compile tout seul à chaque envoi.

Installateur (facultatif, avec NSIS) :
`makensis /DEXE=..\target\release\openperiph.exe installateur\openperiph.nsi`

Options : `--demo` (appareils fictifs), `--demarrage` (démarre caché).

## Organisation du code

```
src/
  main.rs            démarrage
  jeux.rs            jeux en direct : serveur local, GameSense, CS2, Dota 2, LoL
  logiciels.rs       mises à jour par winget, programmes au démarrage
  routines.rs        « quand… alors… »
  telecommande.rs    page servie au téléphone (assets/telecommande.html)
  copie.rs           sauvegarde complète
  sante.rs           plantages (journaux, rapports d'écran bleu) et état des disques
  ecran.rs           luminosité, contraste, entrée et fréquence des écrans
  webcam.rs          réglages cachés de certaines webcams
  usb.rs             arbre USB, vitesses et coupures
  menage.rs          fichiers inutiles, restes de logiciels, place prise
  bilan.rs           bilan complet et rapport
  lire.rs            copier du texte à l'écran
  palette.rs         couleurs tirées d'une image
  engine.rs          moteur : images, appareils, surveillance (un fil par appareil)
  effects.rs         les effets, en fonctions pures
  ambiances.rs       ambiances toutes prêtes et « Surprends-moi »
  device.rs          trait Device, commun à tous les appareils
  guard.rs           garde-fou : liste des commandes permises
  transport.rs       USB HID réel ou simulé
  alerts.rs          alertes et minuteur
  keymap.rs          un code, un nom et une place pour chaque touche
  sonde.rs           testeur de touches
  macros.rs          touches reprogrammées et macros (décisions seulement)
  pilotes.rs         appareils du PC, fabricants et mises à jour de pilotes
  update.rs          mises à jour depuis GitHub
  http.rs            petit client HTTP et TLS
  clavier.rs         disposition des touches de chaque clavier, d'après ses lumières
  formes.rs          forme de chaque souris, casque et tapis
  photos.rs          photos prises par l'utilisateur
  modeles.rs         paquet de photos des modèles
  sources.rs         pilotes chez NVIDIA, AMD, Intel et dans le catalogue Microsoft
  conflits.rs        logiciels qui commandent les mêmes appareils
  config.rs          réglages et profils (TOML)
  oled.rs            pages de l'écran du clavier
  media.rs           webcam et volumes
  tray.rs            icône près de l'horloge
  drivers/           logitech.rs, steelseries.rs, gigabyte.rs, gpu/, razer/, lamparray.rs (norme),
                     fichier.rs (pilotes par fichier), reseau.rs (WLED, Hue, Govee)
  manette/           DualSense : messages, gâchettes, vibrations, boutons, gyroscope, mods DSX
  manette/virtuel/   manettes virtuelles : prise USB/IP locale, trois appareils, son Opus
  platform/          win.rs, materiel.rs, manette.rs et lire.rs (Windows), other.rs (développement sous Linux)
  ui/                mod.rs, barre.rs (navigation), bureau.rs (accueil et ambiances), appareil.rs (page d'un appareil), catalogue.rs, recherche.rs, pages.rs, atelier.rs (calques), touches.rs, alertes.rs, maj.rs, casque.rs, extra.rs,
                     reseau.rs, draw.rs, widgets.rs
pilotes/             un fichier par marque, et exemple.txt
assets/rendu/        modèles 3D (Blender, en Python) des souris, casques et du bureau
outils/              bancs de comparaison avec OpenRGB
```

## Ajouter un appareil

1. Roue dentée, puis **Diagnostic** : noter l'identifiant (`VID:PID`) et l'interface.
2. Trouver le protocole dans OpenRGB, ou capturer le trafic du logiciel officiel avec Wireshark et USBPcap.
3. Appareil simple : copier `pilotes/exemple.txt` en `.toml` dans `%APPDATA%\OpenPeriph\pilotes` et le remplir. Rien à compiler.
4. Sinon, écrire un pilote qui implémente `Device`, et l'ajouter au `catalog()` de sa marque.
5. Écrire un test avec `Sim` qui vérifie les octets envoyés.

## Licence et remerciements

GPL-3.0-or-later. Pilotes portés d'[OpenRGB](https://openrgb.org) (Adam Honse, Eric Samuelson,
Florian Heilmann, Joseph East, Filipe S., Morgan Guimard, Edbgon, Chris M. et contributeurs, GPL-2.0-or-later),
qui s'appuie sur [OpenRazer](https://openrazer.github.io), et de
[libratbag](https://github.com/libratbag/libratbag) (MIT). Arctis 5 : protocole décrit par
[Linux-Arctis-Manager](https://github.com/elegos/Linux-Arctis-Manager) (GPL-3.0) et openSteel (MIT).
Images des appareils : rendus 3D originaux (`assets/rendu`).
Webcams : [cameractrls](https://github.com/soyersoyer/cameractrls) (GPL-3.0), lente, open-360-link et meet4k. Son par application : [EarTrumpet](https://github.com/File-New-Project/EarTrumpet) (MIT).
Manette : port en Rust de [ZerkSense5](https://github.com/florinp93/ZerkSense5) (florinp93, MIT, texte dans `assets/ZerkSense5-LICENCE.txt`),
qui s'appuie sur [DS5Dongle](https://github.com/awalol/DS5Dongle) (awalol) et [GP2040-CE](https://github.com/OpenStickCommunity/GP2040-CE).
Son de la manette : Opus, en Rust par [unsafe-libopus](https://crates.io/crates/unsafe-libopus) (BSD, texte dans `assets/Opus-LICENCE.txt`).
Carte mère : pilote OpenRGB de jackun et megadjc. Cartes graphiques : pilotes et accès NVAPI d'OpenRGB. Écran OLED : protocole documenté par apex-tux.
Polices : Bricolage Grotesque, Inter et JetBrains Mono (OFL 1.1). Icônes : Lucide (ISC).
