#!/usr/bin/env python3
# Setzt die Subagenten-Uebersetzungen (JSONL) in die endgueltigen .ts-Dateien ein.
import os, sys, glob, json, re, xml.etree.ElementTree as ET

ROOT = '/tmp/opencode/vela-011'
OUTDIR = '/tmp/opencode/tr/out'

LANGS = {'de': 'de_DE', 'en': 'en', 'fr': 'fr_FR', 'es': 'es_ES', 'it': 'it_IT'}

KEEP = {'Sticky keys', 'Toggle keys', 'Filter keys', 'Mouse keys',
        'Snap left', 'Snap right', 'Snap', 'Task view', 'Night light', 'Widgets',
        'AdGuard Home', 'AdGuard DNS', 'MangoHud', 'Proton', 'Cloudflare', 'Quad9', 'Steam',
        'Proton-CachyOS (Latest)', 'Proton-CachyOS 10.0 (Sunset)'}

PLURAL = {
 'fr': {'%n rules': ['%n règle', '%n règles'], '%n threats found.': ['%n menace détectée', '%n menaces détectées'],
        'and %n more': ['et %n autre', 'et %n autres'], '%n action(s) in progress': ['%n action en cours', '%n actions en cours'],
        'About %n second(s)': ['Environ %n seconde', 'Environ %n secondes'], 'About %n minute(s)': ['Environ %n minute', 'Environ %n minutes'],
        'About %n hour(s)': ['Environ %n heure', 'Environ %n heures']},
 'es': {'%n rules': ['%n regla', '%n reglas'], '%n threats found.': ['%n amenaza encontrada', '%n amenazas encontradas'],
        'and %n more': ['y %n más', 'y %n más'], '%n action(s) in progress': ['%n acción en curso', '%n acciones en curso'],
        'About %n second(s)': ['Unos %n segundo', 'Unos %n segundos'], 'About %n minute(s)': ['Unos %n minuto', 'Unos %n minutos'],
        'About %n hour(s)': ['Unos %n hora', 'Unos %n horas']},
 'it': {'%n rules': ['%n regola', '%n regole'], '%n threats found.': ['%n minaccia trovata', '%n minacce trovate'],
        'and %n more': ['e altri %n', 'e altri %n'], '%n action(s) in progress': ['%n azione in corso', '%n azioni in corso'],
        'About %n second(s)': ['Circa %n secondo', 'Circa %n secondi'], 'About %n minute(s)': ['Circa %n minuto', 'Circa %n minuti'],
        'About %n hour(s)': ['Circa %n ora', 'Circa %n ore']},
 'de': {'%n rules': ['%n Regel', '%n Regeln'], '%n threats found.': ['%n Bedrohung gefunden', '%n Bedrohungen gefunden'],
        'and %n more': ['und %n weitere', 'und %n weitere'], '%n action(s) in progress': ['%n ausgeführte Aktion', '%n ausgeführte Aktionen'],
        'About %n second(s)': ['Ungefähr %n Sekunde', 'Ungefähr %n Sekunden'], 'About %n minute(s)': ['Ungefähr %n Minute', 'Ungefähr %n Minuten'],
        'About %n hour(s)': ['Ungefähr %n Stunde', 'Ungefähr %n Stunden']},
}

# Beschriftungen, in denen "&" literarisch "und" heisst (nicht Merkbuchstabe).
# Diese Texte erscheinen als normale Beschriftung, nicht in einem Menue, also
# darf dort kein "&" stehen.
LITERAL = {
 'App & browser control': {'de': 'App- und Browsersteuerung', 'fr': 'Contrôle des applications et du navigateur',
                           'es': 'Control de aplicaciones y navegador', 'it': 'Controllo di app e browser'},
 'Bluetooth & devices': {'de': 'Bluetooth und Geräte', 'fr': 'Bluetooth et appareils',
                         'es': 'Bluetooth y dispositivos', 'it': 'Bluetooth e dispositivi'},
 'Brightness & color': {'de': 'Helligkeit und Farbe', 'fr': 'Luminosité et couleur',
                        'es': 'Brillo y color', 'it': 'Luminosità e colore'},
 'Date & time': {'de': 'Datum und Uhrzeit', 'fr': 'Date et heure', 'es': 'Fecha y hora', 'it': 'Data e ora'},
 'Device performance & health': {'de': 'Geräteleistung und -integrität',
                                 'fr': "Performances et intégrité de l'appareil",
                                 'es': 'Rendimiento y estado del dispositivo',
                                 'it': 'Prestazioni e integrità del dispositivo'},
 'Firewall & network protection': {'de': 'Firewall und Netzwerkschutz',
                                   'fr': 'Pare-feu et protection réseau',
                                   'es': 'Firewall y protección de red',
                                   'it': 'Firewall e protezione di rete'},
 'Network & internet': {'de': 'Netzwerk und Internet', 'fr': 'Réseau et Internet',
                        'es': 'Red e Internet', 'it': 'Rete e Internet'},
 'Power & battery': {'de': 'Leistung und Akku', 'fr': 'Alimentation et batterie',
                     'es': 'Energía y batería', 'it': 'Alimentazione e batteria'},
 'Privacy & security': {'de': 'Datenschutz und Sicherheit', 'fr': 'Confidentialité et sécurité',
                        'es': 'Privacidad y seguridad', 'it': 'Privacy e sicurezza'},
 'Scale & layout': {'de': 'Skalierung und Layout', 'fr': "Mise à l'échelle et disposition",
                    'es': 'Escala y diseño', 'it': 'Scala e layout'},
 'Time & language': {'de': 'Zeit und Sprache', 'fr': 'Heure et langue',
                     'es': 'Hora e idioma', 'it': 'Ora e lingua'},
 'Utilities & tools': {'de': 'Dienstprogramme und Tools', 'fr': 'Utilitaires et outils',
                       'es': 'Utilidades y herramientas', 'it': 'Utilità e strumenti'},
 'Virus & threat protection': {'de': 'Viren- und Bedrohungsschutz',
                               'fr': 'Protection contre les virus et les menaces',
                               'es': 'Protección contra virus y amenazas',
                               'it': 'Protezione da virus e minacce'},
 # Altlasten: Muell in der deutschen Uebersetzung bzw. falsch sitzender Merkbuchstabe
 '%1 Hz': {'de': '%1 Hz'},
 '&Duplicate tab': {'de': '&Unterfenster duplizieren'},
}

STRUCT = {
 'settings': {'fr': 'settings/i18n/vela-settings_de.ts', 'es': 'settings/i18n/vela-settings_de.ts',
              'it': 'settings/i18n/vela-settings_it.ts', 'de': 'settings/i18n/vela-settings_de.ts'},
 'shell':    {'fr': 'shell/i18n/vela-shell_de.ts', 'es': 'shell/i18n/vela-shell_de.ts',
              'it': 'shell/i18n/vela-shell_it.ts', 'de': 'shell/i18n/vela-shell_de.ts'},
 'explorer': {'fr': 'explorer/i18n/vela-files_de.ts', 'es': 'explorer/i18n/vela-files_de.ts',
              'it': 'explorer/i18n/vela-files_it.ts', 'de': 'explorer/i18n/vela-files_de.ts'},
 'lock':     {'fr': 'lock/i18n/vela-lock_de.ts', 'es': 'lock/i18n/vela-lock_de.ts',
              'it': 'lock/i18n/vela-lock_it.ts', 'de': 'lock/i18n/vela-lock_de.ts'},
 'polkit':   {'fr': 'polkit/i18n/vela-polkit-prompt_it.ts', 'es': 'polkit/i18n/vela-polkit-prompt_it.ts',
              'it': 'polkit/i18n/vela-polkit-prompt_it.ts', 'de': 'polkit/i18n/vela-polkit-prompt_it.ts'},
}
DEST = {'settings': 'settings/i18n/vela-settings_%s.ts', 'shell': 'shell/i18n/vela-shell_%s.ts',
        'explorer': 'explorer/i18n/vela-files_%s.ts', 'lock': 'lock/i18n/vela-lock_%s.ts',
        'polkit': 'polkit/i18n/vela-polkit-prompt_%s.ts'}
MODE = {
 'fr': {'settings': 'new', 'shell': 'new', 'explorer': 'new', 'lock': 'new', 'polkit': 'new'},
 'es': {'settings': 'new', 'shell': 'new', 'explorer': 'new', 'lock': 'new', 'polkit': 'new'},
 'it': {'settings': 'complete', 'shell': 'complete', 'explorer': 'complete', 'lock': 'complete', 'polkit': 'complete'},
 'de': {'settings': 'complete', 'shell': 'complete', 'explorer': 'complete', 'lock': 'complete', 'polkit': 'new'},
}


def load_map(lang):
    m = {}
    for fn in glob.glob(os.path.join(OUTDIR, lang, '*.jsonl')):
        for line in open(fn, encoding='utf-8'):
            line = line.strip()
            if not line:
                continue
            try:
                e = json.loads(line)
            except Exception:
                continue
            if e.get('source') and e.get('translation'):
                m[e['source']] = e['translation']
    return m


def key(s):
    return s.replace('&', '').strip()


def mnemonic(src, out):
    if '&' not in src or '&' in out or re.search(r'\s&\s', src):
        return out
    for i, ch in enumerate(out):
        if ch.isalpha():
            return out[:i] + '&' + out[i:]
    return '&' + out


def fill(lang, comp):
    src = os.path.join(ROOT, STRUCT[comp][lang])
    dst = os.path.join(ROOT, DEST[comp] % lang)
    mode = MODE[lang][comp]
    m = load_map(lang)
    with open(src, encoding='utf-8') as fh:
        tree = ET.parse(fh)
    root = tree.getroot()
    root.set('language', LANGS[lang])
    missing = []
    for msg in root.iter('message'):
        s, tr = msg.find('source'), msg.find('translation')
        if s is None or tr is None or s.text is None:
            continue
        nfs = tr.findall('numerusform')
        if nfs:
            forms = PLURAL.get(lang, {}).get(s.text)
            if forms is None:
                one = m.get(s.text) or (nfs[0].text or s.text)
                forms = [one] * len(nfs)
            tr.text = None
            tr.attrib.pop('type', None)
            for i, nf in enumerate(nfs):
                nf.text = forms[i] if i < len(forms) else forms[0]
            continue
        k = key(s.text)
        if s.text in LITERAL and lang in LITERAL[s.text]:
            tr.text = LITERAL[s.text][lang]
            tr.attrib.pop('type', None)
            continue
        if k in KEEP:
            tr.text = s.text
            tr.attrib.pop('type', None)
            continue
        existing = tr.text or ''
        unfinished = tr.get('type') == 'unfinished' or not existing.strip()
        if mode == 'new' or unfinished:
            t = m.get(s.text)
            if t:
                tr.text = mnemonic(s.text, t)
                tr.attrib.pop('type', None)
            elif unfinished and existing.strip():
                # schon uebersetzt, nur noch als unfertig markiert
                tr.text = mnemonic(s.text, existing.rstrip())
                tr.attrib.pop('type', None)
            elif unfinished:
                missing.append(s.text)
        else:
            tr.text = mnemonic(s.text, existing.rstrip())
    header = '<?xml version="1.0" encoding="utf-8"?>\n<!DOCTYPE TS>\n<TS version="2.1" language="%s" sourcelanguage="en">\n' % LANGS[lang]
    ctx = ''.join(ET.tostring(c, encoding='unicode') for c in list(root))
    with open(dst, 'w', encoding='utf-8') as fh:
        fh.write(header + ctx + '</TS>\n')
    print('%-9s %-9s -> %s%s' % (lang, comp, DEST[comp] % lang, '   FEHLEN: %d' % len(missing) if missing else ''))


only = [a.split(':') for a in sys.argv[1:]]
for lang in ('fr', 'es', 'it', 'de'):
    for comp in ('settings', 'shell', 'explorer', 'lock', 'polkit'):
        if only and [lang, comp] not in only:
            continue
        fill(lang, comp)
