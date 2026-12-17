# Aufgabe: Vela-Oberflächentexte übersetzen

Vela ist ein Linux-Desktop im Windows-11-Look. Du übersetzt seine Oberflächentexte
aus dem Englischen in deine Zielsprache — **selbst**, als KI, ohne Übersetzungsdienst.

## Eingabe
Eine JSONL-Datei. Jede Zeile ist ein Objekt:
`{"context": "About", "source": "Device name", "plural": false}`
- `source` = der englische Text.
- `context` = wo er vorkommt (nur als Hilfe).
- `plural` = bei `true` enthielt der Text `%n` (Ein-/Mehrzahl). Übersetze ihn trotzdem;
  die Pluralformen setzt die Montage.

## Ausgabe
Eine JSONL-Datei, **eine Zeile je Eingabezeile**, in derselben Reihenfolge:
`{"source": "<exakt derselbe Text wie in der Eingabe>", "translation": "<Übersetzung>"}`
- `source` **zeichengenau** übernehmen (auch führende/abschließende Leerzeichen, `&`, `%1`).
- Keine Zeile auslassen. Kein Text drumherum in der Datei.
- Große Dateien in mehreren Schritten schreiben (z. B. `write` für den Anfang, danach
  `cat >> datei <<'EOF' … EOF` über die Shell zum Anhängen).

## Regeln
1. **Kurz und knapp** wie in einer Systemoberfläche: Aktionen im Imperativ, Substantive
   für Bereiche. Keine höflichen Floskeln.
2. **Platzhalter bleiben**: `%1`, `%2`, `%n`, `%` unverändert an passender Stelle.
3. **Merkbuchstaben (`&`)**: Wenn im `source` ein `&` steht, muss in der Übersetzung
   wieder ein `&` vor einem Buchstaben stehen (passend verschoben). Beispiel
   `&Copy` → `&Copier`.
4. **Leerzeichen** am Anfang/Ende erhalten (z. B. `" GB (usable)"`, `" free of "`).
5. **Englisch bleiben (nicht übersetzen)**, exakt so:
   `Sticky keys`, `Toggle keys`, `Filter keys`, `Mouse keys`, `Snap`,
   `Snap left`, `Snap right`, `Task view`, `Night light`, `Widgets`;
   Eigennamen: `Vela`, `Proton`, `Proton-CachyOS (Latest)`,
   `Proton-CachyOS 10.0 (Sunset)`, `MangoHud`, `AdGuard Home`, `AdGuard DNS`,
   `Steam`, `Cloudflare`, `Quad9`;
   Kürzel/Technik: `MTU`, `IPv4`, `IPv6`, `DNS`, `MAC`, `PIN`, `USB`, `EDID`.
6. **Windows-Terminologie** der Zielsprache verwenden, wo es sie gibt
   (z. B. „Settings“ → „Paramètres“/„Configuración“/„Impostazioni“/„Einstellungen“).
7. Satzzeichen natürlich: Französisch mit schmalem Leerzeichen vor `: ; ? !`.
8. Firmen-/Produktnamen mitten im Satz nicht übersetzen.

## Zielsprachen
- `fr` → Französisch (fr_FR)
- `es` → Spanisch (es_ES)
- `it` → Italienisch (it_IT)
- `de` → Deutsch (de_DE)
