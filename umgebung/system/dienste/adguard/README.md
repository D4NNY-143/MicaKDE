# AdGuard Home – Einstellungen dieser Umgebung
#
# AdGuard Home ist kein pacman-Paket; es liegt unter /opt/AdGuardHome und
# läuft als systemd-Dienst AdGuardHome.service. Die Mica-Einstellungen
# erwarten genau diesen Pfad und die API unter http://127.0.0.1:3000.

## Installation (einmalig, mit sudo)

```sh
curl -s -S -L https://raw.githubusercontent.com/AdguardTeam/AdGuardHome/master/scripts/install.sh | sudo sh -s -- -v
sudo systemctl enable --now AdGuardHome
```

Danach http://127.0.0.1:3000 öffnen und das Admin-Konto anlegen.

## Zugangsdaten für die Mica-Einstellungen

Die Zugangsdaten (AdGuard-Panel-Login) werden **nicht** mitgeliefert – sie
sind persönlich. Unter *Datenschutz und Sicherheit → AdGuard Home* einmal
Benutzer und Passwort eintragen; Mica speichert sie in
`~/.config/mica/mica.conf` (`adguard-user`, `adguard-password`).

## Einstellungen, die hier verwendet werden

| Einstellung | Wert |
| --- | --- |
| Upstream-DNS | `tls://1.1.1.1`, `tls://1.0.0.1` (DNS-over-TLS, Cloudflare) |
| Bootstrap-DNS | `9.9.9.10`, `149.112.112.10`, `2620:fe::10`, `2620:fe::fe:10` (Quad9) |
| Filter | AdGuard DNS filter, AdAway Default Blocklist (beide aktiv) |
| Schutz | aktiviert |
| Safe Browsing / Parental | aus |

Die Filter lassen sich unter *Filter → DNS-Blocklisten* hinzufügen:

- `https://adguardteam.github.io/HostlistsRegistry/assets/filter_1.txt`
- `https://adguardteam.github.io/HostlistsRegistry/assets/filter_2.txt`

## Wichtig: AdGuard muss der Resolver sein

Mica geht davon aus, dass AdGuard Home die DNS-Auflösung des Rechners
übernimmt (127.0.0.1:53). Zeigt `/etc/resolv.conf` bzw. `resolvectl status`
noch auf den Router oder DHCP-Server, filtert AdGuard nichts. Dann die
DNS-Server des Netzwerks auf `127.0.0.1` stellen (NetworkManager:
`nmcli connection modify <name> ipv4.dns 127.0.0.1` und
`ipv4.ignore-auto-dns yes`) – vorher prüfen, dass Port 53 frei ist.
