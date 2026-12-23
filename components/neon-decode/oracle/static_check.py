"""Coordinator-only syntax and fixture checks. Does not compile any Rust."""
import argparse
import ast
import hashlib
import json
import re
import tomllib
from pathlib import Path

import tree_sitter_rust
from tree_sitter import Language, Parser

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument('--baseline', type=Path, help='read-only v2 seam, for independent byte comparison')
parser.add_argument('--bridge', type=Path, help='read-only original tm-neon-decode-3abc')
args = parser.parse_args()
manifest = tomllib.loads((ROOT / 'Cargo.toml').read_text())
lock = (ROOT / 'Cargo.lock').read_bytes()
def external(raw):
    return [p for p in tomllib.loads(raw.decode())['package'] if 'source' in p]

assert len(external(lock)) == 103
# The lock of the Answer 15 input package, unchanged since (the Qwen3.5 crates had replaced the
# lock the earlier pin d7046f45... named).
assert hashlib.sha256(lock).hexdigest() == 'ec9ddb440bd93d2a205101adcbd79231e51baa9683033dd50078f5ef4cc86465'
if args.baseline:
    old = (args.baseline / 'Cargo.lock').read_bytes()
    assert hashlib.sha256(old).hexdigest() == '306d6434c6de68c94ae895ae3b22f69c653dbca78b8ba845b072a4c6ca401e2e'
    assert external(lock) == external(old)
    deps = {k:v for k,v in manifest['dependencies'].items() if not (isinstance(v,dict) and 'path' in v)}
    assert deps == tomllib.loads((args.baseline / 'Cargo.toml').read_text())['dependencies']
    # tests/worker.rs is no longer compared: later answers extended it after the v2 seam.
    for name in ['deny.toml','LICENSE','tests/corpus_gate.rs']:
        assert (ROOT/name).read_bytes() == (args.baseline/name).read_bytes()
# Bridge files that Answer 18 changed on purpose (no name check, capability checks, the
# startup parity check against the C oracle). Every other file of the original bridge must
# still be equal byte for byte, and must still exist.
BRIDGE_CHANGED = {
    'metal/neon_3abc_host.mm', 'metal/neon_3abc_cpu_oracle.c', 'metal/neon_3abc_abi.h', 'metal/bridge_internal.h',
    'crates/neon-metal-3abc/src/lib.rs', 'crates/neon-metal-3abc/src/bin/neon-decode-3abc-bench.rs',
}
if args.bridge:
    differ, compared = set(), 0
    for folder in ['crates','metal']:
        src = args.bridge/folder
        for f in src.rglob('*'):
            if f.is_file():
                compared += 1
                rel = (Path(folder)/f.relative_to(src)).as_posix()
                mine = ROOT/rel
                if not mine.is_file() or mine.read_bytes() != f.read_bytes():
                    differ.add(rel)
    unexpected = sorted(differ - BRIDGE_CHANGED)
    assert not unexpected, f'3abc bridge files changed without being expected: {unexpected}'
    print(f'3abc crates and metal: {compared - len(differ)} of {compared} files match the original bytes;'
          f' {len(differ)} expected changes: {sorted(differ)}')
# The features of the root Cargo.toml: Answer 18 added the development-only metal-tuning-env,
# and qwen35 was already in the Answer 15 input package (the old set lacked both).
assert set(manifest['features']) == {'default','qwen35','mini','lean','hf','keepsake','room-turn','metal','metal-tuning-env'}
assert not manifest['features']['default']
assert manifest['dependencies']['tokenizers'] == {'version':'=0.22.2', 'default-features':False,
                                                 'features':['fancy-regex'], 'optional':True}
assert 'Zlib' in tomllib.loads((ROOT / 'deny.toml').read_text())['licenses']['allow']
packages = len(tomllib.loads(lock.decode())['package'])
print('lock, direct dependencies, features, policy OK;', packages, 'locked packages including',
      packages - len(external(lock)), 'local,', len(external(lock)), 'external')

rust = Parser(Language(tree_sitter_rust.language()))
files = [p for folder in ('src', 'tests', 'examples', 'crates') for p in (ROOT / folder).rglob('*.rs')]
for p in files:
    code = p.read_bytes()
    tree = rust.parse(code)
    if tree.root_node.has_error:
        todo = [tree.root_node]
        while todo:
            n = todo.pop()
            if n.is_error or n.is_missing:
                print('syntax', p.relative_to(ROOT), n.start_point, n.end_point, n.text[:100])
            todo.extend(n.children)
        raise SystemExit(1)
    assert b'feature = "template"' not in code
    for filename in re.findall(rb'include_(?:bytes|str)!\("([^"]+)"\)', code):
        assert (p.parent / filename.decode()).is_file()
print(len(files), 'Rust sources, 0 tree-sitter syntax errors; included files present')
for p in (ROOT / 'oracle').glob('*.py'):
    ast.parse(p.read_text(encoding='utf8'))
fixtures = ROOT / 'tests/fixtures'
for p in fixtures.glob('*.json'):
    json.loads(p.read_text(encoding='utf8'))
assert (fixtures / 'corpus.json').stat().st_size <= 120_000
chats = json.loads((fixtures / 'chat.json').read_text(encoding='utf8'))
if args.baseline:
    original = json.loads((args.baseline / 'tests/fixtures/chat.json').read_text(encoding='utf8'))
    for row in original:
        new = next(r for r in chats if (r['name'],r['case']) == (row['name'],row['case']))
        assert json.dumps({k:new[k] for k in row}, ensure_ascii=False) == json.dumps(row, ensure_ascii=False)
print(len(chats), 'chat cases;', sum(len(c['ids']) for c in chats), 'IDs; Python syntax and JSON OK')
