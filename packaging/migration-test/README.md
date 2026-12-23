# Test de migration Tauri 0.4.4 vers Freya 0.5.0

Les clés de signature de `out/keys/` sont jetables et ne doivent jamais servir ailleurs.
`out/` contient les vrais paquets Freya, construits sur cette machine (glibc 2.43 requise : ils ne valent que pour elle).

L'installation redémarre le démon : une connexion VPN active sera coupée. Fermez OpenVPN-GUI avant de commencer.
Votre mot de passe est demandé à chaque installation.

## Test 1 : le 0.4.4 se met à jour vers Freya

Terminal 1, serveur local :

```bash
cd "$HOME/Documents/Tools/OpenVPN-GUI-freya/packaging/migration-test/out/serve"
python3 -m http.server 8765 --bind 127.0.0.1
```

Terminal 2, garder une copie des réglages, installer le 0.4.4 de test (même code, seuls l'URL et la clé publique changent), puis le lancer :

```bash
cp -a "$HOME/.config/openvpn-gui" "$HOME/openvpn-gui-config.sauvegarde"
cd "$HOME/Documents/Tools/OpenVPN-GUI-freya/packaging/migration-test/out"
ls "$HOME/.config/openvpn-gui/settings.json"
sudo dpkg -i openvpn-gui_0.4.4-test_amd64.deb
NO_PROXY=127.0.0.1 openvpn-gui
```

Les anciens réglages (thème, langue, connexion automatique, badges, groupes repliés) ne sont importés que si
`settings.json` n'existe pas. S'il existe déjà (essai antérieur de l'interface Freya), renommez-le :

```bash
mv "$HOME/.config/openvpn-gui/settings.json" "$HOME/.config/openvpn-gui/settings.json.ancien"
```

Dans l'application 0.4.4, choisissez un thème et une langue différents de ceux du système, repliez un groupe,
puis acceptez la mise à jour 0.5.0 proposée par le bandeau.

Attendu :

- le terminal 1 montre `GET /latest.json` puis `GET /openvpn-gui_0.5.0_amd64.deb` ;
- l'application redémarre avec la nouvelle interface, `v0.5.0` à côté du nom ;
- thème, langue, réglages et groupes repliés sont conservés ;
- les commandes suivantes affichent `install ok installed 0.5.0`, `active`, et `deb`.

```bash
dpkg-query -W -f '${Status} ${Version}\n' openvpn-gui
systemctl is-active openvpn-gui-daemon
cat /usr/share/openvpn-gui/bundle-type
```

## Test 2 : Freya se met à jour elle-même

Le paquet `out/debug/` est la même interface avec les `debug-assertions`, seule construction qui accepte une autre URL
et une autre clé. Arrêtez le serveur du test 1, fermez l'application.

Terminal 1 :

```bash
cd "$HOME/Documents/Tools/OpenVPN-GUI-freya/packaging/migration-test/out/serve-next"
python3 -m http.server 8765 --bind 127.0.0.1
```

Terminal 2 :

```bash
cd "$HOME/Documents/Tools/OpenVPN-GUI-freya/packaging/migration-test/out"
sudo dpkg -i debug/openvpn-gui_0.5.0_amd64.deb
NO_PROXY=127.0.0.1 OPENVPN_GUI_UPDATE_URL=http://127.0.0.1:8765/latest.json OPENVPN_GUI_UPDATE_PUBKEY="$(cat keys/jetable.key.pub)" openvpn-gui
```

Acceptez la mise à jour 0.5.1. Attendu : la fenêtre de polkit, puis le redémarrage de l'application, et `0.5.1` avec :

```bash
dpkg-query -W -f '${Version}\n' openvpn-gui
```

L'application affiche encore `v0.5.0` : le paquet 0.5.1 de test contient le même binaire, seul son numéro change.
Refaites le même test en annulant la fenêtre de polkit : une boîte zenity ou kdialog doit demander le mot de passe,
puis, après annulation,
`sudo` le redemande dans le terminal. Validez trois fois à vide : le bandeau revient avec « Échec de la mise à jour »
(repassez d'abord au paquet `debug/`).

## Revenir au 0.4.4 officiel

```bash
gh release download v0.4.4 -R sylecium/OpenVPN-GUI -p openvpn-gui_0.4.4_amd64.deb -D /tmp/openvpn-gui-restore
sudo dpkg -i /tmp/openvpn-gui-restore/openvpn-gui_0.4.4_amd64.deb
```

## Reconstruire et revérifier sans root

`prepare.sh` régénère `out/` (nouvelle clé), `verify.sh` rejoue les contrôles sans toucher au système (bac à sable
dpkg, faux `pkexec`, faux démon, Xvfb sans réseau). Outils : `bwrap`, `Xvfb`, `fakeroot`, ImageMagick (`import`).
L'argument est un dossier de travail contenant `tools/bin/cargo-generate-rpm` et dont le dossier voisin `src044`
est une copie déjà construite du tag v0.4.4.

```bash
cargo install cargo-generate-rpm --version 0.21.1 --locked --root <travail>/tools
./prepare.sh <travail>
./verify.sh <travail>
```
