"""Independent, non-regex mirror of lean's three admitted BPE pipelines.

Run with Python tokenizers==0.22.2. No model downloads. With --write-decode,
regenerate decode.json from stock only. Normal operation compares the pinned
fixture, the stock library and separate batch and incremental implementations.
"""
import argparse
import codecs
import hashlib
import heapq
import json
import os
import unicodedata as ucd
from pathlib import Path

import tokenizers
import corpus

FIX = Path(__file__).resolve().parents[1] / 'tests' / 'fixtures'
PRINTABLE = [*range(33, 127), *range(161, 173), *range(174, 256)]
TABLE = {b: chr(b) for b in PRINTABLE}
TABLE.update({b: chr(256 + i) for i, b in enumerate(sorted(set(range(256)) - set(PRINTABLE)))})
INVERSE = {c: b for b, c in TABLE.items()}


def space(c):
    return c.isspace() and c not in '\x1c\x1d\x1e\x1f'


def gpt_spans(s, marks):
    """Ordered Qwen alternatives, without using stock pre-tokenization."""
    def letter(c):
        return ucd.category(c)[0] in ('LM' if marks else 'L')

    def number(c):
        return ucd.category(c)[0] == 'N'

    def punct(c):
        return not (space(c) or number(c) or letter(c))

    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        end = i
        if c == "'":
            for term in ['s', 't', 're', 've', 'm', 'll', 'd']:
                if s[i+1:i+1+len(term)].casefold() == term:
                    end += len(term) + 1
                    break
        if end == i:
            if letter(c) or (c not in '\r\n' and not number(c) and i+1 < n and letter(s[i+1])):
                end += 1
                while end < n and letter(s[end]):
                    end += 1
            elif number(c):
                end += 1
            elif punct(c) or (c == ' ' and i+1 < n and punct(s[i+1])):
                end += int(c == ' ')
                while end < n and punct(s[end]):
                    end += 1
                while end < n and s[end] in '\r\n':
                    end += 1
            else:
                newline = 0
                while end < n and space(s[end]):
                    if s[end] in '\r\n':
                        newline = end + 1
                    end += 1
                if newline:
                    end = newline
                elif end < n and end - i > 1:
                    end -= 1
        assert end > i
        yield ''.join(TABLE[b] for b in s[i:end].encode())
        i = end


def as_bytes(token):
    try:
        return bytes(INVERSE[c] for c in token)
    except KeyError:
        return token.encode()


def hex_byte(token):
    if len(token) == 6 and token.startswith('<0x') and token.endswith('>'):
        try:
            return int(token[3:5], 16)
        except ValueError:
            return None
    return None


def run_text(run):
    try:
        return run.decode()
    except UnicodeDecodeError:
        return '\ufffd' * len(run)


class Lean:
    def __init__(self, spec, stock):
        model = spec['model']
        assert model['type'] == 'BPE' and not model['ignore_merges'] and not model['dropout']
        self.added = {t['content']: t['id'] for t in spec['added_tokens']}
        self.special = {t['id'] for t in spec['added_tokens'] if t['special']}
        assert not any(t[k] for t in spec['added_tokens']
                       for k in ['single_word', 'lstrip', 'rstrip', 'normalized'])
        self.vocab = v = model['vocab']
        self.tokens = {i: s for s, i in v.items()}
        self.tokens.update({i: s for s, i in self.added.items()})
        self.fallback = model['byte_fallback']
        self.merges = {}
        for rank, pair in enumerate(model['merges']):
            a, b = pair.split(' ', 1) if isinstance(pair, str) else pair
            self.merges.setdefault((v[a], v[b]), (rank, v[a+b]))
        self.marks = not self.fallback and r'\p{M}' in (
            spec['pre_tokenizer']['pretokenizers'][0]['pattern']['Regex'])
        if self.fallback:
            assert spec['normalizer'] == {'type':'Replace', 'pattern':{'String':' '}, 'content':'▁'}
            assert spec['decoder'] == {'type':'Sequence', 'decoders':[
                {'type':'Replace', 'pattern':{'String':'▁'}, 'content':' '},
                {'type':'ByteFallback'}, {'type':'Fuse'}]}
        else:
            assert spec['normalizer'] == {'type':'NFC'}
            assert spec['decoder']['type'] == 'ByteLevel'
        self.stock = stock  # assertion only; never used to construct the mirror output
        self.span_checks = 0

    def bpe(self, word):
        ids = []
        for c in word:
            if c in self.vocab:
                ids.append(self.vocab[c])
            else:
                assert self.fallback
                ids.extend(self.vocab[f'<0x{b:02X}>'] for b in c.encode())
        n = len(ids)
        links = list(range(1, n+1))
        prev = list(range(-1, n-1))
        queue = []

        def offer(i):
            if i >= 0 and (j := links[i]) < n:
                entry = self.merges.get((ids[i], ids[j]))
                if entry:
                    rank, result = entry
                    heapq.heappush(queue, (rank, i, j, result))

        for i in range(n):
            offer(i)
        while queue:
            rank, i, j, result = heapq.heappop(queue)
            if links[i] != j or self.merges.get((ids[i], ids[j])) != (rank, result):
                continue
            ids[i], ids[j] = result, None
            links[i] = links[j]
            if links[i] < n:
                prev[links[i]] = i
            offer(prev[i])
            offer(i)
        return [x for x in ids if x is not None]

    def plain(self, text):
        if not text:
            return []
        if self.fallback:
            norm = text.replace(' ', '▁')
            words = [norm]
        else:
            norm = ucd.normalize('NFC', text)
            words = list(gpt_spans(norm, self.marks))
        # Check the hand matcher too: BPE may mask a wrong split.
        actual = [piece for piece, _ in self.stock.pre_tokenizer.pre_tokenize_str(norm)]
        assert actual == words, (text, norm, words, actual)
        self.span_checks += 1
        return [i for word in words for i in self.bpe(word)]

    def encode(self, text):
        ids = []
        pos = 0
        while pos < len(text):
            matches = ((text.find(t, pos), -len(t), t) for t in self.added)
            i, _, tok = min((r for r in matches if r[0] >= 0), default=(len(text), 0, None))
            ids.extend(self.plain(text[pos:i]))
            if tok is None:
                break
            ids.append(self.added[tok])
            pos = i + len(tok)
        return ids

    def decode(self, ids, skip):
        toks = [self.tokens[i] for i in ids if not (skip and i in self.special)]
        if not self.fallback:
            return b''.join(map(as_bytes, toks)).decode(errors='replace')
        parts = []
        run = bytearray()
        for t in toks:
            t = t.replace('▁', ' ')
            if (b := hex_byte(t)) is not None:
                run.append(b)
            else:
                parts.extend((run_text(run), t))
                run.clear()
        return ''.join(parts) + run_text(run)

    def stream(self, ids, skip):
        pending = bytearray()
        utf8 = codecs.getincrementaldecoder('utf8')('replace')
        for i in ids:
            t = self.tokens[i]
            if skip and i in self.special:
                yield ''
            elif not self.fallback:
                yield utf8.decode(as_bytes(t))
            else:
                t = t.replace('▁', ' ')
                b = hex_byte(t)
                if b is None:
                    yield run_text(pending) + t
                    pending.clear()
                else:
                    pending.append(b)
                    yield ''
        yield run_text(pending) if self.fallback else utf8.decode(b'', final=True)


def decode_vectors(name, spec, hf):
    def enc(s):
        return hf.encode(s, add_special_tokens=False).ids

    def raw(seq):
        tokens = [f'<0x{b:02X}>' if name == 'gemma4' else TABLE[b] for b in seq]
        ids = [hf.token_to_id(t) for t in tokens]
        assert None not in ids
        return ids

    rows = []

    def add(case, ids, text=None, both=False):
        for skip in ([False, True] if both else [False]):
            row = dict(case=case, ids=ids, skip_special_tokens=skip,
                       text=hf.decode(ids, skip_special_tokens=skip))
            if text is not None:
                row['input'] = text
            rows.append(row)

    for case, s in {
        'empty': '', 'ascii': 'An agent reads the notes.', 'spaces': '  hello   there  ',
        'controls': '\tA\r\n\nB\x00 ', 'code_json': "fn f() { print(\"<&'\") }\n{\"q\": \"a < b & 'c'\"}",
        'cjk': '日本語、東京・漢字 / 北京 한글', 'thai': 'กิ กิ่ สวัสดีครับ',
        'normalization': 'e\u0301 é 한', 'emoji': '👩🏽‍💻😀🚀', 'replacement': 'a�b�',
        'special_text': '<|im_start|><think>Hi</think><|im_end|><bos><|turn>user<turn|>',
    }.items():
        add(case, enc(s), s, case == 'special_text')
    for case, seq in {
        'two': 'é'.encode(), 'three': '日'.encode(), 'four': '🙂'.encode(),
        'adjacent': 'éあ💡'.encode(), 'truncated': b'\xf0\x9f\x99', 'broken': b'\xe3\x81A',
        'bad_lead': b'\xff', 'surrogate': b'\xed\xa0\x80', 'mixed_invalid': b'A\xc3\xa9\xff',
        'literal_replacement': b'\xef\xbf\xbd', 'byte_alphabet': bytes(range(256)),
    }.items():
        add(case, raw(seq))
    add('delimited', enc('prefix') + raw('🙂'.encode()) + enc(' ok'))
    add('bad_then_text', raw(b'\xe2\x82') + enc('end'))
    added = [t['id'] for t in spec['added_tokens']]
    special = next(t['id'] for t in spec['added_tokens'] if t['special'])
    add('all_added', added, both=True)
    add('skip_between_bytes', raw(b'\xc3') + [special] + raw(b'\xa9'), both=True)
    add('all_special', [special, special], both=True)
    invalid = [max(hf.get_vocab().values())+1, 0xffffffff]
    for i in invalid:
        assert hf.id_to_token(i) is None and hf.decode([i]) == ''
    return dict(name=name, tokenizer_sha256=corpus.load_fixture()['tokenizers'][name]['tokenizer_sha256'],
                cases=rows, reject_ids=invalid)


def stock_chunks(stock, ids, skip, fallback):
    """The separate hf wrapper in prompt.rs, retaining incomplete suffixes."""
    pending = []
    for i in ids:
        pending.append(i)
        if fallback:
            if skip and not stock.decode([i], skip_special_tokens=True):
                pending.pop()
                continue
            if hex_byte(stock.id_to_token(i)) is not None:
                continue
        text = stock.decode(pending, skip_special_tokens=skip)
        if not fallback and text.endswith('\ufffd'):
            continue
        pending.clear()
        yield text
    yield stock.decode(pending, skip_special_tokens=skip)


def reference_picks(ids, n):
    # Integer state in src/reference.rs, to check the forced UDS probe.
    mask = 0xffffffff
    k, v, recurrent = 11, 37, 0

    def rotate(x, bits):
        return ((x << bits) | (x >> (32-bits))) & mask

    def step(token):
        nonlocal k, v, recurrent
        k = ((k * 16777619) & mask) ^ token
        v = (rotate(v, 9) + (k ^ recurrent)) & mask
        recurrent = (recurrent * 31 + (v ^ token)) & mask

    for i in ids:
        step(i)
    for _ in range(n):
        pick = (k ^ rotate(v, 7) ^ recurrent) % 26
        yield pick
        step(pick)


def check_uds_vector():
    s = 'user:Reply with one word.\nassistant:'
    vocab = {c: 26 + ord(c) for c in s}
    vocab.update({'ð':24, 'Ł':0, 'Ļ':19, 'Ĥ':6, '!':8, 'â':3})
    spec = {'version':'1.0', 'model':{'type':'BPE','merges':[], 'vocab':vocab},
            'decoder':{'type':'ByteLevel','add_prefix_space':False,'trim_offsets':False,'use_regex':False}}
    t = tokenizers.Tokenizer.from_str(json.dumps(spec))
    picks = list(reference_picks(t.encode(s, add_special_tokens=False).ids, 6))
    assert picks == [24, 0, 19, 6, 8, 3]
    pieces = [p for p in stock_chunks(t, picks, True, False) if p]
    assert pieces == ['🙂', '!', '�'] and ''.join(pieces) == t.decode(picks)
    print('UDS stimulus only (no socket):', picks, pieces)


def flag_ids(text, spec):
    # The synthetic vocab has no merges. Select longest before testing \w.
    def word(c):
        return c.isalpha() or ucd.category(c) in ('Mn','Mc','Me','Nd','Nl','Pc') or c in '\u200c\u200d'
    entry = sorted(spec['added_tokens'], key=lambda t: -len(t['content']))
    pos = 0
    plain_start = 0
    out = []
    while pos < len(text):
        match = next((t for t in entry if text.startswith(t['content'], pos)), None)
        if not match:
            pos += 1
            continue
        begin = pos
        pos += len(match['content'])
        if match['single_word'] and ((begin and word(text[begin-1])) or (pos < len(text) and word(text[pos]))):
            continue
        left = text[plain_start:begin]
        if match['lstrip']:
            left = left.rstrip()
        out.extend(spec['model']['vocab'][c] for c in left)
        out.append(match['id'])
        while match['rstrip'] and pos < len(text) and space(text[pos]):
            pos += 1
        plain_start = pos
    out.extend(spec['model']['vocab'][c] for c in text[plain_start:])
    return out


def check(name, pin, golden, chats):
    path = Path(os.environ[f'NEON_{name.upper()}_TOKENIZER'])
    raw = path.read_bytes()
    assert hashlib.sha256(raw).hexdigest() == pin['tokenizer_sha256']
    spec = json.loads(raw)
    stock = tokenizers.Tokenizer.from_file(str(path))
    lean = Lean(spec, stock)
    assert corpus.strings_sha256(name, spec) == pin['strings_sha256']
    total = 0
    h = hashlib.sha256()
    for i, s in enumerate(corpus.strings(name, spec)):
        ids = stock.encode(s, add_special_tokens=False).ids
        mirror = lean.encode(s)
        assert mirror == ids, (name, i, s, mirror, ids)
        total += len(ids)
        h.update(b''.join(t.to_bytes(4, 'little') for t in ids))
        for skip in (False, True):
            text = stock.decode(ids, skip_special_tokens=skip)
            assert lean.decode(ids, skip) == ''.join(lean.stream(ids, skip)) == text, (name, i, s, skip)
            assert ''.join(stock_chunks(stock, ids, skip, lean.fallback)) == text, (name, i, s, skip)
    assert h.hexdigest() == pin['ids_sha256_le'] and total == pin['total_tokens']
    print(f'{name}: corpus={i+1} ids={total} span_checks={lean.span_checks} decode+stream={2*(i+1)}')
    model_chats = [row for row in chats if row['name'] == name]
    for row in model_chats:
        ids = lean.encode(row['rendered'])
        assert ids == row['ids'] == stock.encode(row['rendered'], add_special_tokens=False).ids
        picks = list(reference_picks(ids, 24))
        displayed = stock.decode(picks, skip_special_tokens=True)
        assert displayed == lean.decode(picks, True) == ''.join(lean.stream(picks, True))
        assert displayed == ''.join(stock_chunks(stock, picks, True, lean.fallback))
        if row['case'] == 'probe':
            assert lean.decode(picks[:1], True), 'qualification requires nonempty content'
            print(name, 'reference qualification ID', picks[0])
        assert hashlib.sha256(b''.join(t.to_bytes(4, 'little') for t in ids)).hexdigest() == row['prompt_ids_sha256']
    vectors = decode_vectors(name, spec, stock)
    if golden is not None:
        assert vectors == golden[name]
    for row in vectors['cases']:
        ids, skip = row['ids'], row['skip_special_tokens']
        if 'input' in row:
            assert lean.encode(row['input']) == ids
        assert ''.join(stock_chunks(stock, ids, skip, lean.fallback)) == row['text']
        pieces = list(lean.stream(ids, skip))
        assert lean.decode(ids, skip) == ''.join(pieces) == row['text'], (name, row, pieces)
        if row['case'] in ('two', 'three', 'four', 'truncated'):
            assert not any(pieces[:len(ids)-1]), (row, pieces)
    for bad in vectors['reject_ids']:
        for fn in [lean.stream, lean.decode]:
            try:
                list(fn([bad], False))
            except KeyError:
                continue
            raise AssertionError(bad)
    print(f"{name}: chat={len(model_chats)} decode={len(vectors['cases'])} reject={len(vectors['reject_ids'])} OK")
    return vectors


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--write-decode', action='store_true')
    write = parser.parse_args().write_decode
    print('tokenizers', tokenizers.__version__, 'UCD', ucd.unidata_version)
    assert tokenizers.__version__ == '0.22.2'
    fixture = FIX / 'decode.json'
    old = None if write else {m['name']: m for m in json.loads(fixture.read_text(encoding='utf8'))}
    check_uds_vector()
    probe = corpus.load_fixture()['flag_probe']
    mini = tokenizers.Tokenizer.from_str(json.dumps(probe['spec']))
    for row in probe['cases']:
        assert mini.encode(row['text'], add_special_tokens=False).ids == row['ids'] == flag_ids(row['text'], probe['spec'])
    print('active added-token flags:', len(probe['cases']), 'stock vectors OK')
    chats = json.loads((FIX / 'chat.json').read_text(encoding='utf8'))
    cases = [check(k, v, old, chats) for k, v in corpus.load_fixture()['tokenizers'].items()]
    if write:
        fixture.write_text(json.dumps(cases, ensure_ascii=False, indent=1) + '\n', encoding='utf8')
