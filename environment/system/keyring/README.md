# Password storage (Secret Service)

Apps such as **Discord**, Chrome, Brave and VS Code do not store passwords
themselves: they use the desktop's Secret Service
(`org.freedesktop.secrets`, libsecret). Mica's session starts the store chosen
in `~/.config/mica/mica.conf`:

| `secret-backend` | Daemon | Package |
| --- | --- | --- |
| `gnome` (this environment's default) | `gnome-keyring-daemon` | `gnome-keyring` |
| `kwallet` (Mica's fallback) | `ksecretd` / `kwalletd6` | `kwallet` |

The session's compatibility layer (`source/session/credential-compat`) starts
the daemon through a user unit, verifies that it really owns
`org.freedesktop.secrets`, and reports the result in Settings → System →
**Password storage** and in `$XDG_RUNTIME_DIR/mica-credential-compat.status`.

## Installation

```sh
# 1. The daemon (environment/install.sh warns if it is missing)
sudo pacman -S --needed gnome-keyring

# 2. Unlock the login keyring with the password typed at the greeter
sudo environment/system/keyring/install-keyring-pam.sh
```

The installer detects the running display manager. Plasma Login Manager
(`plasmalogin`) already ships the keyring PAM lines: with `gnome-keyring`
installed it needs no edit at all. greetd and SDDM get the lines added to their
PAM service. To choose explicitly:

```sh
sudo environment/system/keyring/install-keyring-pam.sh --pam-service sddm
sudo environment/system/keyring/install-keyring-pam.sh --pam-service plasmalogin
```

Then log out and back in once. `mica.conf` already contains
`secret-backend=gnome`; to switch to KWallet, change the key in Settings →
System → Password storage (or edit `mica.conf`) and log in again. Nothing is
migrated between the two stores.

## Check

```sh
busctl --user status org.freedesktop.secrets
cat "$XDG_RUNTIME_DIR/mica-credential-compat.status"     # ok, limited, missing, conflict, unverified, failed
systemctl --user status mica-gnome-keyring-compat.service
```

Settings → System → Password storage shows the same state.

## Autologin: kein Passwort, keine Abfrage

Bei Autologin (Plasma Login, greetd `[initial_session]`) gibt es kein
Login-Passwort für PAM. Dafür gibt es den Keyring mit **leerem Passwort**:
unverschlüsselt gespeichert, aber ohne jede Abfrage. Das richtet ein:

```sh
environment/system/keyring/setup-passwordless.sh
```

Das Skript läuft als normaler Benutzer in der Mica-Sitzung und

- setzt `secret-backend=gnome` in `~/.config/mica/mica.conf`;
- startet GNOME Keyring über einen Drop-in mit `--login` und leerem Passwort;
- maskiert die Verteilungssockets und kommentiert die Keyring-Zeilen in der
  PAM-Datei des Login-Managers, damit kein gesperrter Daemon dazwischenkommt;
- prüft, dass ein Testgeheimnis ohne Abfrage gespeichert und gelesen wird.

**Sicherheit:** `~/.local/share/keyrings/login.keyring` liegt dann unverschlüsselt
auf der Platte. Wer dein Home lesen kann, liest alle Geheimnisse. Das ist nur
sinnvoll, wenn Autologin ohnehin jedem am Rechner den Zugang erlaubt.

Zurück zu einem verschlüsselten Keyring: Drop-in
`~/.config/systemd/user/mica-gnome-keyring-compat.service.d/autologin.conf`
löschen, `systemctl --user unmask gnome-keyring-daemon.socket
gnome-keyring-daemon.service`, `/etc/pam.d/plasmalogin*` entfernen (die
Herstellerdateien in `/usr/lib/pam.d/` gelten dann wieder) und
`~/.local/share/keyrings/login.keyring` löschen — dabei gehen die gespeicherten
Geheimnisse verloren.

## Troubleshooting

- **`limited`**: KWallet's native API is running, but no Secret Service daemon
  owns the name. Choose GNOME Keyring or install `kwallet`'s `ksecretd`.
- **`conflict`**: another desktop's password store owns
  `org.freedesktop.secrets` (for example after switching from Plasma/GNOME
  without logging out). Log out and back in.
- **`missing`**: the chosen daemon is not installed. Install the package from
  the table above.
- **Discord still asks every time**: check that the PAM lines are present
  (`grep pam_gnome_keyring /etc/pam.d/greetd`) and that the app sees the
  Secret Service. Electron apps can be started with
  `--password-store=gnome-libsecret` if their own detection fails.

The compatibility layer never copies, reads or migrates password files. See
`source/session/credential-compat/README.md` for its exact behavior.
