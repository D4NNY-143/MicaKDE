# Task: translate Mica's interface texts

Mica is a Linux desktop in the Windows 11 style. You translate its interface
texts from English into your target language — **yourself**, as an AI, without
a translation service.

## Input
A JSONL file. Each line is an object:
`{"context": "About", "source": "Device name", "plural": false}`
- `source` = the English text.
- `context` = where it appears (for reference only).
- `plural` = when `true`, the text contained `%n` (singular/plural). Translate it
  anyway; the assembly sets the plural forms.

## Output
A JSONL file, **one line per input line**, in the same order:
`{"source": "<exactly the same text as in the input>", "translation": "<translation>"}`
- Copy `source` **character for character** (including leading/trailing spaces, `&`, `%1`).
- Do not skip a line. No extra text in the file.
- Write large files in several steps (e.g. `write` for the beginning, then
  `cat >> file <<'EOF' … EOF` through the shell to append).

## Rules
1. **Short and concise**, as in a system interface: actions in the imperative,
   nouns for areas. No polite filler.
2. **Keep placeholders**: `%1`, `%2`, `%n`, `%` unchanged in a suitable place.
3. **Mnemonics (`&`)**: if the `source` contains an `&`, the translation must
   again have an `&` before a letter (moved appropriately). Example
   `&Copy` → `&Copier`.
4. **Preserve spaces** at the start/end (e.g. `" GB (usable)"`, `" free of "`).
5. **Remain English (do not translate)**, exactly as follows:
   `Sticky keys`, `Toggle keys`, `Filter keys`, `Mouse keys`, `Snap`,
   `Snap left`, `Snap right`, `Task view`, `Night light`, `Widgets`;
   proper names: `Mica`, `Proton`, `Proton-CachyOS (Latest)`,
   `Proton-CachyOS 10.0 (Sunset)`, `MangoHud`, `AdGuard Home`, `AdGuard DNS`,
   `Steam`, `Cloudflare`, `Quad9`;
   abbreviations/technical terms: `MTU`, `IPv4`, `IPv6`, `DNS`, `MAC`, `PIN`, `USB`, `EDID`.
6. **Use the target language's Windows terminology** where it exists
   (e.g. "Settings" → "Paramètres"/"Configuración"/"Impostazioni"/"Einstellungen").
7. Natural punctuation: French with a narrow no-break space before `: ; ? !`.
8. Do not translate company/product names in the middle of a sentence.

## Target languages
- `fr` → French (fr_FR)
- `es` → Spanish (es_ES)
- `it` → Italian (it_IT)
- `de` → German (de_DE)
