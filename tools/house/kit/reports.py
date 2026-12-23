"""Signed lead reports, urgent desk holds, questions, replies and letters, carried by one seat.

`python3 -I reports.py OP` reads one frame on stdin, {vault, place, room, lead, phase, source,
revision, settings, input}, and prints one JSON object {state, refs, reason}. OP is `report`,
`desk`, `question`, `reply` or `letter`. The exit code is 0 for every disposition the piece
reaches (done, waiting, refused) and 1 when the door leaves the outcome unknown.

The request is an observation note its sender wrote and pinned in their own scope: the frame's
`source` and `revision`. Under the carrier's own key (ONEIRON_AS, never the Owner's) the piece
reads that note through the door and goes on only when it stands exactly at the frame's place,
at the frame's pin, written and last edited by the frame's lead, and its text is the frame's
input as JSON. The routes come from the read-only kit profile alone; the input's own addresses
select nothing and must match them.

- report: the lead's dated report as one active note on the shared desk route, one for each
  lead and day. A same-day revision updates that active note in place rather than duplicating it.
  Its lines fit the desk's line budget where `settings` names one; its long `needs` stays behind a private
  reference to the lead's own note.
- desk: an urgent line held as an addressed Talk ask on the duty route, keyed by the lead's lane
  and the incident: the same incident again keeps that one line.
- question: an addressed Talk ask on the design route (`design`) or the work table (`work`).
- reply: the reply as a note on the reply route, about the question's source id and its own.
- letter: a letter or order between the approved pair: an outward note in the sender's own
  scope, then an inward note on the pair's route.

Each delivered note is about the source it carries (`notes.list` by `about` finds it again). An
ask is only ever addressed to a seat, never to the Owner, in a room the carrier is in now. A
report or an urgent line never goes to the frame's own place and room, the owner topic.

Every delivered record names its sender by id; none is posted as the Owner's, and no receipt is
posted as a turn. Each outward component asks the control descriptor first (`go <source>`) and
goes on only when the line back is the frame's revision.
"""

import contextlib
import datetime
import fcntl
import hashlib
import json
import os
import re
import stat
import subprocess
import sys


FRAME = {'vault', 'place', 'room', 'lead', 'phase', 'source', 'revision', 'settings', 'input'}
LAUNCH = ('ONEIRON_PROGRAM', 'ONEIRON_DOOR', 'ONEIRON_AS', 'ONEIRON_KIT_PROFILE',
          'ONEIRON_CONTROL_FD')
SCOPE = ('vault', 'place', 'room', 'lead')
ROUTES = ('desk', 'duty', 'design', 'table', 'reply', 'pair')
ASK_ROUTES = ('duty', 'design', 'table')
INPUT = {
    'report': {'kind', 'from', 'to', 'day', 'action', 'moved', 'quote', 'time', 'waits', 'next',
               'needs'},
    'desk': {'incident', 'revision', 'from', 'to', 'kind', 'need', 'until', 'default',
             'source_ref'},
    'question': {'from', 'to', 'kind', 'text'},
    'reply': {'from', 'to', 'kind', 'text', 'source_ref'},
    'letter': {'from', 'to', 'kind', 'text'},
}
REQUIRED_INPUT = {
    'report': {'kind', 'from', 'to', 'day', 'action'},
    'desk': INPUT['desk'],
    'question': INPUT['question'],
    'reply': INPUT['reply'],
    'letter': INPUT['letter'],
}
# The ops whose delivery is an addressed Talk ask in the route's room: due work there.
ASKS = ('desk', 'question')
# The ops that never deliver into the lead's own scope, the topic the lead keeps with the Owner.
AWAY = ('report', 'desk')
# The route each kind of request goes by.
ROUTE_OF = {'report': 'desk', 'urgent': 'duty', 'design': 'design', 'work': 'table',
            'reply': 'reply', 'letter': 'pair', 'order': 'pair'}
KINDS = {'report': ('report',), 'desk': ('urgent',), 'question': ('design', 'work'),
         'reply': ('reply',), 'letter': ('letter', 'order')}
REPORT_FIELDS = ('moved', 'quote', 'time', 'waits', 'next')
# The lead kit's own name of the budget (packs/pack-talk/src/lead_defaults.rs) comes first; the
# shorter spelling is read only when it is absent. Neither has a value of its own here, and a
# budget the settings do not name is no limit.
LINE_BUDGET = ('report_lines_per_day', 'lines')
IDENTIFIER = re.compile('01[0-9a-f]{64}')
DAY = re.compile('[0-9]{4}-[0-9]{2}-[0-9]{2}')
PRIVATE_PREFIX = 'oneiron://private/'
PRIVATE_PAGE = 'oneiron://private/page/'
# The vault's words for a call out of the seat's reach; it refuses the rest for reasons of its own.
UNREACHED = ('grant.', 'talk.not_in_room')


class Outcome(Exception):
    """A run that ends short of done. Its reason is a fixed word that quotes nothing given."""

    def __init__(self, state, reason):
        super().__init__(reason)
        self.state = state
        self.reason = reason


def require(ok, reason='invalid-request'):
    if not ok:
        raise Outcome('refused', reason)


def unique(pairs):
    fields = dict(pairs)
    require(len(fields) == len(pairs))
    return fields


def no_constant(name):
    raise ValueError(name)


def decode(text):
    return json.loads(text, object_pairs_hook=unique, parse_constant=no_constant)


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'), allow_nan=False)


def same(left, right):
    # JSON equality with no conversion: 1, 1.0, true and "1" are four different values.
    return encode(left) == encode(right)


def readable(data):
    """The JSON object some bytes hold, or None."""
    try:
        value = decode(data)
    except (ValueError, Outcome, RecursionError):
        return None
    return value if isinstance(value, dict) else None


def digest(*fields):
    return hashlib.sha256(encode(list(fields)).encode()).hexdigest()


def identifier(value):
    return isinstance(value, str) and IDENTIFIER.fullmatch(value) is not None


def line(value):
    """A non-empty text of one line."""
    return isinstance(value, str) and value.strip() != '' and value.isprintable()


def said(value):
    """A field of the input as the delivered text shows it: a list one item to a line."""
    if isinstance(value, list):
        return '\n'.join(item if isinstance(item, str) else encode(item) for item in value)
    if value is None:
        return 'none'
    return value if isinstance(value, str) else encode(value)


def check_route(name, value):
    require(isinstance(value, dict), 'invalid-launch')
    require('place' in value and isinstance(value['place'], dict), 'invalid-launch')
    require('to' in value, 'invalid-launch')
    room = value.get('room')
    if name in ASK_ROUTES:
        require(identifier(room) and identifier(value['to']), 'invalid-launch')
    elif name == 'desk':
        require((room is None or identifier(room)) and line(value['to']), 'invalid-launch')
    else:
        require((room is None or identifier(room)) and identifier(value['to']), 'invalid-launch')


def load_profile():
    path = os.environ['ONEIRON_KIT_PROFILE']
    require(os.path.isabs(path), 'invalid-launch')
    try:
        # Never wait on a FIFO that stands where the profile should be.
        handle = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_CLOEXEC)
        with os.fdopen(handle, 'rb') as file:
            mode = os.fstat(file.fileno()).st_mode
            require(stat.S_ISREG(mode), 'invalid-launch')
            data = file.read()
    except OSError:
        raise Outcome('refused', 'invalid-launch') from None
    profile = readable(data)
    require(profile is not None, 'invalid-launch')
    source = profile.get('source')
    require(isinstance(source, dict) and set(SCOPE) <= set(source), 'invalid-launch')
    for name in ROUTES:
        if name in profile and profile[name] is not None:
            check_route(name, profile[name])
    return profile


def check_frame(op, frame, profile):
    require(isinstance(frame, dict) and frame.keys() == FRAME)
    require(frame['phase'] == 'request' and isinstance(frame['place'], dict))
    # The source goes out as it is, on a line of its own.
    require(all(identifier(frame[key]) for key in ('vault', 'room', 'lead', 'source')))
    require(isinstance(frame['settings'], dict) and isinstance(frame['input'], dict))
    # The frame's scope is the one the profile binds, exactly.
    require(all(same(frame[key], profile['source'][key]) for key in SCOPE), 'not-authorized')
    data = frame['input']
    require(REQUIRED_INPUT[op] <= data.keys() <= INPUT[op] and data['kind'] in KINDS[op])
    require(data['from'] == frame['lead'], 'not-authorized')
    name = ROUTE_OF[data['kind']]
    route = profile.get(name)
    require(route is not None, 'unapproved-route')
    # The input's address selects nothing: it is the approved route's, or the request stops.
    require(data['to'] == route['to'], 'unapproved-route')
    if op in AWAY:
        # A report goes to the shared desk and an urgent line to the duty room, never to the
        # owner topic: the frame's own place and room.
        require(not same(route['place'], frame['place']), 'unapproved-route')
        require(route.get('room') != frame['room'], 'unapproved-route')
    return route


def unwrap_map(value):
    if isinstance(value, dict) and list(value.keys()) == ['Map'] and isinstance(value['Map'], dict):
        return value['Map']
    return value


def unwrap_int(value):
    if isinstance(value, dict) and list(value.keys()) == ['Int']:
        value = value['Int']
    require(type(value) is int and value >= 0)
    return value


def report_text(frame, data, route):
    """The desk's view of one report: its first line the action, then the report's own lines."""
    action = data['action']
    require(isinstance(action, str) and action.split('\n', 1)[0].strip() != '')
    require(isinstance(data['day'], str) and DAY.fullmatch(data['day']))
    try:
        datetime.date.fromisoformat(data['day'])
    except ValueError:
        raise Outcome('refused', 'invalid-request') from None
    raw_needs = data.get('needs')
    if isinstance(raw_needs, str) and line(raw_needs) and raw_needs.startswith(PRIVATE_PREFIX):
        needs = raw_needs
    elif identifier(raw_needs):
        needs = PRIVATE_PAGE + raw_needs
    elif raw_needs:
        needs = PRIVATE_PAGE + frame['source']
    else:
        needs = 'none'
    lines = [action, f"report {data['day']} from {frame['lead']} to {route['to']}"]
    lines += [f'{name}: {said(data.get(name))}' for name in REPORT_FIELDS]
    lines.append(f'needs: {needs}')
    return '\n'.join(lines)


def line_budget(settings):
    """The most lines a report may have, or None: no limit."""
    root = unwrap_map(settings)
    require(isinstance(root, dict))
    desk = root.get('desk')
    if desk is not None:
        desk = unwrap_map(desk)
        require(isinstance(desk, dict))
    found = []
    for name in LINE_BUDGET:
        if isinstance(desk, dict) and name in desk:
            found.append(unwrap_int(desk[name]))
        dotted = f'desk.{name}'
        if dotted in root:
            found.append(unwrap_int(root[dotted]))
    return min(found, default=None)


class Door:
    """Calls through the linked program, proved by the launch's key, each answered to it alone."""

    def __init__(self):
        program = os.environ['ONEIRON_PROGRAM']
        require(os.path.isabs(program), 'invalid-launch')
        self.program = program
        self.command = [program, '--as', os.environ['ONEIRON_AS'], 'call']
        self.env = {'ONEIRON_DOOR': os.environ['ONEIRON_DOOR']}
        self.seat = None
        self._owner = None

    def owner(self, expected_vault):
        """The vault's Owner id (`first_person`), queried via status only when needed."""
        if self._owner is not None:
            return self._owner
        code, raw = self.answer([self.program, 'status'], b'')
        reply = readable(raw) if code == 0 else None
        if (reply is not None and same(reply.get('vault'), expected_vault)
                and identifier(reply.get('first_person'))):
            self._owner = reply['first_person']
        return self._owner

    def call(self, place, verb, args=None, key=None):
        command = [*self.command, verb, '--place', encode(place), '--args-stdin']
        if key is not None:
            command += ['--call', key]
        code, raw = self.answer(command, encode(args).encode())
        reply = readable(raw)
        if reply is None:
            # No answer that reads: the call may or may not have landed.
            raise Outcome('unknown', 'door-unanswered')
        if 'answer' not in reply:
            data = reply.get('data')
            word = data.get('word') if isinstance(data, dict) else None
            if not isinstance(word, str) or not word:
                raise Outcome('unknown', 'door-unanswered')
            if word == 'gate.call_id_reused':
                raise Outcome('refused', 'duplicate')
            raise Outcome('refused', 'not-authorized' if word.startswith(UNREACHED) else
                          'door-refused')
        if code != 0:
            raise Outcome('unknown', 'door-unanswered')
        if reply['answer'] == 'held':
            raise Outcome('waiting', 'held')
        receipt = reply['receipt']
        require(reply['answer'] == 'done' and receipt['end'] == 'Applied', 'not-authorized')
        require(receipt['verb'] == verb and same(receipt['place'], place), 'not-authorized')
        actor = receipt['actor']
        require(actor['kind'] == 'Person' and identifier(actor['id']), 'not-authorized')
        # The first answer names the seat; every later one is answered to that seat alone.
        self.seat = self.seat or actor['id']
        require(actor['id'] == self.seat, 'not-authorized')
        return reply['output']

    def answer(self, command, data):
        # No limit of the kit's own on a call: the launcher that runs the piece bounds its time.
        try:
            done = subprocess.run(command, input=data, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, env=self.env, check=False)
        except OSError:
            raise Outcome('unknown', 'door-unavailable') from None
        return done.returncode, done.stdout


class Control:
    """The launcher's two-way descriptor: `go <source>` goes out, and one line comes back."""

    def __init__(self, frame):
        fd = os.environ['ONEIRON_CONTROL_FD']
        require(fd.isascii() and fd.isdigit() and int(fd) > 1, 'invalid-launch')
        self.fd = int(fd)
        try:
            os.fstat(self.fd)
        except OSError:
            raise Outcome('refused', 'invalid-launch') from None
        self.line = f"go {frame['source']}\n".encode()
        self.revision = frame['revision']
        self.closed = False

    def release(self):
        """True only when the line back is the frame's revision as JSON: never on `stop`."""
        if self.closed:
            return False
        try:
            data = self.line
            while data:
                data = data[os.write(self.fd, data):]
            answer = bytearray()
            # One line, read a byte at a time so that nothing after it is taken.
            while not answer.endswith(b'\n'):
                byte = os.read(self.fd, 1)
                if not byte:
                    break
                answer += byte
        except OSError:
            answer = b''
        released = answer.endswith(b'\n') and answer.strip() != b'stop'
        if released:
            try:
                released = same(decode(bytes(answer[:-1])), self.revision)
            except (ValueError, Outcome, RecursionError):
                released = False
        # Whatever stopped one release stops the rest of the run.
        self.closed = not released
        return released


class Writer:
    """Each outward component asks for its own release first; a stop after one part leaves the
    rest waiting, and nothing unreleased is ever answered done."""

    def __init__(self, door, control):
        self.door = door
        self.control = control
        self.count = 0

    def release(self):
        if not self.control.release():
            raise Outcome('waiting' if self.count else 'refused', 'not-released')

    def settle(self, plan):
        """One component: its release, then its write (none for one that already stands)."""
        self.release()
        try:
            found = plan()
        except Outcome:
            raise
        except Exception:
            # An answer that does not read after the release: the write may have landed.
            raise Outcome('unknown', 'door-unanswered') from None
        self.count += 1
        return found


@contextlib.contextmanager
def serialized():
    """One request at a time at this seat, from its first look-up to its last write."""
    try:
        handle = os.open(os.environ['ONEIRON_AS'], os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
    except OSError:
        raise Outcome('refused', 'invalid-launch') from None
    try:
        fcntl.flock(handle, fcntl.LOCK_EX)
        yield
    finally:
        os.close(handle)


class Vault:
    """What a run reads and writes through the door, each at exactly the place it names."""

    def __init__(self, door, frame):
        self.door = door
        self.frame = frame

    def is_non_owner(self, kinds, person):
        kind = kinds.get(person)
        if kind == 'Agent':
            return True
        if kind == 'Human':
            owner = self.door.owner(self.frame['vault'])
            return owner is not None and person != owner
        return False

    def check_people(self, op, route):
        """The carrier is a non-Owner seat distinct from the lead; the lead is never the Owner.
        Asks, replies and letters reach non-Owner people only, never the Owner."""
        vault = self.door.call(self.frame['place'], 'vault.read')['vault']
        require(same(vault, self.frame['vault']), 'not-authorized')
        seat = self.door.seat
        people = self.door.call(self.frame['place'], 'people.read')['people']
        kinds = {pair[0]: pair[1] for pair in people}
        lead = self.frame['lead']
        require(kinds.get(seat) == 'Agent' and seat != lead, 'not-authorized')
        require(self.is_non_owner(kinds, lead), 'not-authorized')
        to = route['to']
        if op == 'report':
            if identifier(to):
                require(to in kinds, 'unapproved-route')
        elif op == 'letter':
            require(self.is_non_owner(kinds, to) and to != lead, 'unapproved-route')
        else:
            require(self.is_non_owner(kinds, to), 'unapproved-route')

    def in_room(self, route):
        """The carrier and recipient are in the route's room now: no ask goes out unreached."""
        roster = self.door.call(route['place'], 'scope.read_roster', {
            'of': route['room'], 'within': {'from': None, 'until': None}, 'labels': False,
        })
        # None: no such room, or one the carrier is not in.
        require(isinstance(roster, dict) and roster['of'] == route['room'], 'not-authorized')
        require(roster['private_thread'] is False, 'not-authorized')
        now = {member['who'] for member in roster['members'] if member['in_now'] is True}
        require(self.door.seat in now, 'not-authorized')
        require(route['to'] in now, 'unapproved-route')

    def exact(self, place, note):
        # A call at a place also shows the notes of the places inside it.
        expected_key = {'table': 'memory.entity', 'key': list(bytes.fromhex(note['note']))}
        require(same(note['key'], expected_key), 'not-authorized')
        seen = self.door.call(place, 'memory.read_row', note['key'])
        require(same(seen['key'], expected_key), 'not-authorized')
        row = seen['row']
        require(row['stamp']['who'] == note['writer'], 'not-authorized')
        return same(row['place'], place)

    def source(self):
        """The request as its lead left it: at the frame's place and pin, theirs alone."""
        frame = self.frame
        try:
            view = self.door.call(frame['place'], 'notes.brief.view', {'note': frame['source']})
        except Outcome as outcome:
            # A source the carrier is not shown at the frame's place is no request of this scope.
            require(outcome.state != 'refused', 'not-authorized')
            raise
        note = view['note']
        require(note['note'] == frame['source'] and note['kind'] == 'observation',
                'not-authorized')
        require(note['status'] in ('Active', 'Sealed'), 'not-authorized')
        require(note['writer'] == note['editor'] == frame['lead'], 'not-authorized')
        require(note['pin'] is not None and same(note['pin'], frame['revision']), 'not-authorized')
        require(self.exact(frame['place'], note), 'not-authorized')
        require(same(readable(view['text'].encode()), frame['input']), 'not-authorized')

    def own_note(self, place, tag):
        """The carrier's own note of this tag at exactly this place, with its text, or None."""
        notes = self.door.call(place, 'notes.list', {'kind': 'observation', 'tag': tag})
        mine = [note for note in notes if note['writer'] == self.door.seat]
        mine = [note for note in mine if self.exact(place, note)]
        require(len(mine) <= 1, 'duplicate')
        if not mine:
            return None
        view = self.door.call(place, 'notes.brief.view', {'note': mine[0]['note']})
        return view['note'], view['text']

    def own_turn(self, route, marker):
        """The carrier's own turn in the route's room whose last line is `marker` (or None), and
        the room's head: the turn a new one follows."""
        after, seen = None, set()
        while True:
            page = self.door.call(route['place'], 'talk.read.room',
                                  {'room': route['room'], 'after': after, 'rows': None})
            head = page['head']
            require(head is None or identifier(head), 'not-authorized')
            for turn in page['turns']:
                row = turn['row']
                if row['author'] != self.door.seat or row['room'] != route['room']:
                    continue
                text = ''.join(message['text'] or '' for message in turn['messages'])
                if turn['end'] == 'Complete' and text.rsplit('\n', 1)[-1] == marker:
                    return (turn['turn'], text), head
            after = page['next_after']
            if after is None:
                return None, head
            require(encode(after) not in seen, 'not-authorized')
            seen.add(encode(after))

    def create(self, place, note, key):
        """A note of the carrier's at exactly this place, as `note` names its title, tags, the
        sources it is about, its text and its origin. Memory makes the note's id from the origin,
        so an origin never holds the note's own content: no source id it is about, no text."""
        made = self.door.call(place, 'notes.create', {
            'kind': 'observation', 'title': note['title'], 'tags': note['tags'],
            'about': note['about'], 'text': note['text'],
            'overrides': {'extraction': 'disabled'}, 'source': 'Observed', 'written_from': [],
            'origin': list(note['origin'].encode()),
        }, key)
        require(identifier(made['note']), 'not-authorized')
        return made['note']

    def edit(self, place, note, pin, text, key):
        edited = self.door.call(place, 'memory.edit_document', {
            'entity': note, 'replace': text, 'at': pin, 'source': 'Observed', 'written_from': [],
        }, key)
        require(edited['pin'] is not None, 'not-authorized')

    def post(self, route, head, text, key):
        posted = self.door.call(route['place'], 'talk.turn.post', {
            'placing': {'room': route['room'], 'thread': None, 'head': head, 'answers': None,
                        'addressed': [{'Person': route['to']}], 'once_for': None,
                        'continues': None, 'regenerates': None, 'started_session': None},
            'parts': [{'text': text, 'quote': None}], 'end': 'Complete',
        }, key)
        require(posted['end'] == 'Complete' and identifier(posted['turn']), 'not-authorized')
        return posted['turn']


def note_part(vault, place, note, key):
    """One delivered note, looked up by its last tag: the one that stands with the same words,
    or a new one."""
    found = vault.own_note(place, note['tags'][-1])
    if found is not None:
        # A source is delivered once: the same words again are the note that stands.
        require(found[1] == note['text'], 'duplicate')
        return lambda: found[0]['note']
    return lambda: vault.create(place, note, key)


def report(frame, route, vault, writer):
    data = frame['input']
    text = report_text(frame, data, route)
    budget = line_budget(frame['settings'])
    require(budget is None or text.count('\n') + 1 <= budget, 'over-limit')
    day = digest('desk-report', frame['vault'], frame['lead'], data['day'])
    tags = ['desk-report', f'desk-report-{day}']
    view = {'title': f"report {data['day']} {frame['lead']}", 'tags': tags,
            'about': [frame['source']], 'text': text, 'origin': f'desk-report/{day}'}
    revision = digest(day, frame['source'], frame['revision'])
    found = vault.own_note(route['place'], tags[1])
    if found is None:
        return [writer.settle(lambda: vault.create(route['place'], view, f'report:{revision}'))]
    note, standing = found
    if standing != text:
        writer.settle(lambda: vault.edit(route['place'], note['note'], note['pin'], text,
                                         f'report-edit:{revision}'))
    else:
        writer.settle(lambda: None)
    return [note['note']]


def desk(frame, route, vault, writer):
    data = frame['input']
    incident = data['incident']
    require(line(incident) or (type(incident) is int))
    require(isinstance(data['need'], str) and data['need'].strip() != '')
    lane = digest('lane', *[frame[key] for key in SCOPE])
    held = digest('held', lane, incident)
    marker = f'held {held}'
    text = '\n'.join([
        f"URGENT {said(incident)}: {data['need']}",
        f"from {frame['lead']} to {route['to']}; until {said(data['until'])}; "
        f"default {said(data['default'])}",
        f"incident revision {said(data['revision'])}; source {said(data['source_ref'])}",
        marker,
    ])
    found, head = vault.own_turn(route, marker)
    if found is not None:
        # The same lane and incident again keep the one line that is held.
        return [writer.settle(lambda: found[0])]
    return [writer.settle(lambda: vault.post(route, head, text, f'held:{held}'))]


def question(frame, route, vault, writer):
    data = frame['input']
    require(isinstance(data['text'], str) and data['text'].strip() != '')
    marker = f"question {frame['source']}"
    text = '\n'.join([data['text'], f"{data['kind']} question from {frame['lead']} to "
                      f"{route['to']}", marker])
    found, head = vault.own_turn(route, marker)
    if found is not None:
        # One ask for each source: the same words again are the ask that stands.
        require(found[1] == text, 'duplicate')
        return [writer.settle(lambda: found[0])]
    key = f"question:{digest('question', frame['source'])}"
    return [writer.settle(lambda: vault.post(route, head, text, key))]


def reply(frame, route, vault, writer):
    data = frame['input']
    require(isinstance(data['text'], str) and data['text'].strip() != '')
    asked = data['source_ref']
    require(line(asked))
    text = '\n'.join([data['text'], f"reply from {frame['lead']} to {route['to']}",
                      f'question {asked}'])
    about = [asked, frame['source']] if identifier(asked) else [frame['source']]
    note = {'title': f'reply to {asked}', 'about': about, 'text': text,
            'tags': ['reply', f'reply-{asked}', f"reply-source-{frame['source']}"],
            'origin': f"reply/{digest('reply', frame['source'])}"}
    revision = digest('reply', frame['source'], frame['revision'])
    return [writer.settle(note_part(vault, route['place'], note, f'reply:{revision}'))]


def letter(frame, route, vault, writer):
    data = frame['input']
    require(isinstance(data['text'], str) and data['text'].strip() != '')
    kind, lead, to, source = data['kind'], frame['lead'], route['to'], frame['source']
    text = '\n'.join([data['text'], f'{kind} from {lead} to {to}'])
    revision = digest('letter', source, frame['revision'])
    outward = {'title': f'{kind} to {to}', 'tags': ['letter-out', f'letter-out-{source}'],
               'about': [source], 'text': text,
               'origin': f"letter-out/{digest('letter-out', source)}"}
    inward = {'title': f'{kind} from {lead}', 'tags': ['letter-in', f'letter-in-{source}'],
              'about': [source], 'text': text,
              'origin': f"letter-in/{digest('letter-in', source)}"}
    # Both parts are looked up before the first goes out, so a refusal writes neither.
    plans = [
        note_part(vault, frame['place'], outward, f'letter-out:{revision}'),
        note_part(vault, route['place'], inward, f'letter-in:{revision}'),
    ]
    return [writer.settle(plan) for plan in plans]


OPS = {'report': report, 'desk': desk, 'question': question, 'reply': reply, 'letter': letter}


def run(op):
    require(op in OPS)
    # Exactly the launch's five names are read, and nothing else of the environment.
    require(all(os.environ.get(name) for name in LAUNCH), 'invalid-launch')
    require(os.path.isdir(os.environ['ONEIRON_AS']), 'invalid-launch')
    frame = decode(sys.stdin.buffer.read())
    profile = load_profile()
    route = check_frame(op, frame, profile)
    door = Door()
    control = Control(frame)
    vault = Vault(door, frame)
    vault.check_people(op, route)
    vault.source()
    if op in ASKS:
        vault.in_room(route)
    with serialized():
        return OPS[op](frame, route, vault, Writer(door, control))


def main():
    # The control descriptor may be fd 2: nothing of Python's own may ever be written there.
    sys.stderr = open(os.devnull, 'w')
    try:
        require(len(sys.argv) == 2)
        state, reason, refs = 'done', 'ok', run(sys.argv[1])
    except Outcome as outcome:
        state, reason, refs = outcome.state, outcome.reason, []
    except Exception:
        # Whatever else went wrong: one refusal that quotes none of it.
        state, reason, refs = 'refused', 'invalid-request', []
    answer = json.dumps({'state': state, 'refs': refs, 'reason': reason}, separators=(',', ':'))
    sys.stdout.write(answer + '\n')
    sys.stdout.flush()
    return 1 if state == 'unknown' else 0


if __name__ == '__main__':
    sys.exit(main())
