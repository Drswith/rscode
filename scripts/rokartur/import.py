"""Refresh the offline data corpus, never execute the upstream checkout."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys

PIN = 'edb1012db1568dacd019ace713bf8994a307dcd4'
BASE = Path(__file__).resolve().parent
ROOT = Path(sys.argv[1] if len(sys.argv) > 1 else 'target/rokartur/src').resolve()


def git(*args):
    return subprocess.check_output(['git', '-C', ROOT, *args])


def original(path):
    return git('show', f'{PIN}:{path}')


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    if git('rev-parse', 'HEAD').decode().strip() != PIN:
        raise SystemExit(f'Expected {PIN}')
    corpus = {}
    for file in sorted((ROOT / 'port/fixtures').rglob('*.json')):
        path = file.relative_to(ROOT).as_posix()
        if path.startswith('port/fixtures/ui-steps/'):
            continue  # separate stepCases() import
        try:
            steps = json.loads(file.read_bytes())
        except (UnicodeError, ValueError):
            continue
        if not isinstance(steps, list) or not any(isinstance(s, dict) and 'shot' in s for s in steps):
            continue
        data = original(path)
        if json.loads(data) != steps:
            raise ValueError(f'dirty source: {path}')
        key = path.removeprefix('port/fixtures/').removesuffix('.json')
        corpus[key] = dict(sha256=sha(data), steps=steps)
    if len(corpus) != 203 or sum(k.startswith('ui-pair/') for k in corpus) != 141:
        raise ValueError('incomplete checkout or missing actions')
    # Only static input files; debug programs are fixed, local fixtures for js-debug.
    files = {}
    dirs = ['workspace', 'folding', 'debug-node', 'language-features', 'user-tasks',
            'problems', 'diff-whitespace', 'wrap-tabs', 'seti-files', 'notebooks',
            'terminal', 'ui-pair/m29/multi-diff', 'ui-pair/m33/sample']
    for folder in dirs:
        for file in sorted((ROOT/'port/fixtures'/folder).rglob('*')):
            if not file.is_file() or file.stem.startswith('steps'):
                continue
            path = file.relative_to(ROOT).as_posix()
            files[path.removeprefix('port/fixtures/')] = original(path).decode()
    save = lambda row: json.dumps(row, ensure_ascii=False, separators=(',', ':'))
    for name, rows in [('scenarios',corpus),('samples',files)]:
        text = '{\n' + ',\n'.join('  ' + save(k) + ':' + save(v) for k,v in sorted(rows.items())) + '\n}\n'
        (BASE / f'{name}.json').write_text(text, encoding='utf8')
        print(name,len(rows),sha(text.encode()))
    for name in ('NOTICE','LICENSE'):
        (BASE / f'{name}.txt').write_bytes(original(f'{name}.txt'))
    (BASE / 'steps').mkdir(exist_ok=True)
    (BASE / 'steps/menus.json').write_bytes(original('port/fixtures/extensions/menus/package.json'))


if __name__ == '__main__':
    main()
