# Dienste und Abhängigkeiten

Die Mica-Einstellungen binden Systemdienste ein, die nicht Teil der
Theme-Dateien sind. Diese Übersicht sagt, was dazugehört, was hier
mitgeliefert wird und was jeder Rechner selbst einrichten muss.

| Dienst | Paket / Quelle | Konfiguration | Automatisch? |
| --- | --- | --- | --- |
| ClamAV | `clamav` (pacman) | `/etc/clamav/clamd.conf` (On-Access), `freshclam.conf` | ja, per `setup.sh` |
| UFW | `ufw`, `ufw-extras` (pacman) | `/etc/ufw/ufw.conf`, `/etc/default/ufw` | ja, per `setup.sh` |
| AdGuard Home | manuell unter `/opt/AdGuardHome` | `/opt/AdGuardHome/AdGuardHome.yaml`, API auf 127.0.0.1:3000 | nein – Anleitung in `adguard/README.md` |
| MangoHud | `mangohud`, `lib32-mangohud` | `~/.config/MangoHud/MangoHud.conf` | ja, per `install.sh` |
| ProtonPlus | `protonplus` | – | Paket, keine Konfiguration |
| Zwischenablage | `wl-clip-persist` | Autostart-Eintrag | ja, per `install.sh` |

Die vollständige Liste der explizit installierten Pakete steht in
`../packages-explicit.txt`. **AdGuard Home fehlt dort bewusst**, weil es kein
pacman-Paket ist.

## ClamAV (Echtzeitschutz)

Die Datei `clamav/clamd-onaccess.conf` enthält die Erweiterung für
`/etc/clamav/clamd.conf`: Scan von `/home`, 20 MB pro Datei, zusätzliche
Scan-Modi. Dazu gehören die Dienste:

```sh
sudo systemctl enable --now clamav-daemon clamav-freshclam clamav-clamonacc
```

`clamav-clamonacc` braucht das Quarantäne-Verzeichnis aus dem Unit-File.
Fehlt `/root/quarantine`, startet der Dienst nicht („Failed to get realpath
of /root/quarantine“). `setup.sh` legt es an:

```sh
sudo mkdir -p /root/quarantine && sudo chmod 700 /root/quarantine
sudo systemctl restart clamav-clamonacc
```

Die Mica-Seite *Sicherheit → Virenschutz* liest den Dienststatus und das
Alter der Signaturen; `freshclam` aktualisiert sie.

## UFW

`ufw/ufw.conf` entspricht der Systemdatei mit `ENABLED=yes`. Die Vorgaben aus
`/etc/default/ufw` (eingehend `DROP`, ausgehend `ACCEPT`, IPv6 an) bleiben
unverändert. Eigene Regeln sind nicht enthalten – die Firewall-Seite von Mica
verwaltet sie über `ufw` und `pkexec`.

Aktivieren:

```sh
sudo ufw --force enable
sudo ufw status verbose
```

## MangoHud und Gaming

`install.sh` kopiert `config/MangoHud/MangoHud.conf` nach
`~/.config/MangoHud/`. Das ist das Overlay aus der Taskleisten-/Gaming-
Einrichtung: 7 Spalten, GPU/VRAM/CPU/RAM/Engine/FPS, Farben und 24 px Schrift.
`config/mica/gaming.conf` (DXVK, MangoHud, Proton-NVAPI) wird ebenfalls
installiert. `protonplus` ist nur als Paket gelistet.

## Alles auf einmal

```sh
cd umgebung
./install.sh                 # Benutzer-Konfiguration (ohne sudo)
sudo ./system/dienste/setup.sh   # Pakete, ClamAV, UFW, AdGuard-Prüfung
```

`setup.sh` ist optional und idempotent: Es installiert nur fehlende Pakete,
trägt die On-Access-Zeilen nur ein, wenn sie fehlen, und aktiviert UFW nur,
wenn es noch aus ist. AdGuard Home wird nicht automatisch installiert
(Netzwerkzugriff und DNS-Übernahme sind eine bewusste Entscheidung).
