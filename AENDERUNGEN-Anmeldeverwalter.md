# Anmeldeverwalter: Mica-Sitzung zuerst und als Vorgabe

Der Anmeldeverwalter nach dem Boot ist der **Plasma Login Manager**
(`plasma-login-manager`, `plasmalogin.service`) — der neue KDE-Greeter, der auf
diesem Rechner SDDM ersetzt. In seinem Quellcode war die Sitzungswahl **auf KDE
festgelegt**; eine kleine Änderung pinnt stattdessen **Vela** nach oben und
macht es zum Rückfall.

* Quelle: Zweig **`master`** von `invent.kde.org/plasma/plasma-login-manager`
* Commit: **`091e60301fd1802104a3ee41ed5ca6f0a6cd0875`** (Projektversion `6.8.80`)
* Installiert (Arch-Paket): **`plasma-login-manager 6.8.2-1`**
* Patch: **`plasma-login-manager-mica-session.patch`** (liegt daneben)

## Die Kette nach dem Boot

```
systemd → display-manager.service (Alias)
        → plasmalogin.service
        → Greeter (KWin Wayland + Plasma-Greeter: plasma-login.service)
        → gewählte Sitzung → /usr/share/wayland-sessions/mica.desktop
        → /usr/bin/vela-session → vela-compositor + vela-shell
```

## Was auf KDE festgelegt war

1. **Reihenfolge** — `src/frontend/settings/models/sessionmodel.cpp`
   (Zeilen 157–165 im Original): wörtlich **„Plasma first“**. Sitzungen, deren
   Dateiname mit `plasma` beginnt, wurden nach oben sortiert.
2. **Rückfall** — `src/frontend/greeter/qml/GreeterState.qml` (Zeilen 50–62):
   Die anfangs gewählte Sitzung ist `PreselectedSession` → sonst die zuletzt
   angemeldete → **sonst Index 0**. Und Index 0 war wegen (1) eben **Plasma**.

Ohne eigene Vorgabe landete man also bei KDE.

## Die Änderung

In `sessionmodel.cpp` wird „Plasma first“ zu **„Vela first“**: Sitzungen mit
Dateinamen `vela*` stehen oben. Damit ist Vela zugleich der **Rückfall**
(Index 0) — genau das gewünschte „zuerst und als Vorgabe“. Andere Sitzungen
bleiben wählbar.

Der Patch betrifft nur diese eine Stelle:

```diff
     std::sort(m_sessions.begin(), m_sessions.end(), [](const Session &a, const Session &b) {
-        // Plasma first
-        const bool aIsPlasma = QFileInfo(a.path).fileName().startsWith(QStringLiteral("plasma"));
-        const bool bIsPlasma = QFileInfo(b.path).fileName().startsWith(QStringLiteral("plasma"));
-        if (aIsPlasma && !bIsPlasma) {
+        // Vela first: it is this desktop's own session, so it leads the list and is
+        // what the greeter falls back to when nothing is preselected (index 0).
+        const bool aIsVela = QFileInfo(a.path).fileName().startsWith(QStringLiteral("vela"));
+        const bool bIsVela = QFileInfo(b.path).fileName().startsWith(QStringLiteral("vela"));
+        if (aIsVela && !bIsVela) {
             return true;
-        } else if (!aIsPlasma && bIsPlasma) {
+        } else if (!aIsVela && bIsVela) {
             return false;
         }
```

## Was das System dazu braucht

Das ist keine Quellcode-Änderung, gehört aber zur Sache — und ist hier schon so:

* Sitzungsdatei `/usr/share/wayland-sessions/mica.desktop` mit
  `Exec=/usr/bin/vela-session` und `TryExec=/usr/bin/vela-compositor`.
* `/etc/plasmalogin.conf`:

  ```ini
  [Greeter]
  PreselectedSession=mica.desktop

  [Autologin]
  User=BENUTZER
  Session=mica.desktop
  Relogin=true
  ```

* Die KDE-Sitzung ist abgeschaltet: `/usr/share/wayland-sessions/plasma.desktop`
  wurde zu `plasma.desktop.disabled` umbenannt — damit ist Vela die einzige
  Wayland-Sitzung in der Liste.

`PreselectedSession=mica.desktop` legt Mica auch dann fest, wenn zuvor eine
andere Sitzung angemeldet war; die Quelländerung sorgt für die Reihenfolge und
den Rückfall, wenn diese Konfiguration fehlt.

## Anwenden und bauen

```bash
git clone --depth 1 https://invent.kde.org/plasma/plasma-login-manager
cd plasma-login-manager
git apply "~/Dokumente/mica-desktop/plasma-login-manager-mica-session.patch"
cmake -B build -S . -DCMAKE_BUILD_TYPE=Release
cmake --build build
sudo cmake --install build
sudo systemctl restart plasmalogin.service
```

Hinweis: Der Bau braucht die **KDE-Entwicklungspakete** (u. a.
`extra-cmake-modules`, `plasma-workspace`/`kworkspace6`, `layer-shell-qt`,
`kwin`). Auf diesem Rechner sind nur die Laufzeitpakete installiert, deshalb
wurde der Patch **nicht** durch einen Bau geprüft — er benennt lediglich zwei
lokale Variablen um, weshalb das Risiko minimal ist. Der Patch ließ sich gegen
einen frischen `master`-Checkout sauber anwenden (`git apply --check` ok).

## Nicht angefasst

Der Greeter selbst läuft weiter als Plasma-Sitzung (KWin Wayland +
Plasma-Greeter) — das ist die **Anmeldeoberfläche**, nicht die Sitzung des
Benutzers. Geändert wurde nur, **welche Sitzung** angeboten wird und zuerst
kommt. Wer auch die Anmeldeoberfläche ersetzen will, müsste einen eigenen Greeter
schreiben; das ist hier nicht gemeint.
