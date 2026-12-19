"""Two private, separately authorized views of one pinned set of listings.

Both writes create fresh documents. Publication is the return of the pair of
handles, never an update to either member of an earlier generation.
"""

from html import escape
from urllib.parse import parse_qsl, quote, unquote, urlencode, urlsplit
from uuid import uuid4


_FILTERS = ('new', 'no_page', 'days', 'page')
_SELECTORS = {'view', 'kind', 'path'}
_PATHS = {'/jobs/': 'jobs', '/jobs/snapshot': 'snapshot'}
_KINDS = {'jobs': 'pages', 'snapshot': 'snapshot'}


class _Stop(Exception):
    def __init__(self, status, reason):
        super().__init__(reason)
        self.status = status
        self.reason = reason


def reply(status, reason, outputs=None, data=None):
    if status != 'done':
        outputs, data = {}, None
    return {'status': status, 'reason': reason, 'outputs': outputs or {}, 'data': data}


def _leaves(source, names):
    return {k: source[k] for k in names if k in source
            and (source[k] is None or type(source[k]) in (str, int, float, bool))}


def reading(item):
    shown = _leaves(item, ('id', 'key', 'kind', 'at_ms', 'actor', 'evidence_ref', 'value'))
    if isinstance(item.get('value'), dict):
        shown['value'] = _leaves(item['value'], ('value', 'unit'))
    return shown


def _https(href):
    if not isinstance(href, str) or not href.startswith('https://'):
        return None
    try:
        if urlsplit(href).hostname:
            return href
    except ValueError:
        return None


def project(row):
    shown = _leaves(row, ('key', 'row_id', 'cluster', 'first_ms', 'changed_ms', 'open',
                          'checked', 'company_id', 'rank', 'new'))
    fields = row.get('fields', {})
    shown['fields'] = _leaves(fields, ('title', 'contract', 'days', 'hours', 'result_paid'))
    if row.get('company_hidden'):
        shown.update(_leaves(row, ('hidden_reason',)))
    else:
        shown['fields'].update(_leaves(fields, ('company',)))
    shown['href'] = _https(row.get('href'))
    for key in ('missing', 'not_found'):
        shown[key] = [name for name in row.get(key, []) if isinstance(name, str)]
    shown['readings'] = [reading(item) for item in row.get('readings', [])]
    return shown


def _published(row):
    # The public form carries the reason in place of the company, not the source flag.
    if 'hidden_reason' in row and 'company' not in row['fields']:
        row = dict(row, company_hidden=True)
    return project(row)


def _find(row):
    shown = _leaves(row, ('id', 'actor', 'at_ms', 'source', 'status'))
    shown['fields'] = _leaves(row['fields'], ('title',))
    return shown


def _unchecked(rows, ctx):
    limits = ctx['limits']
    since = ctx['now_ms'] - limits['recent_hours'] * 3_600_000
    pending = sorted((_find(r) for r in rows if r['status'] == 'open'),
                     key=lambda r: (-r['at_ms'], r['id']))
    return [r for i, r in enumerate(pending) if i < limits['page_finds'] or r['at_ms'] >= since]


def _snapshot(generation, rows):
    ordered = sorted(rows, key=lambda r: (r['rank'], r['key']))
    best = {}
    for row in ordered:
        best.setdefault(row['company_id'], row['rank'])
    companies = sorted(best, key=lambda key: (best[key], key))
    return {'generation': generation, 'rows': ordered, 'companies': companies}


def _order(row):
    return (row['href'] is None, row['fields'].get('result_paid') is not True,
            row['rank'], row['key'])


def _read(port, pins, kind):
    pin = pins.get(kind)
    if not isinstance(pin, dict) or not all(isinstance(pin.get(k), str) for k in ('ref', 'rev')):
        raise _Stop('refused', 'missing pin')
    got = port.read(kind, pin['ref'])
    if got['status'] != 'done':
        raise _Stop('held', 'document unavailable')
    if got['ref'] != pin['ref'] or got['rev'] != pin['rev']:
        raise _Stop('conflict', 'stale pin')
    doc = got['data']
    if kind in _KINDS.values() and not isinstance(doc.get('generation'), str):
        raise _Stop('held', 'generation unavailable')
    return doc


def _fill(port, kind, document):
    try:
        got = port.commit(kind, None, None, document)
    except Exception:
        raise _Stop('unknown', 'write outcome unknown') from None
    if got['status'] in ('conflict', 'held'):
        raise _Stop(got['status'], 'generation not published')
    if got['status'] != 'done' or not all(isinstance(got.get(k), str) for k in ('ref', 'rev')):
        raise _Stop('unknown', 'write outcome unknown')
    return {'ref': got['ref'], 'rev': got['rev']}


def build(pins, port, ctx):
    matches = _read(port, pins, 'matches')
    finds = _read(port, pins, 'finds')
    rows = sorted(map(project, matches['rows']), key=_order)
    unchecked = _unchecked(finds['rows'], ctx)
    ids = [r['row_id'] for r in rows] + ['filed-' + f['id'] for f in unchecked]
    if len(set(ids)) != len(ids) or not all(ids):
        raise _Stop('held', 'ambiguous anchors')

    size = ctx['limits']['page_size']
    if type(size) is not int or size < 1:
        raise _Stop('held', 'invalid page size')
    generation = uuid4().hex
    pages = {'generation': generation, 'stale': False, 'page_size': size,
             'anchors': {name: '#' + name for name in ids}, 'rows': rows, 'finds': unchecked}
    snapshot = _snapshot(generation, rows)
    outputs = {'pages': _fill(port, 'pages', pages), 'snapshot': _fill(port, 'snapshot', snapshot)}
    return reply('done', 'generation ready', outputs)


def _view(pins, body):
    choices = [body[k] for k in ('view', 'kind') if k in body]
    if 'path' in body:
        choices.append(_PATHS.get(body['path'].split('#')[0].split('?')[0]))
    if not choices:
        choices = [view for view, kind in _KINDS.items() if kind in pins]
    if len(set(choices)) != 1 or choices[0] not in _KINDS:
        raise _Stop('refused', 'ambiguous view')
    return choices[0]


def _query(body):
    path = urlsplit(body.get('path', ''))
    pairs = [(k, body[k]) for k in _FILTERS if k in body]
    for source in (path.query, body.get('query', {}), body.get('filters', {})):
        if isinstance(source, str):
            pairs.extend(parse_qsl(source.removeprefix('?'), keep_blank_values=True))
        else:
            pairs.extend(source.items())
    query = {}
    for name, value in pairs:
        text = str(value)
        if name not in _FILTERS or not text.isdecimal():
            raise _Stop('refused', 'invalid filter')
        if name in ('new', 'no_page') and text not in ('0', '1'):
            raise _Stop('refused', 'invalid switch')
        if name in query and query[name] != int(text):
            raise _Stop('refused', 'invalid filter')
        query[name] = int(text)
    return query


def _anchor(body):
    anchors = [body[k].removeprefix('#') for k in ('anchor', 'fragment') if k in body]
    if '#' in body.get('path', ''):
        anchors.append(unquote(body['path'].partition('#')[2], errors='strict'))
    if len(set(anchors)) > 1:
        raise _Stop('refused', 'ambiguous anchor')
    return anchors[0] if anchors else None


def _matches(row, query):
    if not query.get('no_page') and row['href'] is None:
        return False
    if query.get('new') and row['new'] is not True:
        return False
    days = row['fields'].get('days')
    return 'days' not in query or (type(days) is int and days == query['days'])


def _link(label, query):
    suffix = '?' + urlencode(query) if query else ''
    return f'<a href="/jobs/{escape(suffix)}">{escape(label)}</a>'


def _switches(rows, query):
    base = {k: v for k, v in query.items() if k != 'page'}
    links = []
    for key, off, on in [('new', 'New', 'All'), ('no_page', 'Include feed-only', 'Page links only')]:
        target = base.copy()
        if not target.pop(key, 0):
            target[key] = 1
        count = sum(_matches(r, target) for r in rows)
        links.append(_link(f'{on if base.get(key) else off} ({count})', target))
    base.pop('days', None)
    days = {r['fields'].get('days') for r in rows}
    links.append(_link('All days', base))
    for day in sorted(d for d in days if type(d) is int):
        links.append(_link(f'{day} days', dict(base, days=day)))
    return '<nav>' + ' '.join(links) + '</nav>'


def _text(value):
    return 'unknown' if value is None else escape(str(value))


def _byline(item):
    value = item.get('value')
    if isinstance(value, dict):
        shown = _text(value.get('value')) + ' ' + _text(value.get('unit', ''))
    else:
        shown = _text(value)
    source = ', '.join(_text(item[k]) for k in ('key', 'evidence_ref', 'at_ms') if k in item)
    return f'<li>{_text(item.get("actor"))}: {_text(item.get("kind"))} {shown} ({source})</li>'


def _heading(anchor, fields):
    fragment = quote(anchor, safe='')
    return (f'<article id="{escape(anchor)}"><h2><a href="#{fragment}">'
            f'{_text(fields.get("title"))}</a></h2>')


def _card(row):
    fields = row['fields']
    company = fields.get('company', row.get('hidden_reason'))
    pay = 'Fixed' if fields.get('result_paid') else 'Hourly'
    link = (f'<a href="{escape(row["href"])}" rel="noreferrer noopener">Listing</a>'
            if row['href'] else 'Feed only')
    parts = [_heading(row['row_id'], fields), link, ' · New' if row['new'] else '',
             f'<p>{_text(company)} · {_text(fields.get("contract"))} · {pay}</p>',
             f'<p>Days: {_text(fields.get("days"))} · Hours: {_text(fields.get("hours"))} '
             f'· Rank: {_text(row["rank"])} · {_text(row["checked"])}</p>']
    for key, label in (('missing', 'Missing'), ('not_found', 'Not found on page')):
        if row[key]:
            parts.append(f'<p>{label}: {escape(", ".join(row[key]))}</p>')
    parts.append('<ul>' + ''.join(map(_byline, row['readings'])) + '</ul></article>')
    return ''.join(parts)


def _filed(find):
    return (_heading('filed-' + find['id'], find['fields'])
            + f'{_text(find["actor"])} · {_text(find["source"])} · {_text(find["at_ms"])}</article>')


_HEAD = """<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer"><title>Jobs</title>
<style>body{font:1rem/1.5 system-ui;max-width:40rem;margin:auto;padding:1rem;overflow-wrap:anywhere}
nav a{display:inline-block;padding:.65rem}article{border-top:1px solid #aaa;padding-block:1rem}
h2{font-size:1.2rem;margin:0}article:target{outline:2px solid}</style></head><body>"""


def _selection(rows, finds, query, anchor, size):
    # A direct link to a feed row opts in unless the query explicitly rules it out.
    if anchor is not None and any(r['row_id'] == anchor and r['href'] is None for r in rows):
        query.setdefault('no_page', 1)
    selected = [r for r in rows if _matches(r, query)]
    page = max(1, query.get('page', 1))
    if anchor is not None and not any('filed-' + f['id'] == anchor for f in finds):
        index = next((i for i, r in enumerate(selected) if r['row_id'] == anchor), None)
        if index is None:
            raise _Stop('refused', 'missing anchor in this selection')
        page = index // size + 1
    return page, len(selected), selected[(page - 1) * size:page * size]


def render(pages, body):
    if pages['stale'] is not False:
        raise _Stop('held', 'stale generation')
    query, anchor = _query(body), _anchor(body)
    if anchor is not None and anchor not in pages['anchors']:
        raise _Stop('refused', 'missing anchor')
    rows = [_published(r) for r in pages['rows']]
    finds = [_find(f) for f in pages['finds']]
    size = pages['page_size']
    page, count, cards = _selection(rows, finds, query, anchor, size)
    parts = [_HEAD, f'<h1>Jobs ({count})</h1>', _switches(rows, query)]
    parts.extend(map(_card, cards))
    if page > 1:
        parts.append(_link('Previous', dict(query, page=page - 1)))
    if page * size < count:
        parts.append(_link('Next', dict(query, page=page + 1)))
    parts.append(f'<h2>Unchecked finds ({len(finds)})</h2>')
    parts.extend(map(_filed, finds))
    parts.append('</body></html>')
    return {'generation': pages['generation'], 'html': ''.join(parts), 'count': count,
            'cards': cards, 'finds': finds}


def _authorized(ctx):
    route = ctx['route']
    return (ctx['paused'] is False and isinstance(ctx['principal'], str) and ctx['principal']
            and route['kind'] in ('bus', 'addressed') and route['from'] == ctx['principal']
            and isinstance(route['to'], str) and route['to']
            and isinstance(ctx['rights'], dict) and all(v is True for v in ctx['rights'].values()))


def _open(pins, body, port, ctx):
    view = _view(pins, body)
    if not ctx['rights'].get(view + '.read'):
        return reply('refused', 'not authorized')
    if view == 'snapshot':
        if set(body) - _SELECTORS or body.get('path', '/jobs/snapshot') != '/jobs/snapshot':
            return reply('refused', 'invalid snapshot request')
        doc = _read(port, pins, 'snapshot')
        if 'companies' not in doc or 'anchors' in doc:
            return reply('refused', 'wrong view')
        data = _snapshot(doc['generation'], map(_published, doc['rows']))
    else:
        if set(body).difference(_SELECTORS, _FILTERS) - {'query', 'filters', 'anchor', 'fragment'}:
            return reply('refused', 'invalid page request')
        data = render(_read(port, pins, 'pages'), body)
    return reply('done', 'private view', data=data)


def run(op, args, port):
    try:
        ctx = port.context()
        if not _authorized(ctx):
            return reply('refused', 'not authorized')
        pins, body = args['inputs'], args['body']
        if not isinstance(pins, dict) or not isinstance(body, dict):
            return reply('refused', 'invalid request')
        if op == 'build' and ctx['rights'].get('listings.build'):
            if body:
                return reply('refused', 'invalid build request')
            return build(pins, port, ctx)
        if op == 'open':
            return _open(pins, body, port, ctx)
        return reply('refused', 'not authorized')
    except _Stop as stop:
        return reply(stop.status, stop.reason)
    except Exception:
        return reply('held', 'private view unavailable')
