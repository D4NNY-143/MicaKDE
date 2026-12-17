# Languages: English, French, Spanish, German, Italian

Mica is now translated into **five languages**. English is the language in the
source (`qsTr`/`tr`), and the other four are Qt translations alongside it,
built into the programs.

## What changed

* **French** and **Spanish** are **new** — for all programs.
* **Italian** was incomplete (including 293 open texts in Settings and 66 in
  the shell) and is now **complete**.
* **German** was complete; it was aligned with the shared terminology rule.
* The **language selector** (Settings › Time & language › **Mica language**)
  now offers all four translations alongside "Same as the system".

## Where the catalogs live

One catalog per program per language (`<program>_<language>.ts`, compiled to
`<program>_<language>.qm` and embedded in the program):

| Program | Catalog(s) | Messages |
|---|---|---|
| `mica-settings` | `settings/i18n/mica-settings_{de,fr,es,it}.ts` | 1047 |
| `mica-shell` | `shell/i18n/mica-shell_{de,fr,es,it}.ts` | 464 |
| `mica-files` | `explorer/i18n/mica-files_{de,fr,es,it}.ts` | 277 |
| `mica-lock` | `lock/i18n/mica-lock_{de,fr,es,it}.ts` | 3 |
| `mica-polkit-prompt` | `polkit/i18n/mica-polkit-prompt_{de,fr,es,it}.ts` | 14 |

That makes **1805 texts per language**, 4 languages = 7220 translations.

## The rule: English stays English

Intentionally English terms are **never translated** in any language. The list
is available in two places — when creating (`KEEP`) and when merging — and
covers:

* **Windows features:** `Sticky keys`, `Toggle keys`, `Filter keys`,
  `Mouse keys`, `Snap`, `Snap left`, `Snap right`, `Task view`, `Night light`,
  `Widgets`
* **Proper names:** `Mica`, `Proton`, `Proton-CachyOS (Latest)`,
  `Proton-CachyOS 10.0 (Sunset)`, `MangoHud`, `AdGuard Home`, `AdGuard DNS`,
  `Steam`, `Cloudflare`, `Quad9`
* **Abbreviations/technical terms:** `MTU`, `IPv4`, `IPv6`, `DNS`, `MAC`,
  `PIN`, `USB`, `EDID`

German and Italian were brought in line with this rule — for example,
"Einrastfunktion" is now **Sticky keys** and "Nachtlicht" is now **Night
light**.

**Note the two meanings of `&`** (this was a source of bugs):

* **`&` inside a word** is a mnemonic (menu accelerator), e.g. `&Copy`,
  `Re&name`. It is kept — Mica's menus hide it (`shell/qml/MenuPanel.qml`).
* **`&` between two words** (with spaces) means **"and"** — e.g.
  `Bluetooth & devices`, `Time & language`. That is a normal label, and
  **no `&`** may appear there. These 13 texts are fixed translations:
  `Bluetooth & devices`, `Time & language`, `Network & internet`,
  `Privacy & security`, `Date & time`, `Power & battery`, `Scale & layout`,
  `Brightness & color`, `App & browser control`,
  `Device performance & health`, `Firewall & network protection`,
  `Virus & threat protection`, `Utilities & tools` — with the conjunction
  spelled out in German (`und`), French (`et`), Spanish (`y`) and Italian
  (`e`).

## How it works

* Selection through `language=` in `~/.config/mica/mica.conf`: `de`, `fr`,
  `es`, `it`, `en` — or empty ("same as the system").
* `shell/src/language.h` loads `:/i18n/<program>_<language>.qm`, sets the
  default locale (dates, months and day names follow) and reloads on change,
  without a restart. All five programs use this path.
* The selection is in
  `settings/qml/pages/TimeLanguagePage.qml`
  (`["", "de", "en", "es", "fr", "it"]`), displayed by language name as on
  Windows.
* In each program's `CMakeLists.txt`, the four catalogs are in `TS_FILES`
  (`qt_add_translations`), as are the `…_lupdate` and `…_lrelease` targets.

## Created with a swarm of AI subagents

Translation was done **by AI subagents themselves**, not through a translation
service. Eleven agents shared the work (their own files per language and
program); they worked through an intermediate file (`{"source",
"translation"}` per line), which was then inserted into the `.ts` files.
Plural forms were set by hand.

**An honest note:** the short interface texts are reviewed; the long
descriptions come from AI translation and should be looked over by native
speakers when possible. Spelling or tone errors are possible; the structure
(placeholders, mnemonics, English terms) is checked.

## Verification

`lrelease` reports **0 unfinished** translations for every catalog; the
programs build with all four languages, and every language is embedded as a
resource in every program (`:/i18n/<program>_<language>.qm`).

The language packs are checked (`lrelease`: 0 unfinished), and the programs
build with all four languages. Screenshots of the running interface were
deliberately **not** included — they showed the user name and machine data.

## Adding another language

1. Create new catalogs `..._<language>.ts` (structure from an existing file;
   set the `language` header).
2. Add them to `TS_FILES` in `CMakeLists.txt`.
3. Add the language code in `shell/src/language.h` in `configured()`,
   `effective()` and the locale mapping.
4. Extend the model and the code list in `TimeLanguagePage.qml`.
