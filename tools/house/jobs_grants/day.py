"""The listings skill's local host entry: `python3 -I tools/house/jobs_grants/day.py plan|run|resume|serve-once`.

It implements the lane's host port (CONTRACT.md); it is neither a scheduler nor a shell in the vault.
- The stages are the fixed trusted siblings of this file (REGISTRY), each exporting run(op, args, port). The port is
  a live capability handed to the stage, never deserialized; a missing or unusable sibling holds, never succeeds.
- The context (vault, place, room, lead, principal, route, rights, limits, clock, stop revision) comes from the launch
  binding (the kit's environment) and live door reads, never from the request on stdin, which is data only: a request
  that names authority or an unknown field is refused.
- The Owner's profile is the `listings` entry of agentdef.skill_limits at the exact place (Vault slot, keyed by place
  then skill). defaults.json beside this file gives its shape and installation values, inactive (enabled false)
  until the Owner installs and enables the entry. A setting only limits: it never grants work.
- The next wake is the resident's timed write (a note tagged wake, as tools/m3/company_wake.sh set writes it), checked
  by the carrier's read (talk.wake.read), never by a take. No timer, listener, fork or detached process of its own.
Prints one JSON line {status, reason, outputs, data}. Exit: 0 done, 3 held or unknown, 4 refused, 5 conflict.
"""

from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
import fcntl
import hashlib
import json
import os
import re
import runpy
import socket
import stat
import struct
import subprocess
import sys
import time
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

HERE = os.path.dirname(os.path.abspath(__file__))
KEY = 'agentdef.skill_limits'
SKILL = 'listings'
REGISTRY = (
    ('index.py', 'index.refresh'),
    ('index.py', 'index.import'),
    ('index.py', 'index.export'),
    ('index.py', 'index.query'),
    ('index.py', 'index.decide'),
    ('listings.py', 'listings.build'),
    ('listings.py', 'listings.open'),
    ('research.py', 'research.readings'),
    ('research.py', 'research.assign'),
    ('research.py', 'research.file'),
    ('digest.py', 'digest.compose'),
    ('digest.py', 'digest.accept'),
    ('digest.py', 'digest.recover'),
    ('feedback.py', 'feedback.votes'),
    ('feedback.py', 'feedback.task-change'),
    ('desk.py', 'desk.table'),
    ('desk.py', 'desk.track'),
)
SYNCING = {'index.refresh'}            # the network refresh and checks: not in no-sync
MODES = ('daily', 'preview', 'no-sync', 'one-off', 'interactive')
EXIT = {'done': 0, 'held': 3, 'unknown': 3, 'refused': 4, 'conflict': 5}
REQUEST_MAX = 1 << 20

PRINCIPALS = ('ResidentA', 'ResidentB', 'Mika', 'lead')
ROUTE_KINDS = ('bus', 'addressed')
PLACE_KEYS = ('world', 'facet', 'relationship', 'project')
# The limits group each stage reads (defaults.json "limits"): stage-scoped limits, never another stage's.
STAGE_LIMITS = {
    'index.py': 'source',
    'listings.py': 'source',
    'research.py': 'assignments',
    'feedback.py': 'assignments',
    'desk.py': 'assignments',
    'digest.py': 'digest',
}
SWITCHES = ('spend', 'offers', 'paid_lookup')  # outside spending stays off: no setting turns it on
# Request fields that would carry authority: the binding and live door reads decide them, so a request naming one is
# refused.
AUTHORITY = (
    'program', 'place', 'route', 'stage', 'principal', 'room', 'vault', 'lead', 'rights', 'limits', 'now_ms', 'day',
    'mode', 'event_id', 'cutoff_ms', 'inputs', 'stop_revision', 'policy_revision', 'door', 'as', 'peer', 'file',
)
FIELDS = {
    'plan': ('commitments', 'complete_commitments'),
    'run': ('body',),
    'resume': ('body',),
    'serve-once': ('op', 'body'),
}
REFUSAL_WORDS = ('grant.missing_power', 'setting.risky_needs_owner', 'gate.outside_the_place')
PREEMPTING = (
    'due now: an answer in the room',
    "due now: a job's end in the room",
    "due now: the Owner's words in the room",
)
NAME = re.compile(r'[a-z][a-z0-9_.-]{0,63}')
REF = re.compile(r'[A-Za-z0-9][A-Za-z0-9_.:-]{0,127}')
DAILY_AT = re.compile(r'([01][0-9]|2[0-3]):([0-5][0-9])')
STATE_NAME = re.compile(r'[a-z][a-z0-9_.-]{0,127}')


class _Fault(Exception):
    def __init__(self, status, reason, data=None):
        super().__init__(reason)
        self.reply = answer(status, reason, data=data)


def _fail(status, reason, data=None):
    raise _Fault(status, reason, data)


def _encode(value):
    return json.dumps(value, sort_keys=True, allow_nan=False, separators=(',', ':'))


def _digest(value):
    return hashlib.sha256(_encode(value).encode('utf-8')).hexdigest()


def _copy(value):
    return json.loads(_encode(value))


def _no_constant(_token):
    raise ValueError('not a JSON number')


def _unique(pairs):
    out = {}
    for name, value in pairs:
        if name in out:
            raise ValueError('duplicate key')
        out[name] = value
    return out


def _loads(raw):
    return json.loads(raw, parse_constant=_no_constant, object_pairs_hook=_unique)


def answer(status, reason, outputs=None, data=None):
    """The frozen envelope {status, reason, outputs, data}."""
    if status not in EXIT:
        raise ValueError(f'unknown status: {status}')
    return {
        'status': status,
        'reason': str(reason),
        'outputs': [] if outputs is None else list(outputs),
        'data': {} if data is None else dict(data),
    }


def read_request():
    """The private request on stdin: one strict JSON object of at most REQUEST_MAX bytes, never echoed back."""
    raw = sys.stdin.buffer.read(REQUEST_MAX + 1)
    if len(raw) > REQUEST_MAX:
        _fail('refused', 'request exceeds REQUEST_MAX')
    if not raw.strip():
        return {}
    try:
        obj = _loads(raw.decode('utf-8'))
    except (UnicodeDecodeError, ValueError, RecursionError):
        _fail('refused', 'unreadable request')
    if not isinstance(obj, dict):
        _fail('refused', 'request must be a JSON object')
    return obj


def _checked(request, command):
    if any(name in AUTHORITY for name in request):
        _fail('refused', 'forged authority in the request')
    if any(name not in FIELDS[command] for name in request):
        _fail('refused', 'unknown field in the request')
    if not isinstance(request.get('body', {}), dict):
        _fail('refused', 'body must be a JSON object')
    return request


def _parse_axis(value):
    if value == 'Whole':
        return value
    if isinstance(value, dict) and set(value) == {'One'} and isinstance(value['One'], str) and value['One']:
        return {'One': value['One']}
    _fail('held', 'missing launch binding: invalid place')


def _parse_place(raw):
    try:
        obj = _loads(raw) if isinstance(raw, str) else raw
    except ValueError:
        _fail('held', 'missing launch binding: invalid place')
    if not isinstance(obj, dict) or set(obj) != set(PLACE_KEYS):
        _fail('held', 'missing launch binding: invalid place')
    if not isinstance(obj['world'], str) or not obj['world']:
        _fail('held', 'missing launch binding: invalid place')
    return {
        'world': obj['world'],
        'facet': _parse_axis(obj['facet']),
        'relationship': _parse_axis(obj['relationship']),
        'project': _parse_axis(obj['project']),
    }


def _binding_json(raw, name):
    try:
        return _loads(raw) if raw else None
    except ValueError:
        _fail('held', f'missing launch binding: invalid {name}')


def _principals(raw, lead):
    mapping = _binding_json(raw, 'JG_PRINCIPALS') or {}
    if not isinstance(mapping, dict):
        _fail('held', 'missing launch binding: invalid JG_PRINCIPALS')
    for name, person in mapping.items():
        if name not in PRINCIPALS or not isinstance(person, str) or not person:
            _fail('held', 'missing launch binding: invalid JG_PRINCIPALS')
    if mapping.get('lead', lead) != lead:
        _fail('held', 'missing launch binding: JG_PRINCIPALS disagrees with ONEIRON_LEAD')
    mapping = {**mapping, 'lead': lead}
    if len(set(mapping.values())) != len(mapping):
        _fail('held', 'missing launch binding: one person bound to two principals')
    return mapping


def _rights(raw):
    ops = tuple(op for _, op in REGISTRY)
    granted = _binding_json(raw, 'JG_RIGHTS') or {}
    if not isinstance(granted, dict):
        _fail('held', 'missing launch binding: invalid JG_RIGHTS')
    rights = {name: frozenset() for name in PRINCIPALS}
    for name, held in granted.items():
        if name not in PRINCIPALS or name == 'lead' or not isinstance(held, list):
            _fail('held', 'missing launch binding: invalid JG_RIGHTS')
        if any(op not in ops for op in held):
            _fail('held', 'missing launch binding: JG_RIGHTS names no fixed operation')
        rights[name] = frozenset(held)
    rights['lead'] = frozenset(ops)  # the lead holds its own skill's operations
    return rights


def _route_binding(raw):
    route = _binding_json(raw, 'JG_ROUTE')
    if route is None:
        return None
    if not isinstance(route, dict) or set(route) != {'kind', 'to'}:
        _fail('held', 'missing launch binding: invalid JG_ROUTE')
    if route['kind'] not in ROUTE_KINDS or route['to'] not in PRINCIPALS:
        _fail('held', 'missing launch binding: invalid JG_ROUTE')
    return {'kind': route['kind'], 'to': route['to']}


def binding():
    """The launch binding, from the kit's environment only. Missing or malformed: held (exit 3), never done."""
    env = os.environ
    program = env.get('ONEIRON_PROGRAM') or env.get('M1_PROGRAM') or ''
    if not (os.path.isabs(program) and os.path.isfile(program) and os.access(program, os.X_OK)):
        _fail('held', 'missing launch binding: ONEIRON_PROGRAM')
    for name in ('ONEIRON_DOOR', 'ONEIRON_PLACE', 'ONEIRON_ROOM', 'ONEIRON_LEAD', 'ONEIRON_VAULT', 'JG_STATE_DIR'):
        if not env.get(name, '').strip():
            _fail('held', f'missing launch binding: {name}')
    if not os.path.isabs(env['JG_STATE_DIR']):
        _fail('held', 'missing launch binding: JG_STATE_DIR')
    now_ms()  # a malformed launch clock holds here, before any door call
    return {
        'program': program,
        'door': env['ONEIRON_DOOR'],
        'as_folder': env.get('ONEIRON_AS') or None,
        'place': _parse_place(env['ONEIRON_PLACE']),
        'room': env['ONEIRON_ROOM'],
        'lead': env['ONEIRON_LEAD'],
        'vault': env['ONEIRON_VAULT'],
        'state_dir': env['JG_STATE_DIR'],
        'principals': _principals(env.get('JG_PRINCIPALS', ''), env['ONEIRON_LEAD']),
        'rights': _rights(env.get('JG_RIGHTS', '')),
        'route': _route_binding(env.get('JG_ROUTE', '')),
    }


def _refusal_word(reply):
    for key in ('word', 'refusal'):
        val = reply.get(key)
        if isinstance(val, str):
            return val
        if isinstance(val, dict) and isinstance(val.get('word'), str):
            return val['word']
    for outer in (reply.get('data'), (reply.get('error') or {}).get('data')):
        if isinstance(outer, dict) and isinstance(outer.get('word'), str):
            return outer['word']
    return ''


class Door:
    """The seat-side client of the existing public door: `oneiron call` with the binding's program, door and key."""

    def __init__(self, bound):
        self._door = bound['door']
        self._vault = bound['vault']
        self.place = bound['place']
        self.place_json = _encode(self.place)
        self.actor = None
        self.vault = None
        program = bound['program']
        as_folder = bound.get('as_folder')
        self._base = [program, '--as', as_folder, 'call'] if as_folder else [program, 'call']

    def call(self, verb, args=None, *, optional_power=False):
        cmd = [*self._base, verb, '--place', self.place_json, '--args-stdin']
        try:
            proc = subprocess.run(
                cmd,
                input=_encode(args).encode('utf-8'),
                capture_output=True,
                env={'ONEIRON_DOOR': self._door, 'PATH': '/usr/bin:/bin'},
                shell=False,
                timeout=60,
            )
        except (OSError, subprocess.SubprocessError):
            _fail('unknown', f'door error on {verb}')
        try:
            reply = _loads(proc.stdout.decode('utf-8'))
        except (UnicodeDecodeError, ValueError):
            _fail('unknown', f'unreadable door answer on {verb}')
        return self._check_reply(verb, proc.returncode, reply, optional_power)

    def _check_reply(self, verb, code, reply, optional_power):
        if not isinstance(reply, dict):
            _fail('unknown', f'unreadable door answer on {verb}')
        if reply.get('answer') == 'held':
            _fail('held', f'vault held {verb}')
        if code != 0 or reply.get('answer') != 'done':
            word = _refusal_word(reply)
            if optional_power and word == 'grant.missing_power':
                return None
            if word in REFUSAL_WORDS:
                _fail('refused', f'{verb}: {word}')
            _fail('held', f'{verb}: {word or "failed"}')
        receipt = reply.get('receipt') or {}
        if receipt.get('place') != self.place:
            _fail('held', 'changed scope: place mismatch')
        actor = receipt.get('actor') or {}
        if actor.get('kind') != 'Person' or not isinstance(actor.get('id'), str):
            _fail('refused', 'unauthenticated actor')
        if self.actor is not None and self.actor != actor['id']:
            _fail('held', 'changed scope: the actor changed')
        self.actor = actor['id']
        if 'output' not in reply:
            _fail('unknown', f'missing output on {verb}')
        return reply['output']

    def verify_vault(self):
        got = self.call('vault.read', None)
        if not isinstance(got, dict) or got.get('vault') != self._vault:
            _fail('held', 'changed scope: vault mismatch')
        self.vault = got['vault']
        return self.vault

    def verify_scope(self, room, lead):
        rooms = self.call('scope.read_rooms', None)
        if not any(
            isinstance(entry, dict)
            and entry.get('room') == room
            and entry.get('place') == self.place
            and entry.get('in_now') is True
            for entry in (rooms if isinstance(rooms, list) else [])
        ):
            _fail('held', 'changed scope: room missing')
        roster = self.call(
            'scope.read_roster',
            {'of': room, 'within': {'from': None, 'until': None}, 'labels': False},
        )
        members = {
            m['who']
            for m in (roster.get('members', []) if isinstance(roster, dict) else [])
            if isinstance(m, dict) and m.get('in_now') and isinstance(m.get('who'), str)
        }
        if self.actor not in members or lead not in members:
            _fail('held', 'changed scope: member left room')

    def read_setting(self, key):
        return self.call('setting.read', key)

    def wake(self, room, lead):
        """The carrier's read of the room's wake (talk.wake.read): read only, it never takes."""
        got = self.call('talk.wake.read', {'room': room, 'lead': lead, 'page': 64}, optional_power=True)
        if not isinstance(got, dict) or not isinstance(got.get('line'), str):
            _fail('held', 'cannot read the wake: talk.wake.read')
        return got

    def set_wake(self, at_s, reason):
        """The resident's timed write (tools/m3/company_wake.sh set): the newest note tagged wake counts."""
        args = {
            'kind': 'observation',
            'title': f'wake not before {int(at_s)}',
            'text': "the next wake's reason: " + reason,
            'tags': ['wake'],
            'about': [],
            'overrides': {'extraction': None, 'level': None, 'retention': None, 'archive_after_days': None},
            'source': 'Observed',
            'written_from': [],
            'origin': None,
        }
        created = self.call('notes.create', args)
        if not isinstance(created, dict) or not isinstance(created.get('note'), str) or not created['note']:
            _fail('unknown', 'missing note id on notes.create')
        return created['note']


def plain(value):
    """A Setting Value ({"Map": ...}, {"Int": ...}, ...) as plain JSON; anything else is not a profile value."""
    if not isinstance(value, dict) or len(value) != 1:
        raise ValueError('not a tagged setting value')
    tag, inner = next(iter(value.items()))
    if tag == 'Bool' and type(inner) is bool:
        return inner
    if tag == 'Int' and type(inner) is int:
        return inner
    if tag in ('Text', 'Name') and type(inner) is str:
        return inner
    if tag == 'List' and isinstance(inner, list):
        return [plain(item) for item in inner]
    if tag == 'Map' and isinstance(inner, dict):
        return {k: plain(v) for k, v in inner.items()}
    raise ValueError(f'unsupported setting value: {tag}')


def same_shape(owner, default):
    """True when the Owner's value has exactly the default's keys and types: unknown, incomplete or wrong is not."""
    if type(owner) is not type(default):
        return False
    if isinstance(default, dict):
        return set(owner) == set(default) and all(same_shape(owner[k], default[k]) for k in default)
    if isinstance(default, list):
        return not default or all(same_shape(item, default[0]) for item in owner)
    return True


def _load_defaults():
    try:
        with open(os.path.join(HERE, 'defaults.json'), 'rb') as handle:
            return json.loads(
                handle.read().decode('utf-8'),
                parse_float=_no_constant,
                parse_constant=_no_constant,
                object_pairs_hook=_unique,
            )
    except (OSError, UnicodeDecodeError, ValueError):
        _fail('held', 'defaults unavailable')


def _check_profile(owner):
    if owner['enabled'] is not True:
        _fail('held', 'inactive: the Owner has not enabled the listings entry')
    if not DAILY_AT.fullmatch(owner['daily_at']):
        _fail('held', 'wrong type: daily_at is not HH:MM')
    try:
        ZoneInfo(owner['timezone'])
    except (ZoneInfoNotFoundError, ValueError):
        _fail('held', 'wrong type: unknown timezone')
    for group in owner['limits'].values():
        for name, value in group.items():
            if name in SWITCHES and value is not False:
                _fail('held', 'spend stays off: no setting grants work')
            if name not in SWITCHES and value <= 0:
                _fail('held', 'wrong type: a limit is not positive')


def _match_place(root, place):
    matches = []
    for raw_key, entry in root.items():
        try:
            parsed = _loads(raw_key)
        except ValueError:
            continue
        if parsed == place:
            matches.append(entry)
    if len(matches) != 1:
        _fail('held', 'no matching place' if not matches else 'ambiguous place entry')
    return matches[0]


def profile(door, place):
    """The Owner's `listings` entry of agentdef.skill_limits at exactly `place`; else held, nothing consumed."""
    default = _load_defaults()
    seen = door.read_setting(KEY)
    if not isinstance(seen, dict) or seen.get('key') != KEY or seen.get('mark') != 'Risky':
        _fail('held', 'unknown key: agentdef.skill_limits is not the risky key')
    if seen.get('standing') != 'Settled':
        _fail('held', 'stale read: the setting is not settled')
    if seen.get('source') != {'Row': 'Vault'}:
        _fail('held', 'not installed: no Owner entry at the vault')
    try:
        root = plain(seen.get('value'))
    except ValueError:
        _fail('held', 'wrong type: unreadable setting value')
    if not isinstance(root, dict):
        _fail('held', 'wrong type: the setting is not a map')
    entry = _match_place(root, _parse_place(place))
    if not isinstance(entry, dict) or SKILL not in entry:
        _fail('held', 'not installed: no listings entry at this place')
    owner = entry[SKILL]
    if not same_shape(owner, default):
        _fail('held', 'unknown, incomplete or wrong type in the listings entry')
    _check_profile(owner)
    return owner


def now_ms():
    """The clock: JG_NOW_MS when the launch binding pins one (never the request), else the system's."""
    pinned = os.environ.get('JG_NOW_MS', '').strip()
    if not pinned:
        return time.time_ns() // 1_000_000
    if not pinned.isdigit():
        _fail('held', 'missing launch binding: invalid JG_NOW_MS')
    return int(pinned)


def stage(file):
    """The `run` of one fixed sibling of this file, or None: never a path from a request, PYTHONPATH or a link."""
    if not isinstance(file, str) or file not in {f for f, _ in REGISTRY}:
        return None
    path = os.path.join(HERE, file)
    try:
        if not stat.S_ISREG(os.lstat(path).st_mode):
            return None
    except OSError:
        return None
    if os.path.realpath(path) != os.path.join(os.path.realpath(HERE), file):
        return None
    try:
        names = runpy.run_path(path, run_name='jobs_grants_' + file[:-3])
    except (Exception, SystemExit):  # an unusable sibling is a missing peer: held, never success
        return None
    run = names.get('run')
    return run if callable(run) else None


def _day_of(settings, at_ms):
    tz = ZoneInfo(settings['timezone'])
    return datetime.fromtimestamp(at_ms // 1000, tz=timezone.utc).astimezone(tz).date().isoformat()


def _opening_ms(settings, day):
    hour, minute = (int(part) for part in settings['daily_at'].split(':'))
    date = datetime.strptime(day, '%Y-%m-%d')
    at = datetime(date.year, date.month, date.day, hour, minute, tzinfo=ZoneInfo(settings['timezone']))
    return int(at.timestamp()) * 1000


def next_daily(settings, after_ms):
    """The first daily opening (daily_at in the profile's timezone) strictly after `after_ms`."""
    day = _day_of(settings, after_ms)
    at = _opening_ms(settings, day)
    if at <= after_ms:
        tomorrow = (datetime.strptime(day, '%Y-%m-%d') + timedelta(days=1)).date().isoformat()
        at = _opening_ms(settings, tomorrow)
    return at


def _route_for(bound, principal, mode):
    bound_route = bound.get('route')
    if bound_route is not None:
        return {'kind': bound_route['kind'], 'from': principal, 'to': bound_route['to']}
    if mode == 'interactive':
        return {'kind': 'addressed', 'from': principal, 'to': principal}
    return {'kind': 'bus', 'from': principal, 'to': 'ResidentA'}


def _principal_of(bound, actor):
    for name, person in bound['principals'].items():
        if person == actor:
            return name
    _fail('refused', 'the caller is no bound principal')


class Port:
    """The live capability a stage gets as `port`: never serialized, never built from the request.

    context() -> {vault, place, room, lead, principal, route, rights, now_ms, stop_revision, limits,
    policy_revision, event_id}; read(kind, ref) -> {ref, rev, data} or held; commit(kind, ref, expected_rev, data)
    -> {ref, rev} or conflict/held; handoff(kind, event_id, binding) -> {status, receipt, ref};
    lookup(kind, event_id) -> proof or unknown. One home writer per place; a preview (dry) writes nothing live.
    """

    def __init__(self, door, bound, settings, principal, mode, request=None):
        self.door = door
        self.bound = bound
        self.settings = settings
        self.principal = principal
        self.mode = mode
        self.dry = mode == 'preview'
        self.request = {} if request is None else dict(request)
        self.body = _copy(self.request.get('body') or {})
        self.policy_revision = _digest(settings)
        self.now = now_ms()
        self.day = _day_of(settings, self.now)
        self.input_revision = _digest({'policy': self.policy_revision, 'body': self.body})
        self.route = _route_for(bound, principal, mode)
        self.root = os.path.join(bound['state_dir'], _digest(bound['place'])[:32])
        self.stop_revision = None
        self.paused = False
        self.wake = None
        self.event = None
        self._fenced = False
        self._file = None
        self._overlay = {}
        self._lock_depth = 0

    def context(self):
        return _copy({
            'vault': self.door.vault,
            'place': self.bound['place'],
            'room': self.bound['room'],
            'lead': self.bound['lead'],
            'principal': self.principal,
            'route': self.route,
            'rights': self.rights(self._file),
            'now_ms': self.now,
            'stop_revision': self.stop_revision,
            'limits': self.limits(self._file),
            'policy_revision': self.policy_revision,
            'event_id': self.event,
        })

    def rights(self, file):
        held = self.bound['rights'].get(self.principal, frozenset())
        scoped = {op: True for f, op in REGISTRY if f == file and op in held}
        scoped['paused'] = bool(self.paused)
        return scoped

    def limits(self, file):
        return dict(self.settings['limits'][STAGE_LIMITS[file]]) if file in STAGE_LIMITS else {}

    @contextmanager
    def writer_lock(self):
        """One home writer per place: a second writer meets conflict. A preview takes no lock and writes nothing."""
        if self.dry or self._lock_depth:
            self._lock_depth += 1
            try:
                yield
            finally:
                self._lock_depth -= 1
            return
        os.makedirs(self.root, mode=0o700, exist_ok=True)
        fd = os.open(os.path.join(self.root, 'writer.lock'), os.O_CREAT | os.O_RDWR, 0o600)
        try:
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                _fail('conflict', 'another home writer holds this place')
            self._lock_depth = 1
            try:
                yield
            finally:
                self._lock_depth = 0
        finally:
            os.close(fd)

    def read_state(self, name):
        path = os.path.join(self.root, name)
        if not os.path.isfile(path):
            return None
        try:
            with open(path, 'rb') as handle:
                obj = _loads(handle.read().decode('utf-8'))
        except (UnicodeDecodeError, ValueError):
            _fail('held', f'stale read: unreadable state {name}')
        if not isinstance(obj, dict):
            _fail('held', f'stale read: unreadable state {name}')
        return obj

    def write_state(self, name, obj):
        if self.dry:
            raise RuntimeError('a preview writes nothing live')
        os.makedirs(os.path.dirname(os.path.join(self.root, name)), mode=0o700, exist_ok=True)
        path = os.path.join(self.root, name)
        tmp = f'{path}.tmp.{os.getpid()}'
        fd = os.open(tmp, os.O_CREAT | os.O_WRONLY | os.O_TRUNC, 0o600)
        try:
            os.write(fd, _encode(obj).encode('utf-8'))
            os.fsync(fd)
        finally:
            os.close(fd)
        os.replace(tmp, path)

    def fence(self):
        """Live reads before each stage: pause, stop revision, scope and profile. A change holds, consuming nothing."""
        wake = self.door.wake(self.bound['room'], self.bound['lead'])
        if wake['line'] == 'paused':
            _fail('held', 'paused', data={'paused': True})
        clock = wake.get('clock')
        stop = clock.get('stop_revision') if isinstance(clock, dict) else None
        if self._fenced and stop != self.stop_revision:
            _fail('held', 'stopped: the stop revision changed', data={'paused': True})
        self.door.verify_scope(self.bound['room'], self.bound['lead'])
        if _digest(profile(self.door, self.bound['place'])) != self.policy_revision:
            _fail('held', 'stale read: the profile changed')
        self.stop_revision, self.paused, self.wake, self._fenced = stop, False, wake, True
        return wake

    def _record(self, kind, ref):
        if (kind, ref) in self._overlay:
            return self._overlay[(kind, ref)]
        return self.read_state(os.path.join('records', kind, _digest(ref)[:40] + '.json'))

    def read(self, kind, ref):
        if not (isinstance(kind, str) and NAME.fullmatch(kind) and isinstance(ref, str) and REF.fullmatch(ref)):
            return {'status': 'held', 'reason': 'bad kind or ref'}
        rec = self._record(kind, ref)
        if rec is None:
            return {'ref': ref, 'rev': None, 'data': None}
        return {'ref': ref, 'rev': rec['rev'], 'data': _copy(rec['data'])}

    def commit(self, kind, ref, expected_rev, data):
        if self._file is None:
            return {'status': 'held', 'reason': 'no operation is open'}
        if not (isinstance(kind, str) and NAME.fullmatch(kind) and isinstance(ref, str) and REF.fullmatch(ref)):
            return {'status': 'held', 'reason': 'bad kind or ref'}
        try:
            encoded = _encode(data)
        except (TypeError, ValueError):
            return {'status': 'held', 'reason': 'data is not plain JSON'}
        if len(encoded) > REQUEST_MAX:
            return {'status': 'held', 'reason': 'data exceeds REQUEST_MAX'}
        current = self._record(kind, ref)
        rev = current['rev'] if current else None
        if rev != expected_rev:
            return {'status': 'conflict', 'reason': 'expected revision is stale', 'rev': rev}
        new_rev = _digest({'kind': kind, 'ref': ref, 'prev': rev, 'data': data})[:32]
        rec = {'kind': kind, 'ref': ref, 'rev': new_rev, 'data': json.loads(encoded), 'day': self.day}
        if self.dry:
            self._overlay[(kind, ref)] = rec  # a preview sees its own writes and leaves nothing live
        else:
            self.write_state(os.path.join('records', kind, _digest(ref)[:40] + '.json'), rec)
        return {'ref': ref, 'rev': new_rev}

    def handoff(self, kind, event_id, binding):
        """Work that outlives the stage goes to the named supervised handler `kind`, once per event: no process."""
        named = isinstance(kind, str) and NAME.fullmatch(kind)
        if not named or not (isinstance(event_id, str) and REF.fullmatch(event_id)):
            return {'status': 'refused', 'receipt': None, 'ref': None}
        if self.dry or self._file is None:
            return {'status': 'held', 'receipt': None, 'ref': None}
        try:
            plain_binding = _copy(binding)
        except (TypeError, ValueError):
            return {'status': 'refused', 'receipt': None, 'ref': None}
        ledger = self.read_state('handoffs.json') or {}
        key = _digest([kind, event_id])
        if key not in ledger:
            place = self.bound['place']
            receipt = _digest({'kind': kind, 'event_id': event_id, 'binding': plain_binding, 'place': place})
            ledger[key] = {
                'kind': kind,
                'event_id': event_id,
                'binding': plain_binding,
                'receipt': receipt,
                'ref': f'handoff:{receipt[:24]}',
                'state': 'queued',
                'day': self.day,
            }
            self.write_state('handoffs.json', ledger)
        return {'status': 'done', 'receipt': ledger[key]['receipt'], 'ref': ledger[key]['ref']}

    def lookup(self, kind, event_id):
        entry = (self.read_state('handoffs.json') or {}).get(_digest([kind, event_id]))
        if entry is None:
            return {'status': 'unknown', 'receipt': None, 'ref': None}
        proof = {'kind': kind, 'event_id': event_id, 'receipt': entry['receipt'], 'ref': entry['ref']}
        return {'status': 'done', **proof}

    def invoke(self, file, op, args):
        """One fixed operation of one trusted sibling: its frozen envelope, else held (missing) or unknown."""
        run = stage(file)
        if run is None:
            return answer('held', f'missing peer: {file}', data={'op': op, 'peer': file})
        self._file = file
        try:
            reply = run(op, _copy(args), _StagePort(self))
        except (Exception, SystemExit):  # the operation may have done part of its work: unknown, never done
            return answer('unknown', f'peer failed: {op}', data={'op': op})
        finally:
            self._file = None
        return _envelope(reply, op)


class _StagePort:
    """What a stage holds of the port: its five calls, not the host's door, binding or files."""

    __slots__ = ('context', 'read', 'commit', 'handoff', 'lookup')

    def __init__(self, port):
        self.context = port.context
        self.read = port.read
        self.commit = port.commit
        self.handoff = port.handoff
        self.lookup = port.lookup


def _envelope(reply, op):
    if not isinstance(reply, dict) or set(reply) != {'status', 'reason', 'outputs', 'data'}:
        return answer('unknown', f'peer answer is not the frozen envelope: {op}', data={'op': op})
    if reply['status'] not in EXIT or not isinstance(reply['reason'], str):
        return answer('unknown', f'peer answer is not the frozen envelope: {op}', data={'op': op})
    if not isinstance(reply['outputs'], list) or not isinstance(reply['data'], dict):
        return answer('unknown', f'peer answer is not the frozen envelope: {op}', data={'op': op})
    try:
        return answer(reply['status'], reply['reason'], _copy(reply['outputs']), _copy(reply['data']))
    except (TypeError, ValueError):
        return answer('unknown', f'peer answer is not plain JSON: {op}', data={'op': op})


def _commitments(saved, request):
    by_id = dict(saved.get('commitments') or {})
    items = request.get('commitments')
    if items is not None and not isinstance(items, list):
        _fail('refused', 'invalid commitments')
    for item in items or []:
        if not isinstance(item, dict) or set(item) - {'id', 'at_ms', 'reason'}:
            _fail('refused', 'invalid commitment')
        cid, at_ms, reason = item.get('id'), item.get('at_ms'), item.get('reason')
        if not isinstance(cid, str) or not REF.fullmatch(cid):
            _fail('refused', 'invalid commitment id')
        if type(at_ms) is not int or at_ms < 0:
            _fail('refused', 'invalid commitment at_ms')
        if not isinstance(reason, str) or not reason.strip():
            _fail('refused', 'invalid commitment reason')
        by_id[cid] = {'id': cid, 'kind': 'commitment', 'at_ms': at_ms, 'reason': ' '.join(reason.split())[:160]}
    done = request.get('complete_commitments')
    if done is not None and not (isinstance(done, list) and all(isinstance(c, str) for c in done)):
        _fail('refused', 'invalid complete_commitments')
    for cid in done or []:
        by_id.pop(cid, None)
    return by_id


def _daily_candidate(settings, now, consumed, armed):
    today = _day_of(settings, now)
    opening = _opening_ms(settings, today)
    if armed.get('id') == f'daily:{today}' and opening <= now and today not in consumed:
        return opening  # an opening this host armed came and nothing consumed it (a stop, say): due now
    at = next_daily(settings, now)  # never an opening that passed before it was planned: no run on install
    while _day_of(settings, at) in consumed:
        at = next_daily(settings, at)
    return at


def _choose(settings, now, consumed, commitments, armed):
    at_ms = _daily_candidate(settings, now, consumed, armed)
    day = _day_of(settings, at_ms)
    reason = f'the listings opening of {day}'
    daily = {'id': f'daily:{day}', 'kind': 'daily', 'day': day, 'at_ms': at_ms, 'reason': reason}
    ordered = sorted(
        [daily, *commitments.values()],
        key=lambda c: (c['at_ms'], c['kind'] != 'commitment', c['id']),
    )
    return ordered[0], ordered[1:]


def _shown(line, at_s, reason):
    return line in (f'not before {at_s}: {reason}', f'due now: the wake the lead set: {reason}')


def plan(door, bound, settings, port):
    """Reduce the next daily opening and the lead's earlier pending commitments to ONE timed wake; keep the rest."""
    if port.principal != 'lead' or port.dry:
        _fail('refused', 'only the lead plans its wake')
    with port.writer_lock():
        port.fence()
        saved = port.read_state('plan.json') or {}
        consumed = set(saved.get('consumed') or [])
        commitments = _commitments(saved, port.request)
        armed = saved.get('armed') or {}
        winner, later = _choose(settings, port.now, consumed, commitments, armed)
        at_s = winner['at_ms'] // 1000
        line = port.wake['line']
        note = armed.get('note')
        if armed.get('at_s') != at_s or armed.get('reason') != winner['reason'] or not (
            _shown(line, at_s, winner['reason']) or line in PREEMPTING
        ):
            note = door.set_wake(at_s, winner['reason'])
        carrier = door.wake(bound['room'], bound['lead'])['line']
        if not (_shown(carrier, at_s, winner['reason']) or carrier in PREEMPTING):
            _fail('held', 'the carrier read does not show the planned wake', data={'carrier': carrier})
        port.write_state('plan.json', {
            'policy_revision': port.policy_revision,
            'schedule': {'timezone': settings['timezone'], 'daily_at': settings['daily_at']},
            'commitments': commitments,
            'consumed': sorted(consumed)[-31:],
            'armed': {'at_s': at_s, 'reason': winner['reason'], 'id': winner['id'], 'note': note},
            'next': winner,
            'later': later,
        })
        return answer(
            'done',
            'planned',
            outputs=[note],
            data={'next': winner, 'later': later, 'at_s': at_s, 'carrier': carrier},
        )


def _missing(ckpt):
    return [a for a in ckpt['needed'] if a not in ckpt['assigned']]


def _accepted(op, ckpt):
    return op in ckpt['accepted'] and not (op == 'research.assign' and _missing(ckpt))


def _strings(values):
    return [v for v in values if isinstance(v, str) and v] if isinstance(values, list) else []


def _accept(op, ckpt, res):
    data = res['data']
    ckpt['outputs'][op] = res['outputs']
    ckpt['quiet'] = ckpt['quiet'] or data.get('quiet') is True
    ckpt['partial'] = ckpt['partial'] or data.get('partial') is True
    ckpt['needed'] += [a for a in _strings(data.get('assignments')) if a not in ckpt['needed']]
    if op == 'research.assign':
        ckpt['assigned'] += [a for a in _strings(data.get('assigned')) if a not in ckpt['assigned']]
        if _missing(ckpt):
            ckpt['partial'] = True
            return
    if op not in ckpt['accepted']:
        ckpt['accepted'].append(op)


def _fresh(port, bucket):
    return {
        'place': port.bound['place'],
        'day': port.day,
        'bucket': bucket,
        'input_revision': port.input_revision,
        'cutoff_ms': port.now,
        'accepted': [],
        'outputs': {},
        'needed': [],
        'assigned': [],
        'quiet': False,
        'partial': False,
    }


def _inputs(ckpt):
    return {
        'accepted': list(ckpt['accepted']),
        'outputs': dict(ckpt['outputs']),
        'missing': _missing(ckpt),
        'assigned': list(ckpt['assigned']),
        'quiet': ckpt['quiet'],
    }


def _summary(port, mode, ckpt, executed, skipped):
    return {
        'mode': mode,
        'dry': port.dry,
        'day': ckpt['day'],
        'input_revision': ckpt['input_revision'],
        'executed': executed,
        'skipped': skipped,
        'accepted': list(ckpt['accepted']),
        'missing': _missing(ckpt),
        'quiet': ckpt['quiet'],
        'partial': ckpt['partial'] or bool(_missing(ckpt)),
    }


def _consume_and_rearm(port):
    """A daily walk consumed its day (quiet, partial or yielded alike); re-arm the next wake at once."""
    saved = port.read_state('plan.json') or {}
    saved['consumed'] = sorted(set(saved.get('consumed') or []) | {port.day})[-31:]
    port.write_state('plan.json', saved)
    return plan(port.door, port.bound, port.settings, port)['data']


def _walk(port, mode, ckpt, name):
    executed, skipped = [], []
    for file, op in REGISTRY:
        if op in SYNCING and mode in ('no-sync', 'preview'):
            skipped.append(op)
            continue
        if _accepted(op, ckpt):
            continue
        port.fence()
        port.event = _digest({'place': ckpt['place'], 'day': ckpt['day'], 'bucket': ckpt['bucket'],
                              'rev': ckpt['input_revision'], 'op': op})[:32]
        args = {'day': ckpt['day'], 'mode': mode, 'cutoff_ms': ckpt['cutoff_ms'], 'inputs': _inputs(ckpt),
                'body': port.body}
        res = port.invoke(file, op, args)
        if res['status'] != 'done':
            data = _summary(port, mode, ckpt, executed, skipped)
            data['yielded_at'] = op
            if name:
                port.write_state(name, ckpt)  # checkpoint before yielding
            if name and ckpt['bucket'] == 'daily':
                data['plan'] = _consume_and_rearm(port)
            return answer(res['status'], res['reason'], data=data)
        _accept(op, ckpt, res)
        if name:
            port.write_state(name, ckpt)  # checkpoint each accepted operation: it is never repeated
        executed.append(op)
    data = _summary(port, mode, ckpt, executed, skipped)
    if name and ckpt['bucket'] == 'daily':
        data['plan'] = _consume_and_rearm(port)
    reason = 'preview' if port.dry else ('day complete' if executed else 'already accepted')
    return answer('done', reason, outputs=[o for op in executed for o in ckpt['outputs'].get(op, [])], data=data)


def _daily_due_ms(port, saved):
    due_ms = _opening_ms(port.settings, port.day)
    schedule = {'timezone': port.settings['timezone'], 'daily_at': port.settings['daily_at']}
    if saved.get('schedule') != schedule and saved.get('policy_revision') != port.policy_revision:
        return due_ms
    for item in (saved.get('next'), *(saved.get('later') or [])):
        if isinstance(item, dict) and item.get('kind') == 'daily' and type(item.get('at_ms')) is int:
            return max(due_ms, item['at_ms'])
    return due_ms


def _check_daily_due(port):
    saved = port.read_state('plan.json') or {}
    consumed = saved.get('consumed')
    if isinstance(consumed, list) and port.day in consumed:
        _fail('held', 'not due: already consumed', data={'due': False, 'consumed': True})
    if _daily_due_ms(port, saved) > port.now:
        _fail('held', 'not due: the opening of this day has not come', data={'due': False})


def _has_accepted(ckpt):
    return bool(ckpt.get('accepted') or ckpt.get('assigned') or ckpt.get('outputs'))


def _complete_one_off(ckpt):
    needed, assigned, accepted = ckpt.get('needed'), ckpt.get('assigned'), ckpt.get('accepted')
    if not (isinstance(needed, list) and isinstance(assigned, list) and isinstance(accepted, list)):
        return False
    return all(_accepted(op, ckpt) for _, op in REGISTRY)


def _same_slot(prior, port, bucket):
    return (
        prior.get('place') == port.bound['place']
        and prior.get('day') == port.day
        and prior.get('bucket') == bucket
    )


def _prior_accepted_checkpoint(port, bucket, name):
    if not os.path.isdir(port.root):
        return None
    prefix = f'day-{port.day}-{bucket}-'
    for entry in sorted(os.listdir(port.root)):
        if entry == name or not (entry.startswith(prefix) and entry.endswith('.json')):
            continue
        prior = port.read_state(entry)
        if prior is None or not _same_slot(prior, port, bucket) or not _has_accepted(prior):
            continue
        if bucket == 'one-off' and _complete_one_off(prior):
            continue
        return prior
    return None


def _check_prior_accepted(port, bucket, name, ckpt):
    if ckpt is not None and ckpt.get('input_revision') != port.input_revision:
        _fail('held', 'stale read: checkpoint input revision mismatch')
    if ckpt is not None and _has_accepted(ckpt):
        return
    if _prior_accepted_checkpoint(port, bucket, name) is not None:
        _fail(
            'held',
            'stale read: accepted operations exist for this place, day and bucket under another input revision',
        )


def run_day(port, mode, resume):
    """One day of the listings skill in stage order: checkpointed, resumable by place, day and input revision."""
    if mode not in MODES or mode == 'interactive':
        _fail('refused', 'unknown mode for run')
    if port.principal != 'lead':
        _fail('refused', 'only the lead runs its day')
    if port.dry:
        if resume:
            _fail('refused', 'a preview has nothing to resume')
        port.fence()
        return _walk(port, mode, _fresh(port, 'preview'), None)
    bucket = 'one-off' if mode == 'one-off' else 'daily'
    with port.writer_lock():
        port.fence()
        name = f'day-{port.day}-{bucket}-{port.input_revision[:24]}.json'
        ckpt = port.read_state(name)
        if resume and ckpt is None:
            _fail('held', 'stale read: no checkpoint for this place, day and input revision')
        if bucket == 'daily' and ckpt is None:
            _check_daily_due(port)
        _check_prior_accepted(port, bucket, name, ckpt)
        return _walk(port, mode, ckpt or _fresh(port, bucket), name)


def _kit_channel():
    """The authenticated kit channel: an inherited connected Unix socket (ONEIRON_CONTROL_FD) of this user's kit."""
    raw = os.environ.get('ONEIRON_CONTROL_FD', '')
    if not raw.isdigit() or int(raw) < 3:
        _fail('refused', 'serve-once needs the authenticated kit channel')
    try:
        if not stat.S_ISSOCK(os.fstat(int(raw)).st_mode):
            _fail('refused', 'serve-once needs the authenticated kit channel')
        channel = socket.socket(fileno=int(raw))
    except OSError:
        _fail('refused', 'serve-once needs the authenticated kit channel')
    try:
        creds = channel.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize('3i'))
        pid, uid, _gid = struct.unpack('3i', creds)
    except OSError:
        pid, uid = 0, -1
    if channel.family != socket.AF_UNIX or channel.type != socket.SOCK_STREAM or pid <= 0 or uid != os.getuid():
        channel.close()
        _fail('refused', 'serve-once needs the authenticated kit channel')
    return channel


def _permit(channel, op):
    """Ask the kit for this one operation ("go <op>"); its answer line is the event id, else refused."""
    line = b''
    try:
        channel.settimeout(30)
        channel.sendall(f'go {op}\n'.encode('utf-8'))
        while b'\n' not in line and len(line) < 512:
            part = channel.recv(512 - len(line))
            if not part:
                break
            line += part
    except OSError:
        _fail('refused', 'the kit channel failed')
    head, sep, _ = line.partition(b'\n')
    try:
        event = _loads(head.decode('utf-8')) if sep else None
    except (UnicodeDecodeError, ValueError):
        event = None
    if not isinstance(event, str) or not REF.fullmatch(event):
        _fail('refused', 'the kit withheld the operation')
    return event


def serve_once():
    """One authenticated inbound operation from the enrolled kit (no listener); its body comes on private stdin."""
    channel = _kit_channel()
    try:
        request = _checked(read_request(), 'serve-once')
        files = {op: file for file, op in REGISTRY}
        op = request.get('op')
        if not isinstance(op, str) or op not in files:
            _fail('refused', 'not a fixed operation')
        event = _permit(channel, op)
    finally:
        channel.close()
    bound = binding()
    door = Door(bound)
    door.verify_vault()
    principal = _principal_of(bound, door.actor)
    if op not in bound['rights'][principal]:
        _fail('refused', 'the caller holds no right to this operation')
    settings = profile(door, bound['place'])
    port = Port(door, bound, settings, principal, 'interactive', request)
    with port.writer_lock():
        port.fence()
        served = port.read_state('served.json') or {}
        if event in served:
            return answer(**served[event])  # an accepted operation is never repeated
        port.event = event
        args = {'day': port.day, 'mode': 'interactive', 'cutoff_ms': port.now, 'inputs': {}, 'body': port.body}
        res = port.invoke(files[op], op, args)
        reply = answer(
            res['status'],
            res['reason'],
            res['outputs'],
            {'op': op, 'principal': principal, 'route': port.route, 'event_id': event, 'result': res['data']},
        )
        if res['status'] == 'done':
            port.write_state('served.json', {**served, event: reply})
        return reply


def _command(argv):
    if not argv or argv[0] not in FIELDS:
        _fail('refused', 'usage: day.py plan|run|resume|serve-once')
    command, rest = argv[0], argv[1:]
    if not rest:
        return command, 'daily'
    if command in ('run', 'resume') and len(rest) == 2 and rest[0] == '--mode' and rest[1] in MODES:
        return command, rest[1]
    _fail('refused', 'usage: day.py run|resume [--mode MODE]')


def _dispatch(argv):
    command, mode = _command(argv)
    if command == 'serve-once':
        return serve_once()
    request = _checked(read_request(), command)
    bound = binding()
    door = Door(bound)
    door.verify_vault()
    if _principal_of(bound, door.actor) != 'lead':
        _fail('refused', 'only the lead plans and runs its day')
    settings = profile(door, bound['place'])
    port = Port(door, bound, settings, 'lead', mode, request)
    if command == 'plan':
        return plan(door, bound, settings, port)
    return run_day(port, mode, resume=command == 'resume')


def main():
    try:
        reply = _dispatch(sys.argv[1:])
    except _Fault as fault:
        reply = fault.reply
    except OSError:
        reply = answer('unknown', 'the home state could not be read or written')
    except Exception:  # never a traceback and never done: what happened is not known
        reply = answer('unknown', 'the host failed unexpectedly')
    sys.stdout.write(_encode(reply) + '\n')
    return EXIT[reply['status']]


if __name__ == '__main__':
    sys.exit(main())
