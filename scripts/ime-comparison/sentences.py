"""Compare full sentences from UD Japanese GSD and Slime's live stress set."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import re
import runpy

from compare import ROOT, OUTPUT, Slime, capture

GSD = ROOT / 'target/evaluation/ud-japanese-gsd/r2.18/ja_gsd-ud-train.conllu'
GSD_SHA = '99f67fd88257e7cfe81d81c4b8ee98aff85fc22bb525d907475a2856c8cfa9f3'


VALIDATION = [
    ('dev', '18d266e29336ef619787a928d89d20f2e64188be70d5b37829e3aadc5bb6b841'),
    ('test', '5f50ee6ed45c7ebda3787e593eaf5e9a225f25e53f6b4b32df778031862c843f'),
]


def spellings():
    source = (ROOT / 'crates/slime-romaji/src/lib.rs').read_text()
    table = source.split('const ROMAJI_TABLE:')[1].split('];')[0]
    result = {}
    for keys, kana in re.findall(r'\("([a-z]+)", "([ぁ-ゖ]+)"\)', table):
        result.setdefault(kana, keys)
    result.update({'ん': 'nn', 'ー': '-', '、': ',', 'し': 'shi', 'ち': 'chi',
                   'つ': 'tsu', 'ふ': 'fu', 'じ': 'ji', 'を': 'wo', 'ぢ': 'di', 'づ': 'du'})
    return result


KEYS = spellings()


def romaji(kana):
    chunks = []
    while kana:
        piece = kana[:2] if kana[:2] in KEYS else kana[0]
        chunks.append(KEYS[piece])
        kana = kana[len(piece):]
    for i in range(len(chunks) - 1):
        if chunks[i] == KEYS['っ'] and chunks[i+1][0] in 'bcdfghjkmpqrstvwz':
            chunks[i] = chunks[i+1][0]
    return ''.join(chunks)


def token_reading(surface, metadata):
    if re.fullmatch('[ぁ-んァ-ヶー、]+', surface):
        value = surface  # は, へ and を must retain their written form.
    else:
        fields = metadata.partition('UnidicInfo=')[2].split('|')[0].split(',')
        if len(fields) < 8 or not fields[4]:
            return ''
        # Keep inflections from the surface pronunciation. Restore long
        # vowels using the kana spelling at the same place in the lemma.
        lemma = fields[7]
        value = ''.join(lemma[i] if c == 'ー' and i < len(lemma) and lemma[i] in 'アイウエオ'
                        else c for i, c in enumerate(fields[4]))
    return ''.join(chr(ord(c)-96) if 'ァ' <= c <= 'ヶ' else c for c in value)


def natural(source=GSD, checksum=GSD_SHA):
    data = source.read_bytes()
    if hashlib.sha256(data).hexdigest() != checksum:
        raise ValueError('Unexpected GSD release')
    unique = {}
    for doc in data.decode().split('\n\n'):
        lines = doc.splitlines()
        text = next((l[9:] for l in lines if l.startswith('# text = ')), '').removesuffix('。')
        if not re.fullmatch('[ぁ-んァ-ヶ一-龥、々ー]{5,50}', text):
            continue
        tokens = [line.split('\t') for line in lines if line and line[0].isdigit()]
        if tokens and tokens[-1][1] == '。':
            tokens.pop()
        if ''.join(t[1] for t in tokens) != text:
            continue
        parts = [token_reading(t[1], t[-1]) for t in tokens]
        if not all(parts):
            continue
        kana = ''.join(parts)
        try:
            keys = romaji(kana)
        except KeyError:
            continue
        unique.setdefault(keys, (keys, kana, text))
    # Split before looking at either system's results.
    items = sorted(unique.values(), key=lambda row: hashlib.sha256(row[0].encode()).digest())
    return items


def cases(suite):
    if suite == 'stress':
        generate = runpy.run_path(str(ROOT / 'scripts/evaluate-live-stability.py'))['sentences']
        items = list(generate())
        return [(b['input'], a['input'], a['expected_output'][0]) for a, b in zip(items[::2], items[1::2])]
    items = natural()[:2400]
    if len(items) < 2400:
        raise ValueError(f'Not enough sentences ({len(items)})')
    if suite == 'validation':
        # A separate check after investigating paired regressions in train.
        seen = {row[0] for row in items}
        held = {}
        for split, checksum in VALIDATION:
            for row in natural(GSD.with_name(f'ja_gsd-ud-{split}.conllu'), checksum):
                if row[0] not in seen:
                    held.setdefault(row[0], row)
        return list(held.values())
    return items[:400] if suite == 'dev' else items[400:]


def score(rows):
    """Paired counts expose losses even if the total increases."""
    results = {}
    for mode in ('live', 'space'):
        def hits(name):
            return {i for i, row in enumerate(rows) if row[name+'_'+mode] == row['expected']}
        current = hits('current')
        results[mode] = {'current': len(current)}
        for name in ('apple', 'baseline'):
            if name+'_'+mode in rows[0]:
                other = hits(name)
                results[mode][name] = len(other)
                results[mode][name+'_gains'] = len(current - other)
                results[mode][name+'_losses'] = len(other - current)
    return results


def measure(inputs, engine, dest):
    """Finish engine replays independently of foreground Apple capture."""
    with dest.open('w', newline='', encoding='utf-8') as out:
        writer = csv.writer(out, delimiter='\t')
        writer.writerow(['keys', 'reading', 'expected', 'live', 'space'])
        for keys, reading, expected in inputs:
            writer.writerow([keys, reading, expected, *engine.replay(keys)])
            out.flush()


def read_measurements(inputs, path):
    with path.open(encoding='utf-8') as f:
        rows = list(csv.DictReader(f, delimiter='\t'))
    if [(r['keys'], r['reading'], r['expected']) for r in rows] != inputs:
        raise ValueError(f'Stale or incomplete Slime results: {path}')
    return [(r['live'], r['space']) for r in rows]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('suite', choices=['dev', 'general', 'validation', 'stress'])
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--capture-apple', action='store_true')
    mode.add_argument('--slime-only', action='store_true', help='Run a paired comparison without Apple')
    parser.add_argument('--measure-only', action='store_true')
    parser.add_argument('--measurements', type=Path)
    parser.add_argument('--baseline-measurements', type=Path)
    source = parser.add_mutually_exclusive_group()
    source.add_argument('--library', type=Path, default=ROOT / 'target/release/libslime_ffi.dylib')
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--model', type=Path)
    source.add_argument('--bundle', type=Path, help='Use the installed high-accuracy Slime.app')
    parser.add_argument('--output', type=Path, default=OUTPUT)
    args = parser.parse_args()
    if args.baseline and args.baseline_measurements:
        parser.error('Provide only one baseline')
    if args.slime_only and not (args.baseline or args.baseline_measurements):
        parser.error('--slime-only requires a baseline')
    if args.measure_only and (args.capture_apple or args.measurements or args.baseline
                              or args.baseline_measurements):
        parser.error('--measure-only runs one Slime library, independently of Apple')
    if args.measurements and args.model:
        parser.error('Apply --model when measuring, not when reading results')
    if args.bundle and (args.model or args.measurements or args.baseline):
        parser.error('--bundle takes its own model and library. Use --baseline-measurements for comparisons.')
    inputs = cases(args.suite)
    args.output.mkdir(parents=True, exist_ok=True)
    OUTPUT.mkdir(parents=True, exist_ok=True)
    cache = OUTPUT / f'apple-sentences-{args.suite}.json'
    request = [[k, ''] for k, _, _ in inputs]
    if args.measure_only:
        engine = Slime.installed(args.bundle) if args.bundle else Slime(args.library, args.model)
        return measure(inputs, engine, args.output / f'{args.suite}-slime.tsv')
    if args.capture_apple:
        capture(request, cache)
    if not args.slime_only:
        apple = json.loads(cache.read_text())
        if [r[:2] for r in apple] != request:
            raise ValueError('Apple capture is stale or incomplete')
    engines = {}
    for label, path, library in [('baseline', args.baseline_measurements, args.baseline),
                                 ('current', args.measurements, args.library)]:
        if path:
            engines[label] = read_measurements(inputs, path)
        elif library:
            engine = Slime.installed(args.bundle) if args.bundle else Slime(library, args.model)
            engines[label] = [engine.replay(keys) for keys, _, _ in inputs]
    rows = []
    for i, (keys, reading, expected) in enumerate(inputs):
        row = dict(keys=keys, reading=reading, expected=expected)
        if not args.slime_only:
            row.update(apple_live=apple[i][2], apple_space=apple[i][3])
        for name, results in engines.items():
            row[name+'_live'], row[name+'_space'] = results[i]
        rows.append(row)
    with (args.output / (args.suite+'.tsv')).open('w', newline='', encoding='utf-8') as out:
        writer = csv.DictWriter(out, fieldnames=list(rows[0]), delimiter='\t')
        writer.writeheader()
        writer.writerows(rows)
    metrics = score(rows)
    print(json.dumps(dict(suite=args.suite, count=len(rows), **metrics), indent=2))
    if any(m.get('baseline_losses', 0) for m in metrics.values()):
        raise SystemExit('Previously correct cases were lost. Review the paired TSV.')


if __name__ == '__main__':
    main()
