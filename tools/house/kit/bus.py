"""Scoped research threads between leads and their assistants, kept in Notes by one broker.

`python3 -I bus.py OP` reads one frame on stdin and prints one JSON object {state, reason, refs};
the exit code is 0 whatever the state. OP is a request (delegate, reply, cancel, mark) or `new`.

A request is a bus-in note its sender wrote in their own inbox scope. Under its own key the
broker checks that pinned note, the roster, the custody screens and the budgets, then writes one
journal note in its journal scope and the delivery notes, parts 1..n, in the receiver's delivery
scope: the text is cut into parts of at most the per-part cap of its kind, and the parts joined
in order give it back. The broker stamps each part with an id of its own, the actor, the thread
and the request's order. A mark is delivered into its sender's own scope, and `new` answers the
note IDs of a reader's deliveries after the furthest one they marked, in broker order.

Every notes.create carries a call key made from the request alone, so a replay of the same frame
lands nothing twice. Each one waits for its own release on the control descriptor, and so does a
served `new`. A call the door leaves unanswered makes the outcome unknown.
"""

import contextlib
import fcntl
import hashlib
import json
import os
import signal
import stat
import subprocess
import sys
import time


FRAME = {'vault', 'place', 'room', 'lead', 'phase', 'source', 'revision', 'settings', 'input'}
REQUESTS = ('delegate', 'reply', 'cancel', 'mark')
INPUT = {'id', 'kind', 'to', 'thread', 're', 'title', 'text', 'part', 'parts'}
LIMITS = ('title_chars', 'task_chars', 'message_chars', 'cancel_chars', 'max_parts',
          'writes_per_min', 'tasks_per_day', 'messages_per_day', 'pending_per_receiver')
# The lead kit's own names (packs/pack-talk/src/lead_defaults.rs) come first. A frame may still
# spell two budgets the older way, and that spelling is read only when the first is absent. A
# budget the settings name neither way is no limit.
ALIASES = {'max_parts': 'parts', 'writes_per_min': 'writes_per_minute'}
PART_CAP = {'delegate': 'task_chars', 'reply': 'message_chars', 'cancel': 'cancel_chars',
            'mark': 'message_chars'}
DAILY = {'delegate': 'tasks_per_day', 'reply': 'messages_per_day'}
SOURCE, JOURNAL, DELIVERY = 'bus-in', 'bus-journal', 'bus-delivery'
MINUTE_MS, DAY_MS = 60_000, 86_400_000
DOOR_SECONDS = 20
LINE_BYTES = 1 << 16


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


def readable(text):
    """The JSON object a text holds, or None."""
    try:
        value = decode(text)
    except (ValueError, Outcome, RecursionError):
        return None
    return value if isinstance(value, dict) else None


def digest(*fields):
    return hashlib.sha256(encode(list(fields)).encode()).hexdigest()


def scope_of(value):
    """A scope: a place, as a call's --place takes it, and a room, both kept as they were given."""
    require(isinstance(value, dict) and isinstance(value['place'], dict) and 'room' in value)
    return {'place': value['place'], 'room': value['room']}


def load_profile():
    path = os.environ['ONEIRON_KIT_PROFILE']
    require(os.path.isabs(path), 'invalid-launch')
    try:
        # Never wait on a FIFO that stands where the profile should be.
        handle = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_CLOEXEC)
        with os.fdopen(handle, 'rb') as file:
            require(stat.S_ISREG(os.fstat(file.fileno()).st_mode), 'invalid-launch')
            data = file.read()
    except OSError:
        raise Outcome('refused', 'invalid-launch') from None
    profile = decode(data)
    check_profile(profile)
    return profile


def check_profile(profile):
    require(isinstance(profile, dict))
    broker, roster = profile['broker'], profile['roster']
    require(isinstance(broker, str) and broker and isinstance(profile['seat'], str))
    require(isinstance(profile['revision'], str))
    # The broker is no member of the roster, and an assistant has no assistants of its own.
    require(isinstance(roster, dict) and broker not in roster)
    for entry in roster.values():
        require(isinstance(entry, dict) and entry['role'] in ('lead', 'assistant'))
        helpers = entry['assistants']
        require(isinstance(helpers, list) and all(isinstance(person, str) for person in helpers))
        require(entry['role'] == 'lead' or helpers == [])
        scope_of(entry['inbox'])
        scope_of(entry['delivery'])
    scope_of(profile['journal'])
    for name in ('deny', 'line_prefix'):
        entries = profile[name]
        require(isinstance(entries, list) and all(isinstance(s, str) and s for s in entries))


def limits_of(settings):
    """Each budget's number, or None for one the settings do not name: no limit."""
    require(isinstance(settings, dict))
    bus = settings.get('bus', {})
    require(isinstance(bus, dict))
    limits = {}
    for name in LIMITS:
        key = ALIASES[name] if name in ALIASES and name not in bus else name
        limits[name] = None
        if key in bus:
            require(type(bus[key]) is int and bus[key] >= 0)
            limits[name] = bus[key]
    return limits


def within(count, limit):
    return limit is None or count <= limit


def check_input(data, op, lead):
    require(isinstance(data, dict) and data.keys() <= INPUT and data['kind'] == op)
    require(isinstance(data['id'], str) and data['id'] and isinstance(data['to'], str))
    require(isinstance(data['text'], str))
    require(data.get('title') is None or isinstance(data['title'], str))
    # The sender hands in one whole text; the broker cuts it into delivery parts.
    require(type(data['part']) is int and type(data['parts']) is int)
    require(data['part'] == data['parts'] == 1)
    if op == 'delegate':
        # A delegation opens a thread: the broker names it, and it answers nothing.
        require(data.get('re') is None and data.get('thread') is None)
    else:
        require(isinstance(data['re'], str) and data['re'])
        require(data.get('thread') is None or isinstance(data['thread'], str))
    if op == 'mark':
        require(data['to'] == lead and data['text'] == '')


def screen(profile, title, text):
    # A denied entry anywhere in the title or in the whole text, before it is cut into parts, so
    # none hides across a cut. A custody prefix where a line starts: at the start of the text and
    # just after each line feed.
    denied = any(word in title or word in text for word in profile['deny'])
    prefixes = tuple(profile['line_prefix'])
    custody = any(line.startswith(prefixes) for line in text.split('\n'))
    require(not denied and not custody, 'screened')


def split(text, cap, most):
    """The text in parts 1..n of at most `cap` characters each, n at most `most`; whole without a cap."""
    if cap:
        count = max(1, -(-len(text) // cap))
    else:
        count = 0 if text and cap is not None else 1
    require(count >= 1 and within(count, most), 'over-limit')
    return [text[at * cap:(at + 1) * cap] for at in range(count)] if cap else [text]


class Door:
    """Calls through the linked program, proved by the launch's key, answered to its seat alone."""

    def __init__(self, seat):
        program = os.environ['ONEIRON_PROGRAM']
        require(os.path.isabs(program), 'invalid-launch')
        self.command = [program, '--as', os.environ['ONEIRON_AS'], 'call']
        self.env = {'ONEIRON_DOOR': os.environ['ONEIRON_DOOR']}
        self.seat = seat

    def call(self, place, verb, args=None, key=None):
        command = [*self.command, verb, '--place', encode(place), '--args-stdin']
        if key is not None:
            command += ['--call', key]
        reply = readable(self.answer(command, encode(args).encode()))
        if reply is None:
            # No answer that reads: the call may or may not have landed.
            raise Outcome('unknown', 'door-unanswered')
        if 'answer' not in reply:
            raise Outcome('refused', 'not-authorized')
        if reply['answer'] == 'held':
            raise Outcome('waiting', 'held')
        receipt = reply['receipt']
        require(reply['answer'] == 'done' and receipt['verb'] == verb, 'not-authorized')
        require(same(receipt['place'], place), 'not-authorized')
        actor = receipt['actor']
        require(actor['kind'] == 'Person' and actor['id'] == self.seat, 'not-authorized')
        return reply['output']

    def answer(self, command, data):
        try:
            process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                       stderr=subprocess.DEVNULL, env=self.env,
                                       start_new_session=True)
        except OSError:
            raise Outcome('refused', 'invalid-launch') from None
        try:
            stdout, _ = process.communicate(data, timeout=DOOR_SECONDS)
        except subprocess.TimeoutExpired:
            with contextlib.suppress(OSError):
                os.killpg(process.pid, signal.SIGKILL)
            process.communicate()
            return b''
        return stdout


class Control:
    """The launcher's duplex descriptor: `go <source>` goes out, and one line comes back."""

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

    def release(self):
        """True only when the line back is the frame's revision as JSON: never on `stop`."""
        try:
            data = self.line
            while data:
                data = data[os.write(self.fd, data):]
            answer = bytearray()
            while not answer.endswith(b'\n') and len(answer) < LINE_BYTES:
                byte = os.read(self.fd, 1)
                if not byte:
                    break
                answer += byte
        except OSError:
            return False
        if not answer.endswith(b'\n') or answer == b'stop\n':
            return False
        try:
            return same(decode(bytes(answer[:-1])), self.revision)
        except (ValueError, Outcome, RecursionError):
            return False


class Writer:
    """Each outward write asks for its own release first; a stop after a write leaves the rest
    waiting."""

    def __init__(self, door, control):
        self.door = door
        self.control = control
        self.count = 0

    def create(self, scope, tag, body, key):
        if not self.control.release():
            raise Outcome('waiting' if self.count else 'refused', 'not-released')
        made = self.door.call(scope['place'], 'notes.create', {
            'kind': 'observation', 'title': tag, 'tags': [tag], 'about': [], 'text': encode(body),
            'overrides': {'extraction': 'disabled'}, 'source': 'Generated', 'written_from': [],
            'origin': None,
        }, key)
        self.count += 1
        return made['note']


@contextlib.contextmanager
def serialized():
    """One request at a time at this seat, from reading the journal to the last write."""
    try:
        handle = os.open(os.environ['ONEIRON_AS'], os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
    except OSError:
        raise Outcome('refused', 'invalid-launch') from None
    try:
        fcntl.flock(handle, fcntl.LOCK_EX)
        yield
    finally:
        os.close(handle)


def delivery(body):
    """Whether a body has the shape the broker delivers in."""
    if not all(key in body for key in ('id', 'actor', 'to', 'thread', 'kind', 're', 'order',
                                       'title', 'text', 'part', 'parts')):
        return False
    texts = all(isinstance(body[key], str) for key in ('id', 'actor', 'to', 'thread', 'text'))
    numbers = all(type(body[key]) is int for key in ('order', 'part', 'parts'))
    return texts and numbers and body['kind'] in REQUESTS and (body['re'] is None
                                                               or isinstance(body['re'], str))


class Notes:
    """The notes a run reads through the door, each at exactly the place of its scope."""

    def __init__(self, door, profile):
        self.door = door
        self.profile = profile
        self.broker = profile['broker']
        self.delivered = {}

    def pinned(self, scope, note_id, pin, tag, writer):
        """The text of one note as its writer left it, at this pin."""
        view = self.door.call(scope['place'], 'notes.brief.view', {'note': note_id})
        note = view['note']
        require(note['note'] == note_id and note['kind'] == 'observation', 'not-authorized')
        require(note['title'] == tag and note['tags'] == [tag], 'not-authorized')
        require(note['writer'] == note['editor'] == writer, 'not-authorized')
        require(same(note['pin'], pin), 'not-authorized')
        self.exact(scope, note)
        return view['text']

    def exact(self, scope, note):
        # A call at a place also shows the notes of the places inside it.
        row = self.door.call(scope['place'], 'memory.read_row', note['key'])['row']
        require(same(row['place'], scope['place']), 'not-authorized')

    def written(self, scope, tag):
        """The broker's own notes of this tag at the scope, as (body, note)."""
        notes = self.door.call(scope['place'], 'notes.list', {'kind': 'observation', 'tag': tag})
        found = []
        for note in notes:
            if note['writer'] != self.broker or note['editor'] != self.broker:
                continue
            if note['tags'] != [tag]:
                continue
            body = readable(self.door.call(scope['place'], 'notes.brief.view',
                                           {'note': note['note']})['text'])
            if body is not None:
                found.append((body, note))
        return found

    def deliveries(self, person):
        """The scope and everything delivered into this person's delivery scope, in broker order."""
        if person not in self.delivered:
            scope = scope_of(self.profile['roster'][person]['delivery'])
            found = [(body, note) for body, note in self.written(scope, DELIVERY) if delivery(body)]
            found.sort(key=lambda item: (item[0]['order'], item[0]['part']))
            self.delivered[person] = scope, found
        return self.delivered[person]


def unread(found, person):
    """The deliveries to `person` after the furthest delivery they marked, in broker order."""
    received = [(b, n) for b, n in found if b['kind'] != 'mark' and b['to'] == person != b['actor']]
    at = {body['id']: (body['order'], body['part']) for body, _ in received}
    marked = [b['re'] for b, _ in found if b['kind'] == 'mark' and b['actor'] == b['to'] == person]
    cursor = max((at[re] for re in marked if re in at), default=(0, 0))
    return [(body, note) for body, note in received if (body['order'], body['part']) > cursor]


def check_vault(door, frame):
    vault = door.call(frame['place'], 'vault.read')['vault']
    require(same(vault, frame['vault']), 'not-authorized')


def referenced(notes, lead, data):
    """The delivery a reply, cancel or mark names.

    A reply is between the two people of the delivery it answers, either way; a cancel comes from
    the actor of what it cancels; a mark from the one it was delivered to. A reply or a cancel
    names part 1 of a delivery, a mark its last part.
    """
    op, to = data['kind'], data['to']
    if op == 'mark':
        searches = [(lead, None)]
    elif op == 'reply':
        searches = [(lead, to), (to, lead)]
    else:
        searches = [(to, lead)]
    for owner, actor in searches:
        scope, found = notes.deliveries(owner)
        for body, note in found:
            if body['id'] != data['re'] or body['kind'] == 'mark' or body['to'] != owner:
                continue
            if actor is not None and body['actor'] != actor:
                continue
            last = body['part'] == body['parts']
            require(last if op == 'mark' else body['part'] == 1, 'not-authorized')
            notes.exact(scope, note)
            return body
    raise Outcome('refused', 'not-authorized')


def check_budgets(notes, journal, lead, data, limits):
    now = time.time_ns() // 1_000_000
    ages = [(body.get('kind'), now - note['written'])
            for body, note in journal if body.get('actor') == lead]
    # The minute's writes are the sender's whole pool, whatever the place; the day's go by kind.
    written = sum(age < MINUTE_MS for _, age in ages)
    require(within(written + 1, limits['writes_per_min']), 'over-limit')
    daily = DAILY.get(data['kind'])
    if daily:
        sent = sum(kind == data['kind'] and age < DAY_MS for kind, age in ages)
        require(within(sent + 1, limits[daily]), 'over-limit')
    # A receiver's unread deliveries bound what more work or words may reach them. A cancel takes
    # work back, so a full queue never keeps a lead from withdrawing a task.
    if data['kind'] in ('delegate', 'reply'):
        _, found = notes.deliveries(data['to'])
        pending = {body['order'] for body, _ in unread(found, data['to'])}
        require(within(len(pending) + 1, limits['pending_per_receiver']), 'over-limit')


def request(op, frame, profile, door, writer):
    lead, data = frame['lead'], frame['input']
    roster = profile['roster']
    sender = roster[lead]
    require(frame['phase'] == 'request' and profile['seat'] == profile['broker'])
    require(same(scope_of(frame), scope_of(sender['inbox'])))
    limits = limits_of(frame['settings'])
    check_input(data, op, lead)
    receiver = roster[data['to']]
    if op == 'delegate':
        require(sender['role'] == 'lead' and data['to'] in sender['assistants'], 'not-authorized')
        require(receiver['role'] == 'assistant', 'not-authorized')
    title = data.get('title') or ''
    require(within(len(title), limits['title_chars']), 'over-limit')
    screen(profile, title, data['text'])
    parts = split(data['text'], limits[PART_CAP[op]], limits['max_parts'])
    check_vault(door, frame)
    notes = Notes(door, profile)
    source = notes.pinned(sender['inbox'], frame['source'], frame['revision'], SOURCE, lead)
    require(same(readable(source), data), 'not-authorized')
    with serialized():
        thread = None if op == 'delegate' else referenced(notes, lead, data)['thread']
        require(data.get('thread') in (None, thread), 'not-authorized')
        journal = notes.written(scope_of(profile['journal']), JOURNAL)
        event = digest('bus-event', frame['vault'], profile['broker'], lead, data['id'])
        ids = [digest('bus-delivery', event, part) for part in range(1, len(parts) + 1)]
        record = {
            'event': event, 'id': data['id'], 'actor': lead, 'kind': op, 'to': data['to'],
            're': data.get('re'), 'thread': thread or event, 'parts': len(parts), 'deliveries': ids,
            'destination': scope_of(receiver['delivery']), 'source': frame['source'],
            'revision': frame['revision'],
        }
        kept = next((body for body, _ in journal if body.get('event') == event), None)
        if kept is None:
            check_budgets(notes, journal, lead, data, limits)
            orders = [body['order'] for body, _ in journal if type(body.get('order')) is int]
            kept = dict(record, order=max(orders, default=0) + 1, profile=profile['revision'])
        else:
            # The same request again, never another one under an id already used.
            require(same({key: kept.get(key) for key in record}, record), 'not-authorized')
        return send(writer, profile, kept, data.get('title'), parts)


def send(writer, profile, kept, title, parts):
    event = kept['event']
    writer.create(scope_of(profile['journal']), JOURNAL, kept, f'bus-journal:{event}')
    refs = []
    for part, (identity, text) in enumerate(zip(kept['deliveries'], parts), 1):
        body = {
            'id': identity, 'actor': kept['actor'], 'to': kept['to'], 'thread': kept['thread'],
            'kind': kept['kind'], 're': kept['re'], 'order': kept['order'], 'title': title,
            'text': text, 'part': part, 'parts': kept['parts'],
        }
        key = f'bus-delivery:{event}:{part}'
        refs.append(writer.create(kept['destination'], DELIVERY, body, key))
    return refs


def new(frame, profile, door, control):
    lead = frame['lead']
    scope = scope_of(profile['roster'][lead]['delivery'])
    require(frame['phase'] == 'read' and profile['seat'] == lead)
    require(same(scope_of(frame), scope) and frame['input'] in ({}, None))
    check_vault(door, frame)
    notes = Notes(door, profile)
    text = notes.pinned(scope, frame['source'], frame['revision'], DELIVERY, profile['broker'])
    body = readable(text)
    require(body is not None and delivery(body) and body['to'] == lead, 'not-authorized')
    _, found = notes.deliveries(lead)
    refs = [note['note'] for _, note in unread(found, lead)]
    # A served read is released as a write is: by the source's revision, just before it goes out.
    require(control.release(), 'not-released')
    return refs


def run(op):
    require(op == 'new' or op in REQUESTS)
    frame = decode(sys.stdin.buffer.read())
    require(isinstance(frame, dict) and frame.keys() == FRAME)
    source = frame['source']
    # The source goes out as it is, on a line of its own.
    require(isinstance(source, str) and source and source.isprintable())
    profile = load_profile()
    require(isinstance(frame['lead'], str) and frame['lead'] in profile['roster'])
    door = Door(profile['seat'])
    control = Control(frame)
    if op == 'new':
        return new(frame, profile, door, control)
    return request(op, frame, profile, door, Writer(door, control))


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
    answer = json.dumps({'state': state, 'reason': reason, 'refs': refs}, separators=(',', ':'))
    sys.stdout.write(answer + '\n')
    sys.stdout.flush()
    return 0


if __name__ == '__main__':
    sys.exit(main())
