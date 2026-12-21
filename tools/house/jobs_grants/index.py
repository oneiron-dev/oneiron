"""Isolated private jobs and grants index stage.

Recovers and maintains a private searchable index strictly from Engine vault
rows via `port` (`context`, `read`, `commit`). Never writes to stdout or stderr,
never makes outside network calls or handoffs, and never discloses private
profile, decisions, or unrelated postings.
"""

import copy
import html
import importlib.util
from pathlib import Path
import re
import sys

sys.dont_write_bytecode = True

try:
    import sources
except ImportError:
    _spec = importlib.util.spec_from_file_location('sources', Path(__file__).with_name('sources.py'))
    sources = importlib.util.module_from_spec(_spec)
    _spec.loader.exec_module(sources)

require = sources.require
response = sources.response
StageStop = sources.StageStop

INDEX_OPS = ('query', 'export', 'import', 'decide', 'refresh')
STANDARD_FIELDS = (
    'title', 'company', 'location', 'remote', 'contract',
    'rate_band', 'country', 'deadline',
)
CORRECTABLE_FIELDS = frozenset(STANDARD_FIELDS) | {'cluster', 'posted', 'open', 'checked'}
VALID_DECISIONS = frozenset({
    'interested', 'rejected', 'applied', 'seen', 'saved', 'dismissed',
    'shortlist', 'shortlisted', 'pass', 'hold', 'maybe', 'high maybe',
    'low maybe', 'yes', 'no', 'undecided', 'archived', 'skip', 'skipped',
    'ignore', 'reject', 'apply', 'keep', 'watch', 'bookmark', 'later',
    'defer', 'deferred', 'declined', 'star', 'starred', 'review',
    'interview', 'offer', 'withdrawn',
})
TAG_RE = re.compile(r'<[^>]+>')
READER_SUPPORTED_KINDS = frozenset({
    'remote', 'rate_band', 'contract', 'deadline', 'country',
})
IMAGE_EXT_RE = re.compile(r'\.(?:png|jpe?g|gif|webp|svg|bmp|ico|tiff?|avif)$', re.IGNORECASE)
MD_IMAGE_RE = re.compile(r'!\[[^\]]*\]\([^)]*\)')
DATA_IMAGE_RE = re.compile(r'^\s*(?:data:)?image/', re.IGNORECASE)
SVG_ONLY_RE = re.compile(r'^\s*<svg\b.*</svg>\s*$', re.IGNORECASE | re.DOTALL)
BRACKET_IMAGE_RE = re.compile(r'^\s*\[image(?::[^\]]*)?\]\s*$', re.IGNORECASE)
CLUSTER_SEP_RE = re.compile(r'[^a-z0-9]+')


def _norm_cluster_token(text):
    if not isinstance(text, str):
        return ''
    return _norm_ws(CLUSTER_SEP_RE.sub(' ', text.casefold()))


def _compute_cluster(fields, row_id):
    comp = _norm_cluster_token((fields or {}).get('company'))
    title = _norm_cluster_token((fields or {}).get('title'))
    if comp and title:
        return 'cl-' + sources.digest([comp, title])[:16]
    return row_id


def _is_image_url(url):
    if not isinstance(url, str) or not url.strip():
        return False
    try:
        path = sources.urlsplit(url.strip()).path or ''
    except Exception:
        return False
    return IMAGE_EXT_RE.search(path) is not None


def _is_text_readable(row):
    media = row.get('media_type')
    if isinstance(media, str):
        word = media.strip().casefold()
        if word == 'image' or word.startswith('image/'):
            return False
    if _is_image_url(row.get('href')):
        return False
    source_text = text_of(row)
    if not isinstance(source_text, str) or not source_text.strip():
        return False
    if SVG_ONLY_RE.match(html.unescape(source_text)):
        return False
    plain = _norm_ws(_strip_tags(source_text))
    plain = _norm_ws(MD_IMAGE_RE.sub(' ', plain))
    if not plain:
        return False
    if DATA_IMAGE_RE.match(plain) or BRACKET_IMAGE_RE.match(plain):
        return False
    tokens = plain.split()
    if len(tokens) == 1 and tokens[0].startswith(('http://', 'https://')) and _is_image_url(tokens[0]):
        return False
    return True


def canonical(url):
    return sources.canonical_url(url)


def _unique(values, item):
    if item not in values:
        values.append(item)


_PUNCT_TRANS = str.maketrans({
    '\u2010': '-', '\u2011': '-', '\u2012': '-', '\u2013': '-', '\u2014': '-', '\u2212': '-',
    '\u2018': "'", '\u2019': "'", '\u201c': '"', '\u201d': '"', '\u00a0': ' ',
})


def _norm_ws(text):
    return ' '.join(text.split())


def _norm_punct(text):
    return _norm_ws(text.translate(_PUNCT_TRANS))


def _strip_tags(text):
    return TAG_RE.sub(' ', html.unescape(text))


def _clean_str(value):
    if not isinstance(value, str):
        return None
    stripped = value.strip()
    return stripped if stripped else None


def _empty_fields():
    return {k: None for k in STANDARD_FIELDS}


def _normalize_fields(raw_fields, fallback_row=None):
    fields = _empty_fields()
    src = raw_fields if isinstance(raw_fields, dict) else {}
    fb = fallback_row if isinstance(fallback_row, dict) else {}

    def pick(name):
        if name in src and src[name] is not None:
            return src[name]
        if name in fb and fb[name] is not None:
            return fb[name]
        return None

    for k in ('title', 'company', 'location', 'country'):
        fields[k] = _clean_str(pick(k))
    dl = pick('deadline')
    fields['deadline'] = dl if type(dl) is int else _clean_str(dl)
    rem = pick('remote')
    if type(rem) is bool:
        fields['remote'] = rem
    else:
        parsed_rem = sources.parse_bool_meta(rem)
        fields['remote'] = parsed_rem if parsed_rem is not None else _clean_str(rem)
    con = pick('contract')
    if type(con) is bool:
        fields['contract'] = con
    else:
        fields['contract'] = _clean_str(con)
    rb = pick('rate_band')
    if rb is None and isinstance(fb.get('terms'), dict):
        rb = fb.get('terms')
    if rb is None:
        rb = pick('rate')
    fields['rate_band'] = sources.parse_rate_band(rb)
    # Preserve any additional explicit non-standard fields if present.
    for k, v in src.items():
        if k not in fields and v is not None:
            fields[k] = copy.deepcopy(v)
    return fields


def text_of(row):
    val = row.get('text')
    if isinstance(val, str) and val:
        return val
    val = row.get('description')
    if isinstance(val, str):
        return val
    return ''


def _source_key(item):
    return (
        str(item.get('source') or ''),
        str(item.get('board') or '').casefold(),
        str(item.get('source_id') or ''),
    )


def _source_link(item):
    out = {}
    for k in ('source', 'board', 'source_id', 'href'):
        if item.get(k) is not None:
            out[k] = item[k]
    if 'href' not in out and item.get('url'):
        out['href'] = item['url']
    return out


def _build_refs(rows):
    refs = {}
    for row_id, row in rows.items():
        refs[('id', row_id)] = row_id
        if row.get('key'):
            refs[('key', str(row['key']))] = row_id
        href = row.get('href') or row.get('url')
        if href:
            c = canonical(href)
            if c:
                refs[('url', c)] = row_id
        if row.get('source') and row.get('source_id'):
            refs[('src', _source_key(row))] = row_id
        for link in row.get('sources', []):
            if link.get('source') and link.get('source_id'):
                refs[('src', _source_key(link))] = row_id
            lhref = link.get('href') or link.get('url')
            if lhref:
                c = canonical(lhref)
                if c:
                    refs[('url', c)] = row_id
    return refs


def _match_row_id(refs, item):
    href = item.get('href') or item.get('url')
    by_url = refs.get(('url', canonical(href))) if href else None
    by_src = refs.get(('src', _source_key(item))) if item.get('source') and item.get('source_id') else None
    if by_url and by_src and by_url != by_src:
        # Canonical URL identity wins across sources; keep existing row.
        return by_url
    return by_url or by_src


def _new_row_id(item, rows):
    href = item.get('href') or item.get('url')
    seed = canonical(href) if href else _source_key(item)
    base = 'jg-' + sources.digest(seed)[:16]
    if base not in rows:
        return base
    salt = 1
    while f'{base}-{salt}' in rows:
        salt += 1
    return f'{base}-{salt}'


def find_row(rows, ident):
    if ident is None:
        return None
    target = str(ident)
    if target in rows:
        return rows[target]
    by_id = [r for r in rows.values() if r.get('row_id') == target]
    if len(by_id) == 1:
        return by_id[0]
    by_key = [r for r in rows.values() if r.get('key') == target]
    if len(by_key) == 1:
        return by_key[0]
    target_url = None
    if target.startswith(('http://', 'https://')):
        try:
            target_url = canonical(target)
        except sources.INVALID:
            target_url = None
    if target_url:
        by_url = [
            r for r in rows.values()
            if (r.get('href') and canonical(r['href']) == target_url)
            or any(s.get('href') and canonical(s['href']) == target_url for s in r.get('sources', []))
        ]
        if len(by_url) == 1:
            return by_url[0]
    def _src_labels(r):
        out = set()
        if r.get('source') and r.get('source_id') is not None:
            out.add(f"{r['source']}:{r['source_id']}")
            if r.get('board'):
                out.add(f"{r['source']}:{r['board']}:{r['source_id']}")
        for s in r.get('sources', []):
            if s.get('source') and s.get('source_id') is not None:
                out.add(f"{s['source']}:{s['source_id']}")
                if s.get('board'):
                    out.add(f"{s['source']}:{s['board']}:{s['source_id']}")
        return out

    by_alt = [
        r for r in rows.values()
        if target in [str(x) for x in r.get('alternate_ids', [])]
        or (r.get('source_id') is not None and str(r.get('source_id')) == target)
        or any(str(s.get('source_id')) == target for s in r.get('sources', []))
        or target in _src_labels(r)
    ]
    if len(by_alt) == 1:
        return by_alt[0]
    by_title = [
        row for row in rows.values()
        if isinstance((row.get('fields') or {}).get('title'), str)
        and row['fields']['title'] == target
    ]
    if len(by_title) == 1:
        return by_title[0]
    return None


def _normalize_reading_value(kind, value):
    if value is None:
        return None
    if kind == 'rate_band':
        return sources.parse_rate_band(value)
    if kind == 'remote':
        parsed = sources.parse_bool_meta(value)
        return parsed if parsed is not None else _clean_str(value)
    if kind == 'contract':
        if type(value) is bool:
            return value
        return _clean_str(value)
    if kind == 'deadline':
        if type(value) is int:
            return value
        return _clean_str(value)
    if kind in ('title', 'company', 'location', 'country'):
        return _clean_str(value)
    return value


def _extract_quote_numbers(text):
    nums = set()
    raw = sources.AMOUNT_RE.findall(text)
    vals = []
    flags = []
    for num_str, scale_flag in raw:
        n = float(num_str.replace(',', ''))
        vals.append(n)
        flags.append(scale_flag)
        if scale_flag in ('k', 'K'):
            nums.add(int(round(n * 1000.0)))
        elif scale_flag == 'M':
            nums.add(int(round(n * 1_000_000.0)))
        elif n == int(n):
            nums.add(int(n))
    for i in range(len(vals) - 1):
        if not flags[i] and flags[i + 1] in ('k', 'K') and vals[i] < 1000 and vals[i] <= vals[i + 1]:
            nums.add(int(round(vals[i] * 1000.0)))
        elif not flags[i] and flags[i + 1] == 'M' and vals[i] < 1000 and vals[i] <= vals[i + 1]:
            nums.add(int(round(vals[i] * 1_000_000.0)))
    return nums


def _quote_supports_value(kind, val, quote):
    q_plain = _norm_punct(_strip_tags(html.unescape(quote.strip())))
    q_cf = q_plain.casefold()
    if kind == 'rate_band':
        if not isinstance(val, dict) or type(val.get('min')) is not int or type(val.get('max')) is not int:
            return False
        nums = _extract_quote_numbers(q_plain)
        return val['min'] in nums and val['max'] in nums
    if kind == 'remote':
        if type(val) is bool:
            if val is True:
                return 'remote' in q_cf
            return (
                'remote' in q_cf
                or any(
                    w in q_cf
                    for w in (
                        'onsite', 'on-site', 'in-office', 'in office',
                        'office', 'in-person', 'in person', 'hybrid',
                    )
                )
            )
        if isinstance(val, str):
            return _norm_punct(val).casefold() in q_cf
        return False
    if kind == 'contract':
        if isinstance(val, str):
            needle = _norm_punct(val).casefold()
            if needle in q_cf:
                return True
            needle_sp = _norm_ws(needle.replace('-', ' ').replace('_', ' '))
            q_sp = _norm_ws(q_cf.replace('-', ' ').replace('_', ' '))
            return bool(needle_sp) and needle_sp in q_sp
        if type(val) is bool:
            words = (
                ('contract', 'contractor', 'b2b', 'c2c', 'freelance')
                if val
                else ('contract', 'permanent', 'full-time', 'full time', 'employee', 'fte')
            )
            return any(w in q_cf for w in words)
        return False
    if kind in STANDARD_FIELDS:
        if type(val) is int:
            return str(val) in q_cf
        if isinstance(val, str):
            needle = _norm_punct(val).casefold()
            if not needle:
                return False
            if len(needle) <= 3 and needle.isalpha():
                return re.search(r'(?<![a-z])' + re.escape(needle) + r'(?![a-z])', q_cf) is not None
            return needle in q_cf
        return False
    return False


def evidence(row, reading):
    quote = reading.get('quote')
    if not isinstance(quote, str) or not quote.strip():
        return False
    row_fields = row.get('fields') or {}
    parts = [
        row_fields.get('title') or '',
        row_fields.get('company') or '',
        row_fields.get('location') or '',
        text_of(row),
    ]
    combined = '\n'.join(p for p in parts if isinstance(p, str) and p)
    if not combined.strip():
        return False
    q = quote.strip()
    q_unesc = html.unescape(q)
    q_norm = _norm_ws(q_unesc)
    q_plain = _norm_ws(_strip_tags(q_unesc)) or q_norm
    q_tight = _norm_ws(TAG_RE.sub('', q_unesc)) or q_norm
    if q not in combined:
        unesc = html.unescape(combined)
        plain_norm = _norm_ws(_strip_tags(unesc))
        tight_norm = _norm_ws(TAG_RE.sub('', unesc))
        plain_punct = _norm_punct(plain_norm).casefold()
        tight_punct = _norm_punct(tight_norm).casefold()
        haystacks = (unesc, _norm_ws(unesc), plain_norm, tight_norm)
        haystacks_cf = (plain_norm.casefold(), tight_norm.casefold(), plain_punct, tight_punct)
        q_punct = (_norm_punct(q_norm).casefold(), _norm_punct(q_plain).casefold(), _norm_punct(q_tight).casefold())
        if not (
            any(needle in hay for needle in (q, q_unesc, q_norm, q_plain, q_tight) for hay in haystacks)
            or any(needle.casefold() in hay for needle in (q_norm, q_plain, q_tight) for hay in haystacks_cf)
            or any(needle in hay for needle in q_punct for hay in haystacks_cf)
        ):
            return False
    kind = reading.get('kind') or reading.get('field')
    if kind is None:
        return True
    val = _normalize_reading_value(kind, reading.get('value'))
    if val is None:
        return False
    if kind in STANDARD_FIELDS:
        return _quote_supports_value(kind, val, quote)
    return True


def _reading_dedup_key(entry):
    if entry.get('id') is not None and str(entry['id']).strip():
        return ('id', str(entry['id']).strip())
    return (
        'tuple',
        str(entry.get('actor') or ''),
        str(entry.get('kind') or ''),
        sources.encode(entry.get('value')),
        str(entry.get('quote') or ''),
        str(entry.get('evidence_ref') or ''),
    )


def _attach_reading(row, raw_reading, default_actor=None):
    require(isinstance(raw_reading, dict), 'invalid-reading')
    kind = _clean_str(raw_reading.get('kind') or raw_reading.get('field'))
    if kind not in STANDARD_FIELDS:
        return False
    actor = _clean_str(raw_reading.get('actor'))
    if actor is None:
        return False
    value = raw_reading.get('value')
    norm_val = _normalize_reading_value(kind, value)
    if norm_val is None:
        return False
    stored_val = norm_val if kind == 'rate_band' else copy.deepcopy(value)
    quote = raw_reading.get('quote')
    quote_str = quote if isinstance(quote, str) else ''
    at_ms = raw_reading.get('at_ms')
    if at_ms is not None and type(at_ms) is not int:
        at_ms = None
    rid = raw_reading.get('id')
    if rid is not None:
        rid = str(rid).strip() or None
    if rid is None:
        rid = 'rd-' + sources.digest([
            row['row_id'], actor, kind, stored_val, quote_str, raw_reading.get('evidence_ref'),
        ])[:16]
    entry = {
        'id': rid,
        'actor': actor,
        'at_ms': at_ms,
        'key': str(raw_reading.get('key') or row['key']),
        'kind': kind,
        'value': stored_val,
        'evidence_ref': raw_reading.get('evidence_ref'),
        'quote': quote_str,
    }
    if not evidence(row, entry):
        return False
    entry['grounded'] = True
    existing = row.setdefault('readings', [])
    dkey = _reading_dedup_key(entry)
    for cur in existing:
        if _reading_dedup_key(cur) == dkey:
            cur['grounded'] = True
            return False
    existing.append(entry)
    return True


def _verdict_dedup_key(entry):
    if entry.get('id') is not None and str(entry['id']).strip():
        return ('id', str(entry['id']).strip())
    return (
        'tuple',
        str(entry.get('actor') or ''),
        str(entry.get('kind') or entry.get('verdict') or ''),
        sources.encode(entry.get('value')),
        str(entry.get('quote') or ''),
        str(entry.get('evidence_ref') or ''),
    )


def _attach_verdict(row, raw_verdict, default_actor):
    require(isinstance(raw_verdict, dict), 'invalid-verdict')
    entry = copy.deepcopy(raw_verdict)
    entry.pop('row_id', None)
    if not _clean_str(entry.get('actor')):
        entry['actor'] = default_actor
    entry['grounded'] = evidence(row, entry)
    existing = row.setdefault('verdicts', [])
    dkey = _verdict_dedup_key(entry)
    for cur in existing:
        if _verdict_dedup_key(cur) == dkey:
            cur['grounded'] = evidence(row, cur)
            return False
    existing.append(entry)
    return True


def _reattach_pending_readings(state, row):
    pending = state.get('pending_readings')
    if not pending:
        return
    remaining = []
    row_url = canonical(row['href']) if row.get('href') else ''
    alt_set = set(map(str, row.get('alternate_ids', [])))
    src_ids = {str(s.get('source_id')) for s in row.get('sources', []) if s.get('source_id') is not None}
    if row.get('source') and row.get('source_id') is not None:
        src_ids.add(str(row['source_id']))
        src_ids.add(f"{row['source']}:{row['source_id']}")
        if row.get('board'):
            src_ids.add(f"{row['source']}:{row['board']}:{row['source_id']}")
    for s in row.get('sources', []):
        if s.get('source') and s.get('source_id') is not None:
            src_ids.add(f"{s['source']}:{s['source_id']}")
            if s.get('board'):
                src_ids.add(f"{s['source']}:{s['board']}:{s['source_id']}")
    for item in pending:
        target = str(item.get('key') or item.get('row_id') or item.get('href') or '')
        matched = (
            target == row['row_id']
            or target == row['key']
            or target in alt_set
            or target in src_ids
        )
        if not matched and target.startswith(('http://', 'https://')) and row_url:
            try:
                matched = (canonical(target) == row_url)
            except sources.INVALID:
                matched = False
        if not matched and target and target == ((row.get('fields') or {}).get('title') or ''):
            matched = True
        if matched:
            _attach_reading(row, item)
        else:
            remaining.append(item)
    state['pending_readings'] = remaining


def _merge_item(state, refs, incoming, at_ms, seeded, prior_clusters=None):
    rows = state.setdefault('rows', {})
    row_id = _match_row_id(refs, incoming)
    inc_fields = _normalize_fields(incoming.get('fields'), incoming)
    inc_href = incoming.get('href') or incoming.get('url') or None
    inc_text = text_of(incoming)
    inc_link = _source_link(incoming)

    if row_id is None:
        row_id = _new_row_id(incoming, rows)
        open_flag = bool(incoming.get('open', True))
        cluster = incoming.get('cluster') or _compute_cluster(inc_fields, row_id)
        cluster_seen = bool(prior_clusters) and cluster in prior_clusters
        row = {
            'row_id': row_id,
            'id': row_id,
            'key': row_id,
            'href': inc_href,
            'cluster': cluster,
            'checked': bool(incoming.get('checked', False)),
            'open': open_flag,
            'closed_by': None if open_flag else list(_source_key(incoming)),
            'new': bool(seeded and open_flag and not cluster_seen),
            'source': incoming.get('source') or '',
            'board': incoming.get('board'),
            'source_id': str(incoming.get('source_id') or ''),
            'sources': [inc_link] if inc_link else [],
            'alternate_ids': list(incoming.get('alternate_source_ids') or []),
            'fields': inc_fields,
            'unknowns': list(incoming.get('unknowns') or []),
            'text': inc_text,
            'text_source': list(_source_key(incoming)),
            'media_type': incoming.get('media_type'),
            'posted': incoming.get('posted'),
            'updated_at': incoming.get('updated_at'),
            'first_seen_ms': at_ms,
            'last_seen_ms': at_ms,
            'revisions': [],
            'readings': [],
            'decisions': [],
            'corrections': [],
            'checks': [],
            'verdicts': [],
        }
        rows[row_id] = row
    else:
        row = rows[row_id]
        was_checked = bool(row.get('checked'))
        same_source = (_source_key(row) == _source_key(incoming))
        if inc_link:
            _unique(row.setdefault('sources', []), inc_link)
        for aid in incoming.get('alternate_source_ids') or []:
            _unique(row.setdefault('alternate_ids', []), str(aid))
        if not same_source and incoming.get('source_id'):
            _unique(row.setdefault('alternate_ids', []), str(incoming['source_id']))
        if incoming.get('checked') is True:
            row['checked'] = True
        if incoming.get('media_type') and not row.get('media_type'):
            row['media_type'] = incoming['media_type']
        if same_source:
            if not row.get('href') and inc_href:
                row['href'] = inc_href
            changes = {}
            for k, v in inc_fields.items():
                if v is not None and row['fields'].get(k) != v:
                    changes[k] = v
            open_changed = ('open' in incoming and type(incoming['open']) is bool
                            and row.get('open') != incoming['open'])
            text_owner = row.get('text_source')
            can_replace_text = (
                text_owner is None
                or list(_source_key(incoming)) == list(text_owner)
                or len(inc_text) >= len(row.get('text', ''))
            )
            text_changed = bool(inc_text) and inc_text != row.get('text', '') and can_replace_text
            if changes or open_changed or text_changed:
                row.setdefault('revisions', []).append({
                    'at_ms': row.get('last_seen_ms'),
                    'source': row.get('source'),
                    'open': row.get('open'),
                    'fields': copy.deepcopy(row['fields']),
                })
                for k, v in changes.items():
                    row['fields'][k] = copy.deepcopy(v)
                if open_changed:
                    # Do not let a Greenhouse default open=True silently reopen a row
                    # that another source explicitly closed.
                    if incoming['open'] is False or row.get('closed_by') is None or list(row['closed_by']) == list(_source_key(incoming)):
                        row['open'] = incoming['open']
                        if not row['open']:
                            row['new'] = False
                            row['closed_by'] = list(_source_key(incoming))
                        else:
                            row['closed_by'] = None
                if text_changed:
                    row['text'] = inc_text
                    row['text_source'] = list(_source_key(incoming))
        else:
            # Cross-source merge: preserve original row_id/key, fill missing fields,
            # record provenance/revision, upgrade unchecked snippet -> checked full text,
            # and honor explicit closed status.
            _unique(row.setdefault('revisions', []), {
                'at_ms': at_ms,
                'source': incoming.get('source'),
                'source_id': incoming.get('source_id'),
                'href': inc_href,
                'open': incoming.get('open'),
                'fields': copy.deepcopy(inc_fields),
            })
            upgraded = (not was_checked) and (incoming.get('checked') is True)
            if upgraded and incoming.get('source') and incoming.get('source_id'):
                if row.get('source_id'):
                    _unique(row.setdefault('alternate_ids', []), str(row['source_id']))
                row['source'] = incoming['source']
                row['board'] = incoming.get('board')
                row['source_id'] = str(incoming['source_id'])
            for k, v in inc_fields.items():
                if v is not None and (upgraded or row['fields'].get(k) is None):
                    row['fields'][k] = copy.deepcopy(v)
            if incoming.get('open') is False:
                row['open'] = False
                row['new'] = False
                row['closed_by'] = list(_source_key(incoming))
            if inc_text and (not row.get('text') or upgraded or (incoming.get('checked') and len(inc_text) > len(row.get('text', '')))):
                row['text'] = inc_text
                row['text_source'] = list(_source_key(incoming))
                if incoming.get('media_type') is None and upgraded:
                    row['media_type'] = None
        if row.get('cluster') == row['row_id']:
            row['cluster'] = _compute_cluster(row['fields'], row['row_id'])
        if incoming.get('posted') is not None and row.get('posted') is None:
            row['posted'] = incoming['posted']
        if incoming.get('updated_at') is not None:
            row['updated_at'] = incoming['updated_at']
        row['last_seen_ms'] = at_ms

    # Update reference index and re-evaluate readings against current source text.
    refs[('id', row_id)] = row_id
    refs[('key', str(row['key']))] = row_id
    if row.get('href'):
        c = canonical(row['href'])
        if c:
            refs[('url', c)] = row_id
    if inc_href:
        c = canonical(inc_href)
        if c:
            refs[('url', c)] = row_id
    if incoming.get('source') and incoming.get('source_id'):
        refs[('src', _source_key(incoming))] = row_id

    _reattach_pending_readings(state, row)
    for rd in row.get('readings', []):
        rd['grounded'] = evidence(row, rd)
    return row_id


def ingest(state, result):
    """Ingest one decoded source batch into `state`.

    First successful seed for a source stream makes postings searchable with
    `new = False`. Subsequent passes mark brand-new postings `new = True` while
    never duplicating cross-source rows and closing disappeared board postings.
    """
    rows = state.setdefault('rows', {})
    sync = state.setdefault('sync', {})
    sync_key = result.get('sync_key') or result.get('key') or result.get('family') or result.get('source')
    require(isinstance(sync_key, str) and bool(sync_key), 'invalid-batch')
    at_ms = result.get('at_ms', result.get('at', 0))
    items = result.get('items', result.get('rows', []))
    require(isinstance(items, list), 'invalid-batch')
    refs = _build_refs(rows)
    family = result.get('family') or result.get('source')
    target = result.get('target')
    sync_active = {k: v for k, v in sync.items() if v is not None}
    sync_lower = {str(k).casefold() for k in sync_active}
    seeded = (
        (sync_key.casefold() in sync_lower)
        or (bool(family) and str(family).casefold() in sync_lower)
        or (bool(target) and str(target).casefold() in sync_lower)
        or (bool(family) and bool(target) and f'{family}/{target}'.casefold() in sync_lower)
    )
    prior_clusters = {
        effective(r)['cluster']
        for r in rows.values()
        if not r.get('new', False)
    }
    seen_ids = set()
    changed = set()
    for item in items:
        inc = copy.deepcopy(item)
        if 'source' not in inc:
            inc['source'] = result.get('family') or result.get('source') or sync_key
        if 'board' not in inc and result.get('family') == 'greenhouse':
            inc['board'] = result.get('target')
        rid = _merge_item(state, refs, inc, at_ms, seeded, prior_clusters=prior_clusters)
        seen_ids.add(rid)
        changed.add(rid)

    # A clean Greenhouse board fetch lists all currently open jobs for that board;
    # previously open postings from that board missing in this fetch are now closed.
    if family == 'greenhouse' and target and str(target).casefold() != 'greenhouse' and not result.get('errors'):
        board_cf = str(target).casefold()
        for rid, row in rows.items():
            if rid in seen_ids or not row.get('open', True):
                continue
            href_board = None
            if isinstance(row.get('href'), str) and row['href']:
                try:
                    chref = canonical(row['href'])
                    parsed = sources.urlsplit(chref)
                    if (parsed.hostname or '').lower() == 'boards.greenhouse.io':
                        parts = [pt for pt in parsed.path.split('/') if pt]
                        if len(parts) >= 2 and parts[1] == 'jobs':
                            href_board = parts[0].casefold()
                except sources.INVALID:
                    href_board = None
            from_board = (
                (row.get('source') == 'greenhouse' and str(row.get('board') or '').casefold() == board_cf)
                or href_board == board_cf
                or any(
                    s.get('source') == 'greenhouse' and str(s.get('board') or '').casefold() == board_cf
                    for s in row.get('sources') or []
                )
            )
            if from_board:
                row.setdefault('revisions', []).append({
                    'at_ms': row.get('last_seen_ms'),
                    'source': 'greenhouse',
                    'open': row.get('open'),
                    'fields': copy.deepcopy(row['fields']),
                })
                row['open'] = False
                row['new'] = False
                row['closed_by'] = ['greenhouse', board_cf, str(row.get('source_id') or '')]
                row['last_seen_ms'] = at_ms
                changed.add(rid)

    sync[sync_key] = result.get('position', result.get('event_id', at_ms))
    return sorted(changed)


def _import_row(state, refs, raw_row, actor):
    rows = state.setdefault('rows', {})
    rec = copy.deepcopy(raw_row)
    require(isinstance(rec, dict), 'invalid-row')
    orig_id = _clean_str(str(rec.get('row_id') or rec.get('id') or ''))
    href = rec.get('href') or rec.get('url') or None
    if href:
        href = sources.validate_url(href)
    fields = _normalize_fields(rec.get('fields'), rec)
    require(fields.get('title') is not None, 'invalid-row')
    raw_src = _normalize_fields(rec['raw_fields'], None) if isinstance(rec.get('raw_fields'), dict) else None
    base_fields = raw_src if (raw_src is not None and raw_src.get('title') is not None) else fields
    matched_id = _match_row_id(refs, rec)
    if orig_id and orig_id in rows:
        row_id = orig_id
    elif matched_id is not None:
        row_id = matched_id
    else:
        row_id = orig_id or _new_row_id(rec, rows)
    key = _clean_str(str(rec.get('key') or '')) or row_id
    raw_checked = rec.get('checked')
    raw_open = rec.get('open')
    if type(raw_open) is bool:
        imp_open = raw_open
    elif isinstance(raw_checked, str) and raw_checked.strip().casefold() == 'closed':
        imp_open = False
    else:
        imp_open = True
    if type(raw_checked) is bool:
        imp_checked = raw_checked
    elif isinstance(raw_checked, str):
        cw = raw_checked.strip().casefold()
        if cw in ('open', 'verified', 'true', 'yes', 'checked'):
            imp_checked = True
        elif cw == 'closed':
            imp_checked = bool(rec.get('checks')) or str(rec.get('source') or '') in ('greenhouse', 'feed')
        else:
            imp_checked = False
    else:
        imp_checked = bool(rec.get('checks'))
    if row_id not in rows:
        rows[row_id] = {
            'row_id': row_id,
            'id': row_id,
            'key': key,
            'href': href,
            'cluster': rec.get('cluster') or _compute_cluster(base_fields, row_id),
            'checked': imp_checked,
            'open': imp_open,
            'closed_by': None if imp_open else ['import', '', row_id],
            'new': False if not imp_open else bool(rec.get('new', False)),
            'source': str(rec.get('source') or ''),
            'board': rec.get('board'),
            'source_id': str(rec.get('source_id') or row_id),
            'sources': list(rec.get('sources') or ([_source_link(rec)] if rec.get('source') else [])),
            'alternate_ids': [str(x) for x in rec.get('alternate_ids', [])],
            'fields': copy.deepcopy(base_fields),
            'unknowns': list(rec.get('unknowns') or []),
            'text': text_of(rec),
            'media_type': sources._detect_image_media(
                rec.get('media_type'), rec.get('content_type'), rec.get('mime_type'),
                rec.get('format'), rec.get('kind'), rec.get('type'),
            ) or rec.get('media_type'),
            'posted': rec.get('posted'),
            'updated_at': rec.get('updated_at'),
            'first_seen_ms': rec.get('first_seen_ms', rec.get('first_seen', 0)),
            'last_seen_ms': rec.get('last_seen_ms', rec.get('last_seen', 0)),
            'revisions': list(rec.get('revisions') or []),
            'readings': [],
            'decisions': [],
            'corrections': [],
            'checks': [],
            'verdicts': [],
        }
    row = rows[row_id]
    if not imp_open:
        row['open'] = False
        row['new'] = False
        if row.get('closed_by') is None:
            row['closed_by'] = ['import', '', row_id]
    if orig_id and orig_id != row_id:
        _unique(row.setdefault('alternate_ids', []), orig_id)
    for k, v in base_fields.items():
        if v is not None and row['fields'].get(k) is None:
            row['fields'][k] = copy.deepcopy(v)
    if not row.get('text') and text_of(rec):
        row['text'] = text_of(rec)
    for list_field in ('alternate_ids', 'sources', 'revisions', 'unknowns'):
        for val in rec.get(list_field) or []:
            item_val = str(val) if list_field == 'alternate_ids' else val
            _unique(row.setdefault(list_field, []), item_val)
    for d in rec.get('decisions') or []:
        _unique(row.setdefault('decisions', []), d)
    if not rec.get('decisions'):
        if isinstance(rec.get('decision'), dict):
            _unique(row.setdefault('decisions', []), rec['decision'])
        elif isinstance(rec.get('decision'), str) and rec['decision'].strip():
            w = rec['decision'].strip()
            _unique(row.setdefault('decisions', []), {'kind': w, 'decision': w, 'value': w, 'reason': ''})
    for c in rec.get('corrections') or []:
        _unique(row.setdefault('corrections', []), c)
    for ch in rec.get('checks') or []:
        _unique(row.setdefault('checks', []), ch)
        if isinstance(ch, dict) and ch.get('checked') is True:
            row['checked'] = True
    for rd in rec.get('readings') or []:
        _attach_reading(row, rd, actor)
    for f in rec.get('fields_log') or []:
        _attach_reading(row, f, actor)
    for v in rec.get('verdicts') or []:
        _attach_verdict(row, v, actor)

    refs[('id', row_id)] = row_id
    refs[('key', str(row['key']))] = row_id
    if row.get('href'):
        c = canonical(row['href'])
        if c:
            refs[('url', c)] = row_id
    if row.get('source') and row.get('source_id'):
        refs[('src', _source_key(row))] = row_id
    _reattach_pending_readings(state, row)


def load(state, packet, actor):
    """Merge portable records, profile, sync marks, and attributed readings.

    Never replays local actions or sends outside requests. Each attributed
    reading/verdict is imported once; provenance and dissent are retained.
    """
    require(isinstance(packet, dict), 'invalid-packet')
    if isinstance(packet.get('packet'), dict):
        packet = packet['packet']
    rows = state.setdefault('rows', {})
    refs = _build_refs(rows)

    row_list = packet.get('rows')
    store_pkg = packet.get('store') if isinstance(packet.get('store'), dict) else None
    if row_list is None and store_pkg is not None:
        row_list = store_pkg.get('rows')
    if row_list is not None:
        require(isinstance(row_list, list), 'invalid-rows')
        for item in row_list:
            _import_row(state, refs, item, actor)

    prof = packet.get('profile') if 'profile' in packet else (store_pkg.get('profile') if store_pkg else None)
    if prof is not None:
        require(isinstance(prof, dict), 'invalid-profile')
        if 'hard' in prof and prof['hard'] is not None:
            require(isinstance(prof['hard'], dict), 'invalid-profile')
        if 'terms' in prof and prof['terms'] is not None:
            require(isinstance(prof['terms'], list)
                    and all(isinstance(t, str) for t in prof['terms']), 'invalid-profile')
        state['profile'] = copy.deepcopy(prof)

    sync_in = packet.get('sync') if 'sync' in packet else (store_pkg.get('sync') if store_pkg else None)
    if sync_in is not None:
        require(isinstance(sync_in, dict), 'invalid-sync')
        state.setdefault('sync', {}).update(copy.deepcopy(sync_in))

    readings_in = packet.get('readings')
    if readings_in is not None:
        if isinstance(readings_in, dict):
            rd_rows = readings_in.get('rows', [])
        elif isinstance(readings_in, list):
            rd_rows = readings_in
        else:
            raise sources.Refused('invalid-readings')
        require(isinstance(rd_rows, list), 'invalid-readings')
        pending = state.setdefault('pending_readings', [])
        for rd in rd_rows:
            require(isinstance(rd, dict), 'invalid-reading')
            rd_kind = _clean_str(rd.get('kind') or rd.get('field'))
            rd_actor = _clean_str(rd.get('actor'))
            if rd_kind not in STANDARD_FIELDS or rd_actor is None:
                continue
            candidates = [rd.get(k) for k in ('key', 'row_id', 'href') if rd.get(k) is not None]
            require(
                bool(candidates)
                and any(type(c) in (str, int) and bool(str(c).strip()) for c in candidates),
                'invalid-reading',
            )
            row = None
            for cand in candidates:
                if type(cand) in (str, int) and str(cand).strip():
                    row = find_row(rows, str(cand).strip())
                    if row is not None:
                        break
            if row is not None:
                _attach_reading(row, rd)
            else:
                entry = copy.deepcopy(rd)
                entry['actor'] = rd_actor
                dkey = _reading_dedup_key(entry)
                if not any(_reading_dedup_key(p) == dkey for p in pending):
                    pending.append(entry)

    # Support top-level portable tables (fields/verdicts/decisions/checks/corrections).
    for rd in packet.get('fields') or []:
        require(isinstance(rd, dict), 'invalid-field')
        target = rd.get('row_id') or rd.get('key')
        row = find_row(rows, target)
        if row is not None:
            _attach_reading(row, rd, actor)
    for table in ('decisions', 'checks', 'corrections', 'verdicts'):
        entries = packet.get(table)
        if not entries:
            continue
        require(isinstance(entries, list), f'invalid-{table}')
        for entry in entries:
            require(isinstance(entry, dict), f'invalid-{table}')
            row = find_row(rows, entry.get('row_id') or entry.get('key'))
            if row is None:
                continue
            item = copy.deepcopy(entry)
            item.pop('row_id', None)
            item.setdefault('actor', actor)
            if table == 'verdicts':
                _attach_verdict(row, item, actor)
                continue
            if table == 'checks' and item.get('checked') is True:
                row['checked'] = True
            _unique(row.setdefault(table, []), item)


def _format_decision(row):
    decisions = row.get('decisions') or []
    if not decisions:
        return None
    last = decisions[-1]
    if isinstance(last, str):
        return {'kind': last, 'decision': last, 'value': last, 'reason': ''}
    word = last.get('decision') or last.get('kind') or last.get('value') or ''
    return {
        'kind': word,
        'decision': word,
        'value': word,
        'reason': last.get('reason', ''),
        'actor': last.get('actor', ''),
        'at_ms': last.get('at_ms'),
    }


def _rate_group(fields):
    rb = fields.get('rate_band')
    if isinstance(rb, dict) and rb.get('currency') and rb.get('unit'):
        return (str(rb['currency']), str(rb['unit']))
    return ('unknown', 'unknown')


def effective(row):
    fields = _normalize_fields(row.get('fields'), row)
    for corr in row.get('corrections') or []:
        f = corr.get('field')
        if f in STANDARD_FIELDS:
            fields[f] = copy.deepcopy(corr.get('value'))
    unknowns = set(row.get('unknowns') or [])

    readings_out = []
    grounded_by_kind = {}
    actors_by_kind = {}
    for rd in row.get('readings') or []:
        kind = _clean_str(rd.get('kind') or rd.get('field'))
        actor = _clean_str(rd.get('actor'))
        if kind not in STANDARD_FIELDS or actor is None:
            continue
        is_grounded = evidence(row, rd)
        if not is_grounded:
            continue
        rd_view = copy.deepcopy(rd)
        rd_view['grounded'] = True
        readings_out.append(rd_view)
        norm_val = _normalize_reading_value(kind, rd.get('value'))
        if norm_val is not None:
            enc = sources.encode(norm_val)
            grounded_by_kind.setdefault(kind, {})[enc] = norm_val
            actors_by_kind.setdefault(kind, set()).add(actor.casefold())

    # Fill missing fields ONLY when all saved grounded readings agree on one value
    # across distinct actors. Never replace an explicit value or explicit unknown.
    for kind, val_map in grounded_by_kind.items():
        if kind in unknowns or kind not in STANDARD_FIELDS:
            continue
        if fields.get(kind) is None and len(val_map) == 1 and len(actors_by_kind.get(kind, ())) >= 2:
            fields[kind] = copy.deepcopy(next(iter(val_map.values())))

    cluster = row.get('cluster') or row['row_id']
    if cluster == row['row_id']:
        cluster = _compute_cluster(fields, row['row_id'])
    open_flag = bool(row.get('open', True))
    checked_raw = row.get('checked', False)
    if type(checked_raw) is bool:
        checked_flag = checked_raw
    elif isinstance(checked_raw, str):
        checked_flag = checked_raw.strip().casefold() in ('open', 'verified', 'true', 'yes', 'checked')
    else:
        checked_flag = False
    for corr in row.get('corrections') or []:
        if corr.get('field') == 'cluster' and corr.get('value'):
            cluster = corr['value']
        elif corr.get('field') == 'open' and type(corr.get('value')) is bool:
            open_flag = corr['value']
        elif corr.get('field') == 'checked' and type(corr.get('value')) is bool:
            checked_flag = corr['value']

    checked_out = 'closed' if not open_flag else checked_flag
    new_out = False if not open_flag else bool(row.get('new', False))
    dec = _format_decision(row)
    return {
        'row_id': row['row_id'],
        'id': row['row_id'],
        'key': row['key'],
        'href': row.get('href') or None,
        'cluster': cluster,
        'checked': checked_out,
        'open': open_flag,
        'new': new_out,
        'source': row.get('source', ''),
        'source_id': row.get('source_id', ''),
        'sources': copy.deepcopy(row.get('sources') or []),
        'alternate_ids': list(row.get('alternate_ids') or []),
        'revisions': copy.deepcopy(row.get('revisions') or []),
        'fields': fields,
        'readings': readings_out,
        'decision': dec,
        'decisions': copy.deepcopy(row.get('decisions') or []),
        'corrections': copy.deepcopy(row.get('corrections') or []),
        'checks': copy.deepcopy(row.get('checks') or []),
        'verdicts': copy.deepcopy(row.get('verdicts') or []),
        'unknowns': sorted(unknowns),
        'posted': row.get('posted'),
        'updated_at': row.get('updated_at'),
        'first_seen_ms': row.get('first_seen_ms', 0),
        'last_seen_ms': row.get('last_seen_ms', 0),
        'rate_group': list(_rate_group(fields)),
    }


def _exact_eq(actual, wanted):
    if actual is None:
        return False
    if type(actual) is bool or type(wanted) is bool:
        return type(actual) is bool and type(wanted) is bool and actual is wanted
    if type(actual) in (int, float) and type(wanted) in (int, float):
        return actual == wanted
    if type(actual) is type(wanted):
        return sources.encode(actual) == sources.encode(wanted)
    return False


def _match_field(view, key, wanted):
    fields = view['fields']
    rb = fields.get('rate_band')
    if key in ('min_rate', 'rate_min'):
        return isinstance(rb, dict) and type(wanted) in (int, float) and rb['min'] >= wanted
    if key in ('max_rate', 'rate_max'):
        return isinstance(rb, dict) and type(wanted) in (int, float) and rb['max'] <= wanted
    if key in ('currency', 'rate_currency'):
        return isinstance(rb, dict) and _exact_eq(rb.get('currency'), wanted)
    if key in ('unit', 'rate_unit'):
        return isinstance(rb, dict) and _exact_eq(rb.get('unit'), wanted)
    if key == 'rate_band' and isinstance(wanted, dict):
        if not isinstance(rb, dict):
            return False
        if 'currency' in wanted and not _exact_eq(rb.get('currency'), wanted['currency']):
            return False
        if 'unit' in wanted and not _exact_eq(rb.get('unit'), wanted['unit']):
            return False
        if 'min' in wanted and rb['min'] < wanted['min']:
            return False
        if 'max' in wanted and rb['max'] > wanted['max']:
            return False
        return True
    if key in ('since', 'before', 'deadline_before', 'deadline_after'):
        col = fields.get('deadline') if key.startswith('deadline') else view.get('posted')
        if col is None:
            return False
        if key.endswith('before'):
            return col < wanted
        return col >= wanted
    if key == 'exclude':
        if not isinstance(wanted, dict):
            return True
        return not any(_match_field(view, ek, ev) for ek, ev in wanted.items())
    if key == 'source':
        vals = wanted if isinstance(wanted, list) else [wanted]
        choices = [view.get('source')] + [s.get('source') for s in view.get('sources') or []]
        return any(_exact_eq(c, w) for c in choices for w in vals)
    if key == 'decision':
        dec = view.get('decision')
        word = dec['decision'] if isinstance(dec, dict) else dec
        vals = wanted if isinstance(wanted, list) else [wanted]
        return any(_exact_eq(word, w) for w in vals)
    if key in ('open', 'checked', 'new', 'cluster', 'row_id', 'key'):
        actual = view.get(key)
    else:
        actual = fields.get(key)
    if isinstance(wanted, list):
        return any(_exact_eq(actual, w) for w in wanted)
    return _exact_eq(actual, wanted)


def _matches_all(view, predicates):
    if not predicates:
        return True
    for k, wanted in predicates.items():
        if wanted is None:
            continue
        if not _match_field(view, k, wanted):
            return False
    return True


def _hard_predicate_already_failed(view, hard_filters):
    if not isinstance(hard_filters, dict) or not hard_filters:
        return False
    fields = view.get('fields') or {}
    rb = fields.get('rate_band')
    for k, wanted in hard_filters.items():
        if wanted is None:
            continue
        if k in (
            'min_rate', 'rate_min', 'max_rate', 'rate_max',
            'currency', 'rate_currency', 'unit', 'rate_unit', 'rate_band',
        ):
            if rb is not None and not _match_field(view, k, wanted):
                return True
        elif k in ('deadline_before', 'deadline_after'):
            if fields.get('deadline') is not None and not _match_field(view, k, wanted):
                return True
        elif k in ('since', 'before'):
            if view.get('posted') is not None and not _match_field(view, k, wanted):
                return True
        elif k == 'exclude':
            if isinstance(wanted, dict):
                for ek, ev in wanted.items():
                    if ev is None:
                        continue
                    if ek in ('open', 'checked', 'new', 'cluster', 'row_id', 'key', 'source', 'decision'):
                        if _match_field(view, ek, ev):
                            return True
                    elif fields.get(ek) is not None and _match_field(view, ek, ev):
                        return True
        elif k in ('open', 'checked', 'new', 'cluster', 'row_id', 'key', 'source', 'decision'):
            if not _match_field(view, k, wanted):
                return True
        else:
            if fields.get(k) is not None and not _match_field(view, k, wanted):
                return True
    return False


def _split_terms(value):
    if not value:
        return []
    if isinstance(value, str):
        if '"' in value:
            parts = [m.group(1) or m.group(2) for m in re.finditer(r'"([^"]+)"|(\S+)', value)]
        else:
            parts = value.split()
        return [p.strip().casefold() for p in parts if p and p.strip()]
    if isinstance(value, list):
        return [p.strip().casefold() for p in value if isinstance(p, str) and p.strip()]
    return []


def _score_row(view, raw_row, query_words, profile):
    fields = view['fields']
    title = (fields.get('title') or '').casefold()
    raw_src = text_of(raw_row)
    unesc_src = html.unescape(raw_src)
    src_text = raw_src.casefold()
    plain_src = _strip_tags(raw_src).casefold()
    norm_plain = _norm_ws(plain_src)
    tight_src = _norm_ws(TAG_RE.sub('', unesc_src)).casefold()
    # Query text matches title or source text, any case.
    query_haystack = (
        title + '\n' + _norm_ws(title) + '\n' + _norm_punct(title) + '\n'
        + src_text + '\n' + plain_src + '\n' + norm_plain + '\n'
        + _norm_punct(plain_src) + '\n' + tight_src
    )
    if query_words and not all(w in query_haystack for w in query_words):
        return None
    relevance = sum(11 if w in title else 10 for w in query_words)

    # Profile fit matches profile terms/skills/prefer/avoid.
    prof_haystack = ' '.join([
        title,
        (fields.get('company') or '').casefold(),
        (fields.get('location') or '').casefold(),
        (fields.get('country') or '').casefold(),
        plain_src,
        norm_plain,
        tight_src,
    ])
    pos_terms = []
    for k in ('terms', 'skills', 'prefer'):
        pos_terms.extend(_split_terms(profile.get(k)))
    neg_terms = _split_terms(profile.get('avoid'))
    def _word_in(term, hay):
        left = r'(?<!\w)' if term and term[0].isalnum() else ''
        right = r'(?!\w)' if term and term[-1].isalnum() else ''
        return re.search(left + re.escape(term) + right, hay) is not None

    matched = []
    fit = 0
    for w in pos_terms:
        if _word_in(w, prof_haystack):
            matched.append(w)
            fit += 110 if _word_in(w, title) else 100
        elif w in prof_haystack:
            matched.append(w)
            fit += 2 if w in title else 1
    avoided = []
    for w in neg_terms:
        if _word_in(w, prof_haystack):
            avoided.append(w)
            fit -= 100
        elif w in prof_haystack:
            avoided.append(w)
            fit -= 1

    out = copy.deepcopy(view)
    out['score'] = relevance
    out['fit'] = fit
    out['fit_reasons'] = {'matched': matched, 'avoid': avoided}
    return out


def _date_key(value):
    if type(value) in (int, float):
        return (1, value)
    return (0, str(value or ''))


def _sort_rows(rows, sort_mode):
    # Stable row_id tie-break last in every ordering.
    rows.sort(key=lambda r: str(r['row_id']))
    if sort_mode in ('score', 'relevance'):
        rows.sort(key=lambda r: (r['score'], r['fit']), reverse=True)
    elif sort_mode == 'fit':
        rows.sort(key=lambda r: (r['fit'], r['score']), reverse=True)
    elif sort_mode == 'profile':
        rows.sort(key=lambda r: (r['fit'] + r['score'], r['fit'], r['score']), reverse=True)
    elif sort_mode == 'rate':
        def rkey(r):
            rb = r['fields'].get('rate_band')
            if not isinstance(rb, dict):
                return (True, ('unknown', 'unknown'), 0, 0)
            return (False, (rb['currency'], rb['unit']), -rb['max'], -rb['min'])
        rows.sort(key=rkey)
    elif sort_mode in ('new', 'first_seen', 'first_seen_ms'):
        rows.sort(key=lambda r: _date_key(r.get('first_seen_ms')), reverse=True)
    elif sort_mode in ('date', 'posted', 'updated', 'updated_at', 'last_seen', 'last_seen_ms'):
        col = {'date': 'posted', 'updated': 'updated_at', 'last_seen': 'last_seen_ms'}.get(sort_mode, sort_mode)
        rows.sort(key=lambda r: _date_key(r.get(col)), reverse=True)
        rows.sort(key=lambda r: r.get(col) is None)
    elif sort_mode == 'deadline':
        rows.sort(key=lambda r: _date_key(r['fields'].get('deadline')))
        rows.sort(key=lambda r: r['fields'].get('deadline') is None)
    elif sort_mode in ('title', 'company'):
        rows.sort(key=lambda r: (
            not r['fields'].get(sort_mode),
            str(r['fields'].get(sort_mode) or '').casefold(),
        ))
    elif sort_mode in ('id', 'row_id', 'key'):
        rows.sort(key=lambda r: str(r['row_id']))
    else:
        raise sources.Refused('bad-sort')


def _collapse(rows):
    winners = {}
    for row in rows:
        cluster = row.get('cluster') or row['row_id']
        if cluster not in winners:
            winners[cluster] = row
        else:
            alts = winners[cluster].setdefault('alternate_ids', [])
            for ident in [row['row_id'], *row.get('alternate_ids', [])]:
                if ident != winners[cluster]['row_id']:
                    _unique(alts, ident)
    return list(winners.values())


def _compute_rate_groups(rows):
    groups = {}
    for row in rows:
        g = _rate_group(row['fields'])
        groups.setdefault(g, []).append(row['row_id'])
    return [{'currency': c, 'unit': u, 'ids': groups[(c, u)]} for c, u in sorted(groups)]


def project(state, args):
    rows = state.get('rows') or {}
    body = args.get('body') if isinstance(args, dict) and isinstance(args.get('body'), dict) else args
    require(isinstance(body, dict), 'invalid-query')
    mode = body.get('mode', 'profile')
    require(mode in ('raw', 'profile', 'new', 'get', 'search'), 'bad-mode')

    explicit_filters = dict(body.get('filters') or {})
    for key in (
        'country', 'remote', 'contract', 'company', 'location', 'source',
        'open', 'checked', 'decision', 'min_rate', 'max_rate', 'currency',
        'unit', 'since', 'before', 'deadline_before', 'deadline_after',
        'new', 'cluster', 'exclude',
    ):
        if key in body and body[key] is not None:
            explicit_filters[key] = body[key]

    if mode == 'new':
        explicit_filters['new'] = True
        explicit_filters.setdefault('open', True)

    if mode == 'get' or any(k in body and body[k] is not None for k in ('row_id', 'key', 'id')):
        ident = body.get('row_id') or body.get('key') or body.get('id')
        raw = find_row(rows, ident)
        if raw is None:
            return []
        view = effective(raw)
        return [view] if _matches_all(view, explicit_filters) else []

    use_profile = mode in ('profile', 'search')
    profile = (state.get('profile') or {}) if use_profile else {}
    hard_filters = dict(profile.get('hard') or {}) if use_profile else {}
    if use_profile and 'open' not in explicit_filters and 'open' not in hard_filters:
        hard_filters['open'] = True

    query_text = body.get('text')
    if query_text is None:
        query_text = body.get('q')
    if query_text is None:
        query_text = ''
    require(isinstance(query_text, str), 'invalid-text')
    query_words = _split_terms(query_text)

    ranked = []
    for raw_row in rows.values():
        view = effective(raw_row)
        # Enforce exact hard predicates BEFORE text ranking.
        if not _matches_all(view, hard_filters) or not _matches_all(view, explicit_filters):
            continue
        scored = _score_row(view, raw_row, query_words, profile)
        if scored is not None:
            ranked.append(scored)

    default_sort = 'profile' if use_profile else ('score' if query_words else 'id')
    sort_mode = body.get('sort') or default_sort
    _sort_rows(ranked, sort_mode)

    default_collapse = mode in ('profile', 'search', 'new')
    do_collapse = body.get('collapse', default_collapse)
    if do_collapse:
        ranked = _collapse(ranked)

    offset = sources.natural(body.get('offset', 0))
    limit_val = body.get('limit')
    if limit_val is not None:
        limit = sources.natural(limit_val)
        return ranked[offset:offset + limit]
    return ranked[offset:]


def read_fields(port, ctx, state, rev, args):
    """Return isolated per-posting text-reader requests for checked, open,
    on-profile, text-readable postings with open missing fields allowed by
    `ctx['limits']['reader_kinds']`.
    """
    limits = ctx.get('limits') or {}
    allowed_raw = [] if limits.get('reader_kinds') is None else limits.get('reader_kinds')
    require(
        isinstance(allowed_raw, list)
        and all(isinstance(k, str) and bool(k.strip()) for k in allowed_raw),
        'invalid-limits',
    )
    allowed = []
    for k in allowed_raw:
        ks = k.strip()
        if ks in READER_SUPPORTED_KINDS and ks not in allowed:
            allowed.append(ks)
    if not allowed:
        return []

    profile = state.get('profile') or {}
    hard_filters = dict(profile.get('hard') or {}) if isinstance(profile, dict) else {}

    rows = state.get('rows') or {}
    requests = []
    asked = set()
    for row_id in sorted(rows):
        row = rows[row_id]
        view = effective(row)
        if view['open'] is not True or view['checked'] is not True:
            continue
        if _hard_predicate_already_failed(view, hard_filters):
            continue
        if not _is_text_readable(row):
            continue
        source_text = text_of(row)
        fields = view['fields']
        unknowns = set(view.get('unknowns') or [])
        answered_kinds = {
            _clean_str(rd.get('kind') or rd.get('field'))
            for rd in (view.get('readings') or [])
            if rd.get('grounded', True)
        }
        missing_kinds = []
        for k in allowed:
            if k in unknowns or k in answered_kinds:
                continue
            if fields.get(k) is None and (row['row_id'], k) not in asked:
                missing_kinds.append(k)
                asked.add((row['row_id'], k))
        if not missing_kinds:
            continue
        requests.append({
            'row_id': row['row_id'],
            'key': row['key'],
            'kinds': missing_kinds,
            'text': source_text,
        })
    return requests


def presentation(rows, fmt):
    lines = []
    for row in rows:
        fields = row['fields']
        rb = fields.get('rate_band')
        if isinstance(rb, dict):
            money = f"{rb['min']}-{rb['max']} {rb['currency']}/{rb['unit']}"
        else:
            money = '?'
        dec = row.get('decision')
        dec_word = dec.get('decision', '') if isinstance(dec, dict) else (dec or '')
        href = canonical(row.get('href')) if row.get('href') else ''
        values = [
            row['row_id'], fields.get('title'), fields.get('company'),
            fields.get('country'), money, fields.get('deadline'), dec_word, href,
        ]
        lines.append([' '.join(str(v or '').split()) for v in values])
    headers = ['Row ID', 'Title', 'Company', 'Country', 'Rate', 'Deadline', 'Decision', 'Link']
    if fmt == 'markdown':
        def md_cell(val):
            return val.replace('<', '&lt;').replace('>', '&gt;').replace('|', '\\|')
        def cells(line):
            return ' | '.join(md_cell(v) for v in line)
        return '\n'.join([cells(headers), ' | '.join(['---'] * len(headers)), *map(cells, lines)])
    require(fmt == 'dashboard', 'bad-format')
    head = ''.join('<th>' + h + '</th>' for h in headers)
    body_html = ''.join(
        '<tr>' + ''.join('<td>' + html.escape(v) + '</td>' for v in line) + '</tr>'
        for line in lines
    )
    return (
        '<!doctype html><meta charset="utf-8"><title>Opportunities</title>'
        f'<h1>{len(rows)} opportunities</h1><table><tr>{head}</tr>{body_html}</table>'
    )


def _open_index(port, args, require_fresh=False):
    inputs, _ = sources.unwrap_args(args)
    handle = sources.validate_handle(inputs.get('index'))
    if handle is None:
        return {
            'ref': None,
            'rev': None,
            'state': {
                'rows': {},
                'profile': {},
                'sync': {},
                'consumed_events': [],
                'pending_readings': [],
            },
        }
    got = port.read('index', handle['ref'])
    require(isinstance(got, dict), 'invalid-read')
    status = got.get('status', 'done' if 'ref' in got and 'rev' in got else None)
    if status != 'done':
        raise StageStop(status if status in sources.STATUSES else 'held',
                        got.get('reason', 'read-failed'))
    loaded_rev = got.get('rev')
    if require_fresh and handle['rev'] is not None and loaded_rev != handle['rev']:
        raise StageStop('conflict', 'stale')
    raw = got.get('data')
    state = copy.deepcopy(raw) if isinstance(raw, dict) else {}
    state.setdefault('rows', {})
    state.setdefault('profile', {})
    state.setdefault('sync', {})
    state.setdefault('consumed_events', [])
    state.setdefault('pending_readings', [])
    expected_rev = handle['rev'] if require_fresh else loaded_rev
    return {'ref': got.get('ref', handle['ref']), 'rev': expected_rev, 'state': state}


def _commit_kind(port, kind, ref, expected_rev, data, verify_readback=False):
    committed = port.commit(kind, ref, expected_rev, data)
    require(isinstance(committed, dict), 'invalid-commit')
    status = committed.get('status', 'done' if 'ref' in committed and 'rev' in committed else None)
    if status == 'conflict':
        raise StageStop('conflict', committed.get('reason', 'conflict'))
    if status != 'done':
        raise StageStop(status if status in sources.STATUSES else 'unknown',
                        committed.get('reason', 'commit-failed'))
    return {'ref': committed['ref'], 'rev': committed['rev']}


def _record_decision(state, body, actor, now_ms):
    target = next(
        (body.get(k) for k in ('key', 'row_id', 'id', 'href') if body.get(k) is not None),
        None,
    )
    require(type(target) in (str, int) and bool(str(target).strip()), 'invalid-key')
    row = find_row(state['rows'], str(target).strip())
    require(row is not None, 'not-found')
    raw_decision = body.get('decision')
    require(isinstance(raw_decision, str) and bool(raw_decision.strip()), 'invalid-decision')
    decision = raw_decision.strip().casefold()
    reason = body.get('reason', '')
    if reason is None:
        reason = ''
    require(isinstance(reason, str), 'invalid-reason')

    if decision == 'correct':
        field = body.get('field')
        require(field in CORRECTABLE_FIELDS, 'invalid-field')
        row.setdefault('corrections', []).append({
            'field': field,
            'value': copy.deepcopy(body.get('value')),
            'reason': reason,
            'actor': actor,
            'at_ms': now_ms,
        })
    elif decision == 'check':
        checked = body.get('checked')
        require(type(checked) is bool, 'invalid-checked')
        row['checked'] = checked
        row.setdefault('checks', []).append({
            'checked': checked,
            'reason': reason,
            'actor': actor,
            'at_ms': now_ms,
        })
    else:
        require(decision in VALID_DECISIONS, 'invalid-decision')
        entry = {
            'kind': decision,
            'decision': decision,
            'value': decision,
            'reason': reason,
            'actor': actor,
            'at_ms': now_ms,
        }
        row.setdefault('decisions', []).append(entry)
        if decision == 'seen':
            row['new'] = False
    return row


def _refresh_state(state, inputs, body, port, ctx, day=None):
    progress = []
    failures = 0
    partial_failures = []

    res_handle = sources.validate_handle(inputs.get('results'))
    if res_handle is not None:
        got = port.read('results', res_handle['ref'])
        require(isinstance(got, dict), 'invalid-read')
        res_status = got.get('status', 'done' if 'ref' in got and 'rev' in got else None)
        if res_status != 'done':
            raise StageStop(
                got.get('status') if got.get('status') in sources.STATUSES else 'held',
                got.get('reason', 'read-failed'),
            )
        res_data = got.get('data')
        require(isinstance(res_data, dict), 'invalid-results')
        for batch in res_data.get('batches') or []:
            if not isinstance(batch, dict):
                failures += 1
                partial_failures.append({'reason': 'invalid-batch'})
                continue
            eid = batch.get('event_id')
            bsig = batch.get('sig') or sources.digest(batch.get('items', []))
            ckey = f'{eid}:{bsig}' if eid is not None else None
            consumed = state.setdefault('consumed_events', [])
            if ckey is not None and (ckey in consumed or eid in consumed):
                continue
            if not batch.get('ok'):
                board_name = batch.get('board') or batch.get('target')
                failures += 1
                partial_failures.append({
                    'event_id': eid,
                    'family': batch.get('family'),
                    'target': batch.get('target'),
                    'board': board_name,
                    'http_status': batch.get('http_status'),
                    'reason': batch.get('reason', 'source-failed'),
                })
                if ckey is not None:
                    consumed.append(ckey)
                continue
            batch_in = copy.deepcopy(batch)
            refresh_day = day.strip() if isinstance(day, str) and day.strip() else None
            b_day = batch_in.get('day').strip() if isinstance(batch_in.get('day'), str) and batch_in.get('day').strip() else None
            if refresh_day and b_day:
                batch_in['day'] = max(b_day, refresh_day)
            elif refresh_day:
                batch_in['day'] = refresh_day
            elif b_day:
                batch_in['day'] = b_day
            candidate = copy.deepcopy(state)
            try:
                ids = ingest(candidate, batch_in)
                if ckey is not None:
                    candidate.setdefault('consumed_events', []).append(ckey)
                state.clear()
                state.update(candidate)
                progress.extend(ids)
                if batch.get('errors'):
                    failures += len(batch['errors'])
                    partial_failures.extend(batch['errors'])
            except sources.INVALID as err:
                failures += 1
                partial_failures.append({'event_id': eid, 'reason': str(err) or 'ingest-failed'})

    for idx, fixture in enumerate(body.get('fixtures') or []):
        try:
            require(isinstance(fixture, dict), 'invalid-fixture')
            http_status = fixture.get('status', 200)
            require(http_status in (200, 'ok'), 'fixture-failed')
            family = fixture.get('family') or fixture.get('source')
            target = fixture.get('board') or fixture.get('target') or family
            decoded = sources.decode(family, target, fixture.get('body'))
            sync_key = f'{family}:{target.casefold()}' if family == 'greenhouse' else family
            batch = {
                'family': family,
                'target': target,
                'sync_key': sync_key,
                'day': day.strip() if isinstance(day, str) and day.strip() else None,
                'at_ms': ctx['now_ms'],
                'items': decoded['items'],
            }
            if 'position' in fixture:
                batch['position'] = fixture['position']
            candidate = copy.deepcopy(state)
            ids = ingest(candidate, batch)
            state.clear()
            state.update(candidate)
            progress.extend(ids)
            if decoded['errors']:
                failures += len(decoded['errors'])
                partial_failures.extend(decoded['errors'])
        except sources.INVALID as err:
            failures += 1
            partial_failures.append({'fixture': idx, 'reason': str(err) or 'fixture-failed'})

    failed_boards = []
    for pf in partial_failures:
        if not isinstance(pf, dict):
            continue
        name = pf.get('board') or pf.get('target')
        if isinstance(name, str) and name and name not in failed_boards:
            failed_boards.append(name)

    return {
        'ids': sorted(set(progress)),
        'count': len(state.get('rows', {})),
        'failed': failures,
        'partial': bool(failures),
        'failed_boards': failed_boards,
        'failures': partial_failures,
    }


def _check_index_rights(ctx, op):
    require(op in INDEX_OPS, 'unknown-operation')
    rights = ctx['rights']
    dotted = f'index.{op}'
    if rights.get(op) is True or rights.get(dotted) is True:
        return
    raise sources.Refused('not-permitted')


def _export_rows_with_text(state, projected_rows):
    raw_map = state.get('rows') or {}
    out = []
    for row in projected_rows:
        item = copy.deepcopy(row)
        item.pop('fit_reasons', None)
        item.pop('fit', None)
        item.pop('score', None)
        raw = raw_map.get(row['row_id'])
        if raw is not None:
            item['text'] = text_of(raw)
            item['raw_fields'] = copy.deepcopy(raw.get('fields') or _empty_fields())
            if raw.get('media_type') is not None:
                item['media_type'] = raw['media_type']
        out.append(item)
    return out


def _export_match_rows(projected_rows):
    out = []
    for rank, row in enumerate(projected_rows, start=1):
        item = copy.deepcopy(row)
        item.pop('fit_reasons', None)
        item.pop('fit', None)
        item.pop('score', None)
        item['rank'] = rank
        out.append(item)
    return out


def run(op, args, port):
    try:
        ctx = sources.check_context(port.context(), require_event_id=False)
        inputs, body = sources.unwrap_args(args)
        _check_index_rights(ctx, op)

        if op == 'query':
            opened = _open_index(port, args, require_fresh=False)
            state = opened['state']
            mode = body.get('mode', 'profile')
            if mode == 'reader':
                reqs = read_fields(port, ctx, state, opened['rev'], args)
                return response('done', rows=reqs, count=len(reqs))
            rows = project(state, body)
            rates = _compute_rate_groups(rows)
            return response('done', rows=rows, count=len(rows), rate_groups=rates)

        if op == 'export':
            opened = _open_index(port, args, require_fresh=False)
            state = opened['state']
            raw_rows = project(state, {'mode': 'raw', 'collapse': False})
            profile_rows = [
                r for r in project(state, {'mode': 'profile'})
                if r.get('open') is True and r.get('checked') != 'closed'
            ]
            rate_groups = _compute_rate_groups(profile_rows)
            fmt = body.get('format', 'markdown')
            render_rows = raw_rows if body.get('scope') == 'raw' else profile_rows
            md_text = presentation(render_rows, 'markdown')
            dash_html = presentation(render_rows, 'dashboard')

            store_rows = _export_rows_with_text(state, raw_rows)
            store_doc = {
                'rows': store_rows,
                'profile': copy.deepcopy(state.get('profile') or {}),
                'sync': copy.deepcopy(state.get('sync') or {}),
            }
            match_rows = _export_match_rows(profile_rows)
            matches_doc = {
                'rows': match_rows,
                'rate_groups': rate_groups,
                'markdown': md_text,
                'dashboard': dash_html,
            }

            store_in = sources.validate_handle(inputs.get('store'))
            matches_in = sources.validate_handle(inputs.get('matches'))
            store_h = _commit_kind(
                port, 'store',
                store_in['ref'] if store_in else None,
                store_in['rev'] if store_in else None,
                store_doc,
                verify_readback=False,
            )
            matches_h = _commit_kind(
                port, 'matches',
                matches_in['ref'] if matches_in else None,
                matches_in['rev'] if matches_in else None,
                matches_doc,
                verify_readback=False,
            )
            content = dash_html if fmt == 'dashboard' else md_text
            extra = {}
            if fmt == 'portable':
                all_readings = []
                for r in raw_rows:
                    all_readings.extend(copy.deepcopy(r.get('readings') or []))
                extra['packet'] = {
                    'rows': store_rows,
                    'profile': copy.deepcopy(state.get('profile') or {}),
                    'sync': copy.deepcopy(state.get('sync') or {}),
                    'readings': {'rows': all_readings},
                }
            return response(
                'done',
                outputs={'store': store_h, 'matches': matches_h},
                store=store_doc,
                matches=matches_doc,
                markdown=md_text,
                dashboard=dash_html,
                content=content,
                count=len(store_rows),
                match_count=len(profile_rows),
                **extra,
            )

        opened = _open_index(port, args, require_fresh=True)
        state = opened['state']

        if op == 'import':
            load(state, body, ctx['principal'])
            data = {'count': len(state.get('rows', {}))}
        elif op == 'decide':
            row = _record_decision(state, body, ctx['principal'], ctx['now_ms'])
            data = {
                'row_id': row['row_id'],
                'key': row['key'],
                'decision': _format_decision(row),
            }
        elif op == 'refresh':
            data = _refresh_state(state, inputs, body, port, ctx, day=args.get('day'))
        else:
            raise sources.Refused('unknown-operation')

        index_h = _commit_kind(port, 'index', opened['ref'], opened['rev'], state)

        if data.get('failed'):
            boards_tag = ','.join(data.get('failed_boards') or [])
            reason = f'partial:{boards_tag}' if boards_tag else 'partial'
        else:
            reason = ''
        return response('done', reason=reason, outputs={'index': index_h}, **data)

    except StageStop as stop:
        return response(stop.status, reason=stop.reason, outputs=stop.outputs, **stop.data)
    except sources.Refused as err:
        return response('refused', reason=str(err))
    except sources.INVALID:
        return response('refused', reason='invalid')
    except Exception:
        return response('unknown', reason='host-unavailable')
