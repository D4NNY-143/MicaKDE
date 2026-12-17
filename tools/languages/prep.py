#!/usr/bin/env python3
# Zerlegt die Quelltexte in uebersetzbare Slice-Dateien (JSONL) fuer die Subagenten.
import glob, os, json, xml.etree.ElementTree as ET

ROOT = '/tmp/opencode/vela-011'
OUT = '/tmp/opencode/tr/src'
os.makedirs(OUT, exist_ok=True)

PARTS = {
    'settings': ('settings/i18n/vela-settings_de.ts', 2),
    'shell':    ('shell/i18n/vela-shell_de.ts', 1),
    'explorer': ('explorer/i18n/vela-files_de.ts', 1),
    'misc':     ('polkit/i18n/vela-polkit-prompt_it.ts', 1),
}

def sources(path, extra=()):
    seen, out = set(), []
    for p in [path] + list(extra):
        with open(os.path.join(ROOT, p), encoding='utf-8') as fh:
            root = ET.fromstring(fh.read())
        for ctx in root.findall('context'):
            name = ctx.find('name').text if ctx.find('name') is not None else ''
            for m in ctx.findall('message'):
                s = m.find('source')
                if s is None or s.text is None or s.text in seen:
                    continue
                seen.add(s.text)
                out.append({'context': name, 'source': s.text,
                            'plural': m.get('numerus') == 'yes'})
    return out

manifest = {}
for name, (path, nparts) in PARTS.items():
    extra = ()
    if name == 'misc':
        extra = ('lock/i18n/vela-lock_de.ts',)
    srcs = sources(path, extra)
    size = (len(srcs) + nparts - 1) // nparts
    for i in range(nparts):
        chunk = srcs[i * size:(i + 1) * size]
        fn = os.path.join(OUT, '%s.part%d.jsonl' % (name, i + 1))
        with open(fn, 'w', encoding='utf-8') as fh:
            for e in chunk:
                fh.write(json.dumps(e, ensure_ascii=False) + '\n')
        manifest['%s.part%d' % (name, i + 1)] = len(chunk)
    print('%-10s %4d Texte in %d Teile' % (name, len(srcs), nparts))

# Italienisch: nur die noch offenen Texte
offen = {}
for comp, path in [('settings', 'settings/i18n/vela-settings_it.ts'),
                   ('shell', 'shell/i18n/vela-shell_it.ts'),
                   ('explorer', 'explorer/i18n/vela-files_it.ts')]:
    with open(os.path.join(ROOT, path), encoding='utf-8') as fh:
        root = ET.fromstring(fh.read())
    miss = []
    for ctx in root.findall('context'):
        name = ctx.find('name').text if ctx.find('name') is not None else ''
        for m in ctx.findall('message'):
            s, tr = m.find('source'), m.find('translation')
            if s is None or s.text is None or tr is None:
                continue
            nfs = tr.findall('numerusform')
            empty = all(not (nf.text or '').strip() for nf in nfs) if nfs else not (tr.text or '').strip()
            if tr.get('type') == 'unfinished' and empty:
                miss.append({'context': name, 'source': s.text, 'plural': m.get('numerus') == 'yes'})
    fn = os.path.join(OUT, 'it_%s.jsonl' % comp)
    with open(fn, 'w', encoding='utf-8') as fh:
        for e in miss:
            fh.write(json.dumps(e, ensure_ascii=False) + '\n')
    offen[comp] = len(miss)
    print('it/%-10s %4d offen' % (comp, len(miss)))

json.dump(manifest, open('/tmp/opencode/tr/manifest.json', 'w'), ensure_ascii=False, indent=1)
print()
print('Gesamt fr/es je Sprache:', sum(manifest.values()))
