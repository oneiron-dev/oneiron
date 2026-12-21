"""Isolated source stage. No network client, provider key, or model here.

All reads, commits, handoffs, lookups, and host context flow strictly through
`port`. Never writes to stdout or stderr and never overrides host context with
fields supplied in an operation's body.
"""

import copy
from datetime import datetime, timezone
import hashlib
import html
import json
import re
import sys
from urllib.parse import parse_qsl, quote, urlsplit, urlunsplit

sys.dont_write_bytecode = True

STATUSES = ('done', 'held', 'refused', 'conflict', 'unknown')
ROUTE_KINDS = ('bus', 'addressed')
CLOSED_STATUSES = frozenset({'closed', 'expired', 'archived', 'filled', 'inactive'})
DAY_MS = 86_400_000

ROUTES = {'greenhouse': 'https://boards-api.greenhouse.io',
          'feed': 'https://feed.jobs.example',
          'discovery': 'https://search.jobs.example',
          'alexandria': 'https://alexandria.jobs.example'}

FORBIDDEN_PLAN_KEYS = frozenset({
    'url', 'href', 'uri', 'endpoint', 'redirect', 'location', 'next_url', 'follow_up',
    'headers', 'token', 'api_key', 'apikey', 'authorization', 'password',
    'credentials', 'credential', 'cookie', 'cookies', 'secret',
})
SECRET_QUERY_KEYS = frozenset({
    'api_key', 'apikey', 'token', 'access_token', 'password',
    'authorization', 'secret',
})

UNIT_MAP = {
    'hour': 'hour', 'hours': 'hour', 'hr': 'hour', 'hrs': 'hour', 'hourly': 'hour', 'h': 'hour',
    'day': 'day', 'days': 'day', 'daily': 'day', 'd': 'day',
    'month': 'month', 'months': 'month', 'mo': 'month', 'mos': 'month', 'mth': 'month', 'mths': 'month',
    'monthly': 'month', 'm': 'month',
    'year': 'year', 'years': 'year', 'yr': 'year', 'yrs': 'year', 'yearly': 'year',
    'annual': 'year', 'annually': 'year', 'annum': 'year', 'y': 'year',
    'pa': 'year', 'p.a.': 'year',
}
CURRENCY_SYMBOLS = {
    'us$': 'USD', 'ca$': 'CAD', 'c$': 'CAD', 'au$': 'AUD', 'a$': 'AUD',
    'nz$': 'NZD', 'sg$': 'SGD', 'hk$': 'HKD',
    '$': 'USD', '€': 'EUR', '£': 'GBP', '¥': 'JPY', '￥': 'JPY',
}
KNOWN_CURRENCIES = frozenset({
    'USD', 'EUR', 'GBP', 'CAD', 'AUD', 'NZD', 'CHF', 'JPY', 'CNY', 'INR',
    'SEK', 'NOK', 'DKK', 'PLN', 'BRL', 'MXN', 'SGD', 'HKD', 'KRW', 'ZAR',
    'ILS', 'AED', 'TWD', 'CZK', 'HUF', 'RON', 'TRY', 'PHP', 'THB', 'IDR',
    'MYR', 'VND', 'COP', 'CLP', 'PEN', 'ARS', 'NGN', 'KES', 'EGP', 'SAR',
})
NON_CURRENCY_WORDS = frozenset({
    'PER', 'MIN', 'MAX', 'DAY', 'HRS', 'YRS', 'MOS', 'MTH', 'ANN', 'EST', 'NET',
    'FOR', 'THE', 'AND', 'DOE', 'OTE', 'INC', 'LTD', 'LLC', 'USA', 'REM', 'TBD',
    'TBA', 'PAY', 'FEE', 'TAX', 'VIA', 'FTE', 'B2B', 'C2C',
})
BOARD_RE = re.compile(r'[A-Za-z0-9](?:[A-Za-z0-9_-]|\.(?=[A-Za-z0-9])){0,79}')
ISO_CURRENCY_RE = re.compile(r'(?<![A-Za-z])([A-Z]{3})(?![A-Za-z])')
ALNUM_CODE_RE = re.compile(r'\b([A-Za-z]+)\d+[A-Za-z0-9]*\b')
AMOUNT_RE = re.compile(
    r'(?<!\d)(?<!\.)(\d{1,3}(?:,\d{3})+(?:\.\d+)?|\d+(?:\.\d+)?)\s*([kK]|M(?![A-Za-z]))?(?!\d)'
)
UNIT_RE = re.compile(
    r'(?:/\s*(h|d|m|y)\b|'
    r'(?:/|\bper\s+|\b)'
    r'(?:(p\.a\.)(?!\w)|'
    r'(hours?|hourly|hrs?|days?|daily|months?|monthly|mos?|mths?|years?|yearly|yrs?|annual(?:ly)?|annum|pa)\b))',
    re.IGNORECASE,
)


class Refused(ValueError):
    pass


class StageStop(Exception):
    def __init__(self, status, reason='', outputs=None, data=None):
        super().__init__(reason)
        self.status = status
        self.reason = reason
        self.outputs = outputs if isinstance(outputs, dict) else {}
        self.data = data if isinstance(data, dict) else {}


INVALID = (
    ValueError, TypeError, KeyError, IndexError, AttributeError,
    OverflowError, RecursionError,
)


def require(condition, reason='invalid'):
    if not condition:
        raise Refused(reason)


def encode(obj):
    return json.dumps(obj, sort_keys=True, allow_nan=False, separators=(',', ':'))


def digest(value):
    return hashlib.sha256(encode(value).encode()).hexdigest()


def response(status, **data):
    reason = data.pop('reason', '')
    outputs = data.pop('outputs', {})
    if status not in STATUSES:
        status = 'refused'
    if not isinstance(outputs, dict):
        outputs = {}
    return {'status': status, 'reason': str(reason or ''), 'outputs': outputs, 'data': data}


def natural(n, reason='invalid'):
    require(type(n) is int and n >= 0, reason)
    return n


def check_context(ctx, require_event_id=True):
    require(isinstance(ctx, dict), 'invalid-context')
    principal = ctx.get('principal')
    route = ctx.get('route')
    require(
        isinstance(principal, str) and bool(principal.strip())
        and isinstance(route, dict)
        and route.get('kind') in ROUTE_KINDS
        and route.get('from') == principal
        and ((route.get('kind') == 'bus' and (route.get('to') is None or isinstance(route.get('to'), str)))
             or (isinstance(route.get('to'), str) and bool(route['to'].strip()))),
        'not-permitted',
    )
    rights = ctx.get('rights')
    require(isinstance(rights, dict), 'invalid-rights')
    paused = rights.get('paused') if 'paused' in rights else ctx.get('paused', False)
    require(type(paused) is bool, 'invalid-rights')
    now_ms = ctx.get('now_ms')
    require(type(now_ms) is int and now_ms >= 0, 'invalid-clock')
    limits = ctx.get('limits')
    if limits is None:
        limits = {}
    require(isinstance(limits, dict), 'invalid-limits')
    if require_event_id:
        event_id = ctx.get('event_id')
        require(isinstance(event_id, str) and bool(event_id.strip()), 'invalid-event-id')
    if paused is True:
        raise StageStop('held', 'paused')
    return ctx


def unwrap_args(args):
    require(isinstance(args, dict), 'invalid-args')
    if 'cutoff_ms' in args and args['cutoff_ms'] is not None:
        require(type(args['cutoff_ms']) is int, 'invalid-cutoff')
    if 'day' in args and args['day'] is not None:
        require(isinstance(args['day'], str) and bool(args['day'].strip()), 'invalid-day')
    if 'mode' in args and args['mode'] is not None:
        require(isinstance(args['mode'], str) and bool(args['mode'].strip()), 'invalid-mode')
    inputs = args.get('inputs')
    if inputs is None:
        inputs = {}
    require(isinstance(inputs, dict), 'invalid-inputs')
    body = args.get('body')
    if body is None:
        body = {}
    require(isinstance(body, dict), 'invalid-body')
    return inputs, body


def validate_handle(handle):
    if handle is None:
        return None
    require(isinstance(handle, dict), 'invalid-handle')
    ref = handle.get('ref')
    rev = handle.get('rev')
    require(isinstance(ref, str) and bool(ref.strip()), 'invalid-handle')
    require(rev is None or (isinstance(rev, str) and bool(rev.strip())), 'invalid-handle')
    return {'ref': ref, 'rev': rev}


def validate_url(url):
    require(isinstance(url, str), 'invalid-url')
    cleaned = url.strip()
    require(bool(cleaned) and cleaned.isprintable() and '\\' not in cleaned, 'invalid-url')
    parts = urlsplit(cleaned)
    require(parts.scheme in ('http', 'https') and bool(parts.hostname)
            and parts.username is None and parts.password is None, 'invalid-url')
    host = parts.hostname.lower().rstrip('.')
    require(bool(host) and not any(c.isspace() for c in host), 'invalid-url')
    return cleaned


def canonical_url(url):
    if not url:
        return ''
    cleaned = validate_url(url)
    parsed = urlsplit(cleaned)
    host = parsed.hostname.lower().rstrip('.')
    if host == 'job-boards.greenhouse.io':
        host = 'boards.greenhouse.io'
    if ':' in host:
        host = '[' + host + ']'
    port = parsed.port
    if port is not None and port != {'http': 80, 'https': 443}[parsed.scheme]:
        host = f'{host}:{port}'
    path = parsed.path.rstrip('/')
    return urlunsplit(('https', host, path, '', ''))


def normalize_unit(raw):
    if not isinstance(raw, str):
        return None
    return UNIT_MAP.get(raw.strip().lower())


def parse_bool_meta(value):
    if type(value) is bool:
        return value
    if isinstance(value, str):
        word = value.strip().casefold()
        if word in ('true', 'yes', '1', 'remote', 'fully remote', 'remote-only', 'anywhere'):
            return True
        if word in ('false', 'no', '0', 'onsite', 'on-site', 'in-office', 'office'):
            return False
    return None


def _number_to_int(value):
    if type(value) is int:
        return value if value >= 0 else None
    if type(value) is float and value >= 0 and value == int(value):
        return int(value)
    if isinstance(value, str):
        cleaned = value.strip().replace(',', '')
        if cleaned.isdigit():
            return int(cleaned)
        try:
            num = float(cleaned)
        except ValueError:
            return None
        if num >= 0 and num == int(num):
            return int(num)
    return None


def _detect_currency(text):
    for match in ISO_CURRENCY_RE.finditer(text):
        code = match.group(1)
        if code in KNOWN_CURRENCIES:
            return code
    lower = text.lower()
    for sym, code in CURRENCY_SYMBOLS.items():
        if sym in lower:
            return code
    upper = text.upper()
    for match in ISO_CURRENCY_RE.finditer(upper):
        code = match.group(1)
        if code in KNOWN_CURRENCIES:
            return code
    for match in ISO_CURRENCY_RE.finditer(text):
        code = match.group(1)
        if code not in NON_CURRENCY_WORDS:
            return code
    return None


def parse_rate_band(value):
    if value is None:
        return None
    if isinstance(value, dict):
        unit = normalize_unit(value.get('unit')) or normalize_unit(value.get('interval')) or normalize_unit(value.get('period'))
        currency = value.get('currency')
        if not isinstance(currency, str) or not currency.strip():
            raw_u = value.get('unit')
            if isinstance(raw_u, str) and raw_u.strip().upper() in KNOWN_CURRENCIES:
                currency = raw_u.strip().upper()
        if not isinstance(currency, str) or not currency.strip() or not unit:
            return None
        low = value.get('min') if 'min' in value else value.get('min_value')
        high = value.get('max') if 'max' in value else value.get('max_value')
        if low is None and high is None and 'rate' in value:
            low = high = value.get('rate')
        elif low is None and high is None and 'value' in value:
            low = high = value.get('value')
        elif low is None:
            low = high
        elif high is None:
            high = low
        min_v = _number_to_int(low)
        max_v = _number_to_int(high)
        if min_v is None or max_v is None or min_v > max_v:
            return None
        return {'min': min_v, 'max': max_v, 'currency': currency.strip().upper(), 'unit': unit}
    if not isinstance(value, str) or not value.strip():
        return None
    text = value.strip()
    currency = _detect_currency(text)
    unit_match = UNIT_RE.search(text)
    raw_unit = (unit_match.group(1) or unit_match.group(2) or unit_match.group(3)) if unit_match else None
    unit = normalize_unit(raw_unit) if raw_unit else None
    if not currency or not unit:
        return None
    amt_text = ALNUM_CODE_RE.sub(
        lambda m: m.group(0) if m.group(1).upper() in KNOWN_CURRENCIES else ' ',
        text,
    )
    raw_matches = AMOUNT_RE.findall(amt_text)
    if not raw_matches or len(raw_matches) > 2:
        return None
    raw_nums = []
    flags = []
    for num_str, scale_flag in raw_matches:
        num = float(num_str.replace(',', ''))
        if scale_flag in ('k', 'K'):
            num *= 1000.0
        elif scale_flag == 'M':
            num *= 1_000_000.0
        raw_nums.append(num)
        flags.append(scale_flag)
    if len(raw_nums) == 2 and not flags[0] and flags[1] in ('k', 'K') and raw_nums[0] < 1000 and raw_nums[0] * 1000.0 <= raw_nums[1]:
        raw_nums[0] *= 1000.0
    elif len(raw_nums) == 2 and not flags[0] and flags[1] == 'M' and raw_nums[0] < 1000 and raw_nums[0] * 1_000_000.0 <= raw_nums[1]:
        raw_nums[0] *= 1_000_000.0
    low = int(round(raw_nums[0]))
    high = int(round(raw_nums[-1]))
    if low < 0 or high < low:
        return None
    return {'min': low, 'max': high, 'currency': currency, 'unit': unit}


def new_sync_state():
    return {
        'tries': {},
        'seq': 0,
        'stopped_days': {},
        'pending_partials': [],
    }


def open_sync(port, args, require_fresh=True):
    inputs, _ = unwrap_args(args)
    handle = validate_handle(inputs.get('sync'))
    if handle is None:
        return {'ref': None, 'rev': None, 'data': new_sync_state()}
    got = port.read('sync', handle['ref'])
    require(isinstance(got, dict), 'invalid-read')
    status = got.get('status', 'done' if 'ref' in got and 'rev' in got else None)
    if status != 'done':
        raise StageStop(status if status in STATUSES else 'held', got.get('reason', 'read-failed'))
    loaded_rev = got.get('rev')
    if require_fresh and handle['rev'] is not None and loaded_rev != handle['rev']:
        raise StageStop('conflict', 'stale')
    raw = got.get('data')
    data = copy.deepcopy(raw) if isinstance(raw, dict) else new_sync_state()
    data.setdefault('tries', {})
    data.setdefault('seq', len(data['tries']))
    data.setdefault('stopped_days', {})
    data.setdefault('pending_partials', [])
    expected_rev = handle['rev'] if (require_fresh and handle['rev'] is not None) else loaded_rev
    return {'ref': got.get('ref', handle['ref']), 'rev': expected_rev, 'data': data}


def save(port, row):
    committed = port.commit('sync', row['ref'], row['rev'], row['data'])
    require(isinstance(committed, dict), 'invalid-commit')
    status = committed.get('status', 'done' if 'ref' in committed and 'rev' in committed else None)
    if status == 'conflict':
        raise StageStop('conflict', committed.get('reason', 'conflict'))
    if status != 'done':
        raise StageStop(status if status in STATUSES else 'unknown',
                        committed.get('reason', 'commit-failed'))
    row['ref'] = committed['ref']
    row['rev'] = committed['rev']
    return {'ref': row['ref'], 'rev': row['rev']}


def open_results(port, args):
    inputs, _ = unwrap_args(args)
    handle = validate_handle(inputs.get('results'))
    if handle is None:
        return {'ref': None, 'rev': None, 'data': {'batches': []}}
    got = port.read('results', handle['ref'])
    require(isinstance(got, dict), 'invalid-read')
    status = got.get('status', 'done' if 'ref' in got and 'rev' in got else None)
    if status != 'done':
        raise StageStop(status if status in STATUSES else 'held', got.get('reason', 'read-failed'))
    loaded_rev = got.get('rev')
    raw = got.get('data')
    data = copy.deepcopy(raw) if isinstance(raw, dict) else {'batches': []}
    data.setdefault('batches', [])
    return {'ref': got.get('ref', handle['ref']), 'rev': loaded_rev, 'data': data}


def save_results(port, res_row):
    committed = port.commit('results', res_row['ref'], res_row['rev'], res_row['data'])
    require(isinstance(committed, dict), 'invalid-commit')
    status = committed.get('status', 'done' if 'ref' in committed and 'rev' in committed else None)
    if status == 'conflict':
        raise StageStop('conflict', committed.get('reason', 'conflict'))
    if status != 'done':
        raise StageStop(status if status in STATUSES else 'unknown',
                        committed.get('reason', 'commit-failed'))
    res_row['ref'] = committed['ref']
    res_row['rev'] = committed['rev']
    return {'ref': res_row['ref'], 'rev': res_row['rev']}


def _reconcile_unknowns(port, row):
    changed = False
    for eid, rec in list(row['data']['tries'].items()):
        if rec.get('status') not in ('unknown', 'pending'):
            continue
        try:
            look = port.lookup(rec.get('handoff_kind', rec['family']), eid)
        except Exception:
            continue
        if isinstance(look, dict) and (
            look.get('status') == 'done'
            or (look.get('status') == 'held' and (look.get('receipt') or look.get('ref')))
        ):
            rec['status'] = 'handed_off'
            rec['receipt'] = look.get('receipt')
            rec['handoff_ref'] = look.get('ref')
            rec['reserved'] = True
            rec['reserve'] = 1
            changed = True
        elif rec.get('status') == 'pending' and isinstance(look, dict) and look.get('status') == 'unknown':
            rec['status'] = 'unknown'
            rec['reserved'] = True
            rec['reserve'] = 1
            changed = True
    return changed


def _target_url(family, target):
    base = ROUTES[family]
    if family == 'greenhouse':
        return f'{base}/v1/boards/{target}/jobs?content=true'
    if family == 'feed':
        return f'{base}/v1/jobs.json'
    if family == 'discovery':
        return f'{base}/v1/search?q={quote(target, safe="")}'
    if family == 'alexandria':
        return f'{base}/v1/search?q={quote(target, safe="")}'
    raise Refused('unknown-family')


def _limit_int(limits, key, default):
    if key not in limits or limits[key] is None:
        return default
    return natural(limits[key], 'invalid-limits')


def _host_day(args, ctx):
    day = args.get('day')
    if isinstance(day, str) and day.strip():
        return day.strip()
    return datetime.fromtimestamp(ctx['now_ms'] / 1000.0, tz=timezone.utc).strftime('%Y-%m-%d')


def _has_forbidden_plan_key(body):
    return any(isinstance(k, str) and k.strip().casefold() in FORBIDDEN_PLAN_KEYS for k in body)


def _check_plan_gates(ctx, body):
    rights = ctx['rights']
    if rights.get('plan') is not True:
        return 'refused', 'not-permitted'
    if _has_forbidden_plan_key(body):
        return 'refused', 'disallowed-key'
    family = body.get('family')
    if family == 'enrich':
        return 'refused', 'enrich-not-allowed'
    require(family in ROUTES, 'unknown-family')
    if rights.get('share') is not True:
        return 'held', 'no-share'
    if family in ('discovery', 'alexandria') and rights.get('lease') is not True:
        return 'held', 'no-lease'
    if family == 'discovery' and rights.get('paid') is not True:
        return 'held', 'no-paid'
    return None, None


def _family_quota_cap(family, limits):
    if family == 'greenhouse':
        return _limit_int(limits, 'board_requests', 20)
    if family == 'discovery':
        return _limit_int(limits, 'discovery_searches', 5)
    if family == 'alexandria':
        return _limit_int(limits, 'alexandria_credits', 5)
    return None


def _select_target(data, limits, now_ms, today, family, targets):
    stopped_days = data.get('stopped_days') or {}
    if today in (stopped_days.get(family) or {}):
        return None, 'provider-stopped'

    tries = list(data['tries'].values())
    for t in tries:
        if (
            t.get('family') == family
            and t.get('day') == today
            and t.get('status') in ('pending', 'handed_off')
        ):
            return None, 'pending'

    host = urlsplit(ROUTES[family]).hostname.lower()
    spacing = _limit_int(limits, 'spacing_ms', 1000)
    for t in tries:
        if t.get('status') == 'refused':
            continue
        if t.get('host') == host or t.get('family') == family:
            at_ms = t.get('at_ms')
            if type(at_ms) is int and (now_ms - at_ms) < spacing:
                return None, 'pace'

    cap = _family_quota_cap(family, limits)
    if cap is not None:
        used = sum(
            t.get('reserve', 1) for t in tries
            if t.get('family') == family
            and t.get('day') == today
            and t.get('status') != 'refused'
        )
        if used >= cap:
            return None, 'quota'

    per_board_cap = _limit_int(limits, 'per_board_daily', 1)
    seen_keys = set()
    eligible = []
    for idx, target in enumerate(targets):
        t_key = target.casefold() if family == 'greenhouse' else target
        if t_key in seen_keys:
            continue
        seen_keys.add(t_key)
        if family == 'greenhouse':
            board_used = sum(
                t.get('reserve', 1) for t in tries
                if t.get('family') == 'greenhouse'
                and t.get('target_key') == t_key
                and t.get('day') == today
                and t.get('status') != 'refused'
            )
            if board_used >= per_board_cap:
                continue
        eligible.append((idx, target, t_key))

    if not eligible:
        return None, 'per-board-daily'

    def _sort_key(item):
        idx, _target, t_key = item
        asked = [
            (t.get('at_ms', 0), t.get('seq', 0))
            for t in tries
            if t.get('family') == family
            and t.get('target_key') == t_key
            and t.get('status') != 'refused'
        ]
        if not asked:
            return (0, 0, 0, idx)
        last_at, last_seq = max(asked)
        return (1, last_at, last_seq, idx)

    _, chosen_target, chosen_key = min(eligible, key=_sort_key)
    return (chosen_target, chosen_key), None


def _validate_targets(family, body):
    if family == 'greenhouse':
        boards = body.get('boards')
        require(isinstance(boards, list) and len(boards) > 0, 'invalid-boards')
        out = []
        for b in boards:
            require(isinstance(b, str) and BOARD_RE.fullmatch(b) is not None, 'invalid-board')
            out.append(b)
        return out
    if family == 'feed':
        return ['feed']
    if family in ('discovery', 'alexandria'):
        queries = body.get('queries')
        require(isinstance(queries, list) and len(queries) > 0, 'invalid-queries')
        out = []
        for q in queries:
            require(
                isinstance(q, str) and bool(q.strip()) and q.isprintable()
                and '\n' not in q and '\r' not in q,
                'invalid-query',
            )
            out.append(q.strip())
        return out
    raise Refused('unknown-family')


def _next_event_id(ctx, data, family, target, now_ms):
    seq = natural(data.get('seq', 0))
    prefix = ctx['event_id'][:64]
    tag = digest([family, target, now_ms, seq])[:8]
    mid = f'{family}:{target}' if family == 'greenhouse' else family
    candidate = f'{prefix}:{mid}:{seq}:{tag}'
    while candidate in data['tries']:
        seq += 1
        tag = digest([family, target, now_ms, seq])[:8]
        candidate = f'{prefix}:{mid}:{seq}:{tag}'
    data['seq'] = seq + 1
    return candidate, seq


def plan(args, port, ctx, row):
    _, body = unwrap_args(args)
    gate_status, gate_reason = _check_plan_gates(ctx, body)
    if gate_status is not None:
        return response(gate_status, reason=gate_reason)

    family = body['family']
    targets = _validate_targets(family, body)
    now_ms = ctx['now_ms']
    today = _host_day(args, ctx)
    limits = ctx.get('limits') or {}
    data = row['data']

    reconciled = _reconcile_unknowns(port, row)
    chosen, block_reason = _select_target(data, limits, now_ms, today, family, targets)
    if chosen is None:
        outputs = {'sync': save(port, row)} if reconciled else {}
        return response('held', reason=block_reason, outputs=outputs)

    target, target_key = chosen
    url = _target_url(family, target)
    host = urlsplit(url).hostname.lower()
    req_event_id, req_seq = _next_event_id(ctx, data, family, target, now_ms)
    binding = {'method': 'GET', 'url': url, 'family': family}
    if family == 'greenhouse':
        binding['board'] = target
    elif family in ('discovery', 'alexandria'):
        binding['query'] = target

    rec = {
        'event_id': req_event_id,
        'seq': req_seq,
        'family': family,
        'handoff_kind': family,
        'target': target,
        'target_key': target_key,
        'route': ROUTES[family],
        'url': url,
        'host': host,
        'at_ms': now_ms,
        'day': today,
        'reserve': 1,
        'reserved': True,
        'status': 'pending',
    }
    data['tries'][req_event_id] = rec
    sync_handle = save(port, row)

    try:
        handed = port.handoff(family, req_event_id, binding)
    except (StageStop, Refused):
        raise
    except Exception:
        rec['status'] = 'unknown'
        try:
            sync_handle = save(port, row)
        except Exception:
            pass
        raise StageStop(
            'unknown', 'host-unavailable', outputs={'sync': sync_handle},
            data={'event_id': req_event_id},
        )

    h_status = handed.get('status') if isinstance(handed, dict) else 'unknown'
    if h_status in ('done', 'held', 'accepted', 'ok'):
        rec['status'] = 'handed_off'
        rec['receipt'] = handed.get('receipt')
        rec['handoff_ref'] = handed.get('ref')
        rec['handoff_status'] = h_status
        rec['reserve'] = 1
        rec['reserved'] = True
        sync_handle = save(port, row)
        planned = [{
            'event_id': req_event_id,
            'family': family,
            'target': target,
            'url': url,
            'ref': handed.get('ref'),
            'receipt': handed.get('receipt'),
        }]
        return response('done', outputs={'sync': sync_handle}, planned=planned, skipped=[])

    if h_status == 'refused':
        rec['status'] = 'refused'
        rec['reserve'] = 0
        rec['reserved'] = False
        sync_handle = save(port, row)
        return response(
            'refused',
            reason=handed.get('reason', 'handoff-refused'),
            outputs={'sync': sync_handle},
        )

    rec['status'] = 'unknown'
    rec['reserve'] = 1
    rec['reserved'] = True
    sync_handle = save(port, row)
    return response(
        'unknown',
        reason='handoff-unknown',
        outputs={'sync': sync_handle},
        event_id=req_event_id,
    )


def _clean_str(value):
    if not isinstance(value, str):
        return None
    stripped = value.strip()
    return stripped if stripped else None


def _full_text(value):
    if value is None:
        return ''
    require(isinstance(value, str), 'invalid-text')
    return html.unescape(value)


def _detect_image_media(*values):
    for v in values:
        if isinstance(v, str):
            word = v.strip().casefold()
            if word == 'image' or word.startswith('image/'):
                return 'image'
    return None


def _make_item(family, target, source_id, title, href, text, open_flag, checked_flag,
               company=None, location=None, remote=None, contract=None,
               rate_band=None, country=None, deadline=None, posted=None,
               updated_at=None, alternate_source_ids=None, allow_missing_url=False,
               media_type=None):
    require(type(source_id) in (int, str) and bool(str(source_id).strip()), 'invalid-source-id')
    title_clean = _clean_str(title)
    require(title_clean is not None, 'invalid-title')
    if (href is None or (isinstance(href, str) and not href.strip())) and allow_missing_url:
        url_clean = None
    else:
        url_clean = validate_url(href)
    require(type(open_flag) is bool, 'invalid-open')
    require(type(checked_flag) is bool, 'invalid-checked')
    item = {
        'source': family,
        'board': target if family == 'greenhouse' else None,
        'source_id': str(source_id).strip(),
        'alternate_source_ids': list(alternate_source_ids or []),
        'href': url_clean,
        'checked': checked_flag,
        'open': open_flag,
        'text': _full_text(text),
        'posted': posted if type(posted) in (str, int) else None,
        'updated_at': updated_at if type(updated_at) in (str, int) else None,
        'fields': {
            'title': title_clean,
            'company': _clean_str(company),
            'location': _clean_str(location),
            'remote': remote if type(remote) is bool else _clean_str(remote),
            'contract': contract if type(contract) is bool else _clean_str(contract),
            'rate_band': rate_band,
            'country': _clean_str(country),
            'deadline': _clean_str(deadline),
        },
    }
    if media_type is not None:
        item['media_type'] = media_type
    return item


def _decode_greenhouse_item(j, target):
    require(isinstance(j, dict), 'invalid-item')
    loc_obj = j.get('location')
    if isinstance(loc_obj, dict):
        location = loc_obj.get('name')
    elif isinstance(loc_obj, str):
        location = loc_obj
    else:
        location = None
    remote = None
    contract = None
    country = None
    rate_band = None
    deadline = None
    open_flag = True
    if type(j.get('closed')) is bool:
        open_flag = not j['closed']
    elif type(j.get('open')) is bool:
        open_flag = j['open']
    elif isinstance(j.get('status'), str):
        sw = j['status'].strip().casefold()
        if sw == 'open':
            open_flag = True
        elif sw in CLOSED_STATUSES:
            open_flag = False
    media_type = _detect_image_media(
        j.get('media_type'), j.get('content_type'), j.get('mime_type'),
        j.get('format'), j.get('kind'), j.get('type'),
    )
    meta = j.get('metadata')
    if isinstance(meta, list):
        for entry in meta:
            if not isinstance(entry, dict):
                continue
            name = _clean_str(entry.get('name'))
            if not name:
                continue
            key = name.casefold().replace('-', '_').replace(' ', '_')
            val = entry.get('value')
            if isinstance(val, list) and len(val) == 1:
                val = val[0]
            vtype = _clean_str(entry.get('value_type')) or ''
            if key == 'remote':
                parsed_rem = parse_bool_meta(val)
                remote = parsed_rem if parsed_rem is not None else _clean_str(val)
            elif key == 'contract':
                if type(val) is bool:
                    contract = val
                elif isinstance(val, str) and val.strip().casefold() in ('true', 'yes'):
                    contract = True
                elif isinstance(val, str) and val.strip().casefold() in ('false', 'no'):
                    contract = False
                elif vtype.casefold() == 'yes_no':
                    contract = parse_bool_meta(val)
                else:
                    contract = _clean_str(val)
            elif key == 'country':
                country = _clean_str(val)
            elif key in ('rate', 'rate_band'):
                rate_band = parse_rate_band(val)
            elif key == 'deadline':
                deadline = _clean_str(val)
            elif key == 'status' and isinstance(val, str):
                sw = val.strip().casefold()
                if sw == 'open':
                    open_flag = True
                elif sw in CLOSED_STATUSES:
                    open_flag = False
            elif key in ('media', 'media_type', 'content_type', 'mime_type', 'format', 'kind', 'type'):
                media_type = media_type or _detect_image_media(val)
    alt = []
    if j.get('internal_job_id') is not None:
        alt.append(str(j['internal_job_id']))
    return _make_item(
        'greenhouse', target, j['id'], j['title'], j['absolute_url'],
        j.get('content'), open_flag=open_flag, checked_flag=True,
        company=j.get('company_name'), location=location,
        remote=remote, contract=contract, rate_band=rate_band,
        country=country, deadline=deadline,
        posted=j.get('first_published'), updated_at=j.get('updated_at'),
        alternate_source_ids=alt, media_type=media_type,
    )


def _decode_feed_item(it, target):
    require(isinstance(it, dict), 'invalid-item')
    job = it.get('_job')
    if job is None:
        job = {}
    require(isinstance(job, dict), 'invalid-item')
    status = job.get('status') if job.get('status') is not None else it.get('status')
    if status is None:
        if type(job.get('closed')) is bool:
            open_flag = not job['closed']
        elif type(it.get('closed')) is bool:
            open_flag = not it['closed']
        elif type(job.get('open')) is bool:
            open_flag = job['open']
        elif type(it.get('open')) is bool:
            open_flag = it['open']
        else:
            open_flag = True
    else:
        require(isinstance(status, str), 'invalid-status')
        status_word = status.strip().casefold()
        require(status_word == 'open' or status_word in CLOSED_STATUSES, 'invalid-status')
        open_flag = (status_word == 'open')
    parsed_rem = parse_bool_meta(job.get('remote'))
    remote = parsed_rem if parsed_rem is not None else _clean_str(job.get('remote'))
    contract = job.get('contract')
    if type(contract) is not bool:
        contract = _clean_str(contract)
    rate_band = parse_rate_band(job.get('rate_band') or job.get('rate'))
    body_text = it.get('content_text') if it.get('content_text') is not None else it.get('content_html')
    media_type = _detect_image_media(
        it.get('media_type'), it.get('content_type'), it.get('mime_type'),
        it.get('kind'), it.get('format'), it.get('type'),
        job.get('media_type'), job.get('content_type'), job.get('mime_type'),
        job.get('kind'), job.get('format'), job.get('type'),
    )
    return _make_item(
        'feed', target, it['id'], it['title'], it.get('url'),
        body_text, open_flag=open_flag, checked_flag=True,
        company=job.get('company'), location=job.get('location'),
        remote=remote, contract=contract, rate_band=rate_band,
        country=job.get('country'), deadline=job.get('deadline'),
        posted=it.get('date_published'), allow_missing_url=True,
        media_type=media_type,
    )


def _decode_discovery_item(it, target):
    require(isinstance(it, dict), 'invalid-item')
    url = validate_url(it['url'])
    return _make_item(
        'discovery', target, canonical_url(url), it['title'], url,
        it.get('description'), open_flag=True, checked_flag=False,
    )


def _decode_alexandria_item(it, target):
    require(isinstance(it, dict), 'invalid-item')
    if it.get('closed') is not None:
        closed = it['closed']
        require(type(closed) is bool, 'invalid-closed')
    elif type(it.get('open')) is bool:
        closed = not it['open']
    elif isinstance(it.get('status'), str):
        sw = it['status'].strip().casefold()
        require(sw == 'open' or sw in CLOSED_STATUSES, 'invalid-status')
        closed = (sw != 'open')
    else:
        closed = False
    parsed_rem = parse_bool_meta(it.get('remote'))
    remote = parsed_rem if parsed_rem is not None else _clean_str(it.get('remote'))
    contract = it.get('contract')
    if type(contract) is not bool:
        contract = _clean_str(contract)
    rate_band = parse_rate_band(it.get('rate_band') or it.get('rate'))
    media_type = _detect_image_media(
        it.get('media_type'), it.get('content_type'), it.get('mime_type'),
        it.get('kind'), it.get('format'), it.get('type'),
    )
    return _make_item(
        'alexandria', target, it['id'], it['title'], it.get('url'),
        it.get('snippet'), open_flag=(not closed), checked_flag=False,
        company=it.get('company'), location=it.get('location'),
        remote=remote, contract=contract, rate_band=rate_band,
        country=it.get('country'), deadline=it.get('deadline'),
        posted=it.get('date_published') or it.get('posted'),
        allow_missing_url=True, media_type=media_type,
    )


def decode(family, target, raw_body):
    require(family in ROUTES, 'unknown-family')
    if isinstance(raw_body, str):
        body = json.loads(raw_body)
    else:
        body = raw_body
    require(isinstance(body, dict), 'invalid-body')

    if family == 'greenhouse':
        entries = body['jobs']
        decoder = _decode_greenhouse_item
    elif family == 'feed':
        entries = body['items']
        decoder = _decode_feed_item
    elif family == 'discovery':
        web = body['web']
        require(isinstance(web, dict), 'invalid-body')
        entries = web['results']
        decoder = _decode_discovery_item
    elif family == 'alexandria':
        entries = body['items']
        decoder = _decode_alexandria_item
    else:
        raise Refused('unknown-family')

    require(isinstance(entries, list), 'invalid-body')
    items = []
    errors = []
    for idx, entry in enumerate(entries):
        try:
            items.append(decoder(entry, target))
        except INVALID as err:
            errors.append({'index': idx, 'reason': str(err) or 'invalid-item'})
    if entries and not items:
        raise Refused('all-items-invalid')
    return {'items': items, 'errors': errors}


def _parse_event_meta(event_id):
    parts = event_id.split(':')
    if len(parts) >= 5 and parts[-4] == 'greenhouse' and BOARD_RE.fullmatch(parts[-3]):
        return 'greenhouse', parts[-3]
    if len(parts) >= 4 and parts[-3] in ROUTES:
        fam = parts[-3]
        return fam, fam
    return None, None


def _infer_family_target_from_body(raw_body):
    try:
        parsed = json.loads(raw_body) if isinstance(raw_body, str) else raw_body
    except ValueError:
        return None, None
    if not isinstance(parsed, dict):
        return None, None
    if isinstance(parsed.get('jobs'), list):
        for j in parsed['jobs']:
            if isinstance(j, dict) and isinstance(j.get('absolute_url'), str):
                parts = [p for p in urlsplit(j['absolute_url']).path.split('/') if p]
                if len(parts) >= 2 and parts[1] == 'jobs' and BOARD_RE.fullmatch(parts[0]):
                    return 'greenhouse', parts[0]
        return 'greenhouse', 'greenhouse'
    if isinstance(parsed.get('web'), dict) and isinstance(parsed['web'].get('results'), list):
        return 'discovery', 'discovery'
    items = parsed.get('items')
    if isinstance(items, list):
        for it in items:
            if not isinstance(it, dict):
                continue
            if '_job' in it or 'content_text' in it or 'date_published' in it:
                return 'feed', 'feed'
            if 'closed' in it or 'snippet' in it:
                return 'alexandria', 'alexandria'
        return 'feed', 'feed'
    return None, None


def _resolve_event(port, row, event_id, raw_body):
    tries = row['data']['tries']
    if event_id in tries:
        rec = tries[event_id]
        require(rec.get('status') != 'refused', 'not-pending')
        return rec['family'], rec['target']
    ev_fam, ev_target = _parse_event_meta(event_id)
    for fam in ([ev_fam] if ev_fam else []) + [f for f in ROUTES if f != ev_fam]:
        try:
            look = port.lookup(fam, event_id)
        except Exception:
            look = None
        if isinstance(look, dict) and look.get('status') == 'done':
            target = ev_target if (fam == ev_fam and ev_target) else None
            if target is None and fam == 'greenhouse':
                _, inf_t = _infer_family_target_from_body(raw_body)
                target = inf_t
            return fam, target or fam
    if ev_fam is not None:
        return ev_fam, ev_target or ev_fam
    inferred_fam, inferred_target = _infer_family_target_from_body(raw_body)
    if inferred_fam is not None:
        return inferred_fam, inferred_target or inferred_fam
    raise Refused('unknown-event')


def _mark_try_outcome(row, event_id, status, http_status, now_ms, **extra):
    tries = row['data']['tries']
    if event_id not in tries:
        return False
    rec = tries[event_id]
    rec['status'] = status
    rec['http_status'] = http_status
    rec['result_at_ms'] = now_ms
    for k, v in extra.items():
        rec[k] = v
    return True


def _record_provider_stop(row, family, today, event_id, http_status, now_ms):
    if not family:
        return False
    stopped = row['data'].setdefault('stopped_days', {})
    fam_stops = stopped.setdefault(family, {})
    entry = {'http_status': http_status, 'event_id': event_id, 'at_ms': now_ms}
    fam_stops[today] = entry
    rec = row['data']['tries'].get(event_id)
    if isinstance(rec, dict) and isinstance(rec.get('day'), str) and rec['day']:
        fam_stops[rec['day']] = entry
    return True


def _record_pending_partial(row, event_id, family, target, sync_key, today, http_status, now_ms):
    board_name = target or family or 'unknown'
    partials = row['data'].setdefault('pending_partials', [])
    if any(isinstance(p, dict) and p.get('event_id') == event_id for p in partials):
        return False
    partials.append({
        'event_id': event_id,
        'family': family,
        'target': target,
        'board': board_name,
        'sync_key': sync_key,
        'day': today,
        'at_ms': now_ms,
        'http_status': http_status,
        'reason': f'partial:{board_name}:http-{http_status}',
        'emitted': False,
    })
    return True


def _make_failed_batch(event_id, family, target, sync_key, http_status, now_ms):
    board_name = target or family or 'unknown'
    reason = f'partial:{board_name}:http-{http_status}'
    return {
        'event_id': event_id,
        'family': family,
        'target': target,
        'board': board_name,
        'sync_key': sync_key,
        'at_ms': now_ms,
        'ok': False,
        'partial': True,
        'http_status': http_status,
        'reason': reason,
        'items': [],
        'errors': [{
            'board': board_name,
            'target': target,
            'family': family,
            'http_status': http_status,
            'reason': f'http-{http_status}',
        }],
        'sig': digest([]),
    }


def result(args, port, row):
    ctx = check_context(port.context(), require_event_id=False)
    if ctx['rights'].get('result') is not True:
        return response('refused', reason='not-permitted')
    _, body = unwrap_args(args)
    event_id = body.get('event_id')
    require(isinstance(event_id, str) and bool(event_id.strip()), 'invalid-event-id')
    http_status = body.get('status')
    require(type(http_status) is int and 100 <= http_status <= 599, 'invalid-http-status')
    headers = body.get('headers')
    if headers is None:
        headers = {}
    require(isinstance(headers, dict), 'invalid-headers')

    now_ms = ctx['now_ms']
    today = _host_day(args, ctx)

    # Never follow 3xx redirects, trigger follow-up handoffs, echo location, or write results.
    if 300 <= http_status < 400:
        try:
            family, _ = _resolve_event(port, row, event_id, body.get('body'))
        except INVALID:
            family = ''
        sync_mutated = _mark_try_outcome(
            row, event_id, 'failed', http_status, now_ms, reason='redirect-blocked',
        )
        sync_h = save(port, row) if sync_mutated else None
        outputs = {'sync': sync_h} if sync_h else {}
        return response(
            'refused',
            reason='redirect-blocked',
            outputs=outputs,
            event_id=event_id,
            family=family,
            http_status=http_status,
        )

    if http_status in (402, 429):
        try:
            family, target = _resolve_event(port, row, event_id, body.get('body'))
        except INVALID:
            if row['ref'] is not None:
                raise
            family, target = '', ''
        _mark_try_outcome(row, event_id, 'stopped', http_status, now_ms)
        _record_provider_stop(row, family, today, event_id, http_status, now_ms)
        sync_h = save(port, row)
        return response(
            'held',
            reason=f'quota-stop:http-{http_status}',
            outputs={'sync': sync_h},
            event_id=event_id,
            family=family,
            target=target,
            http_status=http_status,
            stopped=True,
        )

    if http_status >= 500:
        try:
            family, target = _resolve_event(port, row, event_id, body.get('body'))
        except INVALID:
            if row['ref'] is not None:
                raise
            family, target = '', ''
        board_name = target or family or 'unknown'
        sync_key = f'{family}:{target.casefold()}' if family == 'greenhouse' and target else (family or 'unknown')
        sync_mutated = _mark_try_outcome(row, event_id, 'failed', http_status, now_ms, partial=True)
        if _record_pending_partial(row, event_id, family, target, sync_key, today, http_status, now_ms):
            sync_mutated = True
        sync_h = save(port, row) if (sync_mutated or row['ref'] is not None) else None

        res_row = open_results(port, args)
        batches = res_row['data']['batches']
        failed_batch = _make_failed_batch(event_id, family, target, sync_key, http_status, now_ms)
        if not any(isinstance(b, dict) and b.get('event_id') == event_id for b in batches):
            batches.append(failed_batch)
            results_h = save_results(port, res_row)
        elif res_row['ref'] is None:
            results_h = save_results(port, res_row)
        else:
            results_h = {'ref': res_row['ref'], 'rev': res_row['rev']}

        outputs = {'results': results_h}
        if sync_h is not None:
            outputs['sync'] = sync_h
        return response(
            'held',
            reason=f'partial:{board_name}:http-{http_status}',
            outputs=outputs,
            event_id=event_id,
            family=family,
            target=target,
            board=board_name,
            http_status=http_status,
            partial=True,
        )

    if http_status != 200:
        try:
            family, target = _resolve_event(port, row, event_id, body.get('body'))
        except INVALID:
            if row['ref'] is not None:
                raise
            family, target = '', ''
        sync_mutated = _mark_try_outcome(row, event_id, 'failed', http_status, now_ms)
        sync_h = save(port, row) if sync_mutated else None
        outputs = {'sync': sync_h} if sync_h else {}
        return response(
            'refused',
            reason=f'http-{http_status}',
            outputs=outputs,
            event_id=event_id,
            family=family,
            target=target,
            http_status=http_status,
        )

    family, target = _resolve_event(port, row, event_id, body.get('body'))
    sync_key = f'{family}:{target.casefold()}' if family == 'greenhouse' else family

    try:
        decoded = decode(family, target, body.get('body'))
    except INVALID:
        sync_mutated = _mark_try_outcome(
            row, event_id, 'failed', http_status, now_ms, reason='invalid-body',
        )
        sync_h = save(port, row) if sync_mutated else None
        outputs = {'sync': sync_h} if sync_h else {}
        return response(
            'refused',
            reason='invalid-body',
            outputs=outputs,
            event_id=event_id,
            family=family,
            http_status=http_status,
        )

    res_row = open_results(port, args)
    batches = res_row['data']['batches']
    res_mutated = False
    sync_mutated = _mark_try_outcome(row, event_id, 'done', http_status, now_ms)

    # Carry forward any unemitted same-day failed board records into this pass's results slice.
    for pending_p in row['data'].get('pending_partials') or []:
        if not isinstance(pending_p, dict) or pending_p.get('emitted') is True:
            continue
        if pending_p.get('day') != today:
            continue
        p_eid = pending_p.get('event_id')
        if not any(isinstance(b, dict) and b.get('event_id') == p_eid for b in batches):
            batches.append(_make_failed_batch(
                p_eid,
                pending_p.get('family') or '',
                pending_p.get('target') or '',
                pending_p.get('sync_key') or '',
                pending_p.get('http_status', 500),
                pending_p.get('at_ms', now_ms),
            ))
            res_mutated = True
        pending_p['emitted'] = True
        sync_mutated = True

    batch = {
        'event_id': event_id,
        'family': family,
        'target': target,
        'board': target if family == 'greenhouse' else None,
        'sync_key': sync_key,
        'day': today,
        'at_ms': now_ms,
        'ok': True,
        'http_status': http_status,
        'reason': '',
        'items': decoded['items'],
        'errors': decoded['errors'],
    }
    batch_sig = digest(decoded['items'])
    batch['sig'] = batch_sig
    if not any(
        isinstance(b, dict) and b.get('event_id') == event_id
        and b.get('sig', digest(b.get('items', []))) == batch_sig
        for b in batches
    ):
        batches.append(batch)
        res_mutated = True

    if res_mutated or res_row['ref'] is None:
        results_h = save_results(port, res_row)
    else:
        results_h = {'ref': res_row['ref'], 'rev': res_row['rev']}

    sync_h = save(port, row) if sync_mutated else None
    outputs = {'results': results_h}
    if sync_h is not None:
        outputs['sync'] = sync_h

    return response(
        'done',
        reason='partial' if decoded['errors'] else '',
        outputs=outputs,
        event_id=event_id,
        family=family,
        target=target,
        count=len(decoded['items']),
        errors=decoded['errors'],
    )


def run(op, args, port):
    try:
        require(op in ('plan', 'result'), 'unknown-operation')
        ctx = check_context(port.context(), require_event_id=(op == 'plan'))
        _, body = unwrap_args(args)
        if op == 'plan':
            gate_status, gate_reason = _check_plan_gates(ctx, body)
            if gate_status is not None:
                return response(gate_status, reason=gate_reason)
            row = open_sync(port, args, require_fresh=False)
            return plan(args, port, ctx, row)
        if op == 'result':
            if ctx['rights'].get('result') is not True:
                return response('refused', reason='not-permitted')
            row = open_sync(port, args, require_fresh=False)
            return result(args, port, row)
        raise Refused('unknown-operation')
    except StageStop as stop:
        return response(stop.status, reason=stop.reason, outputs=stop.outputs, **stop.data)
    except Refused as err:
        return response('refused', reason=str(err))
    except INVALID:
        return response('refused', reason='invalid')
    except Exception:
        return response('unknown', reason='host-unavailable')
