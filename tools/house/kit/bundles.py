"""A helper's private work bundle, laid out before it runs, and its verified return, once.

`python3 -I tools/house/kit/bundles.py OP` reads one frame on stdin, {vault, place, room, lead,
phase, source, revision, settings, input}, and prints one JSON object {state, refs, reason}. The
exit code is 1 only when the outcome is unknown. Both OPs run in the lead's own seat: ONEIRON_AS is
the lead's key, never the Owner's. The launch's four names are all that is read of the environment.

`stage` (phase `before`) runs when the lead has authorised the job and before its worker starts.
`source` is the job's ticket, `revision` the revision its plan froze, and `input` is {brief, files,
roots, models}: the brief's name, the artifact {file, version} behind each input the ticket pins,
the writable roots asked for and the models to copy. One fresh folder goes into the home's mirror,
under the first folder of the pinned names, whole or not at all:

    the pinned names   the brief and the attachments, read-only: the very bytes each pin names
    out/               what a build makes beside its RESULT
    CLIMB-HANDOFF/     a build's handoff with its evidence, when it has one
    roots/NAME         a link to a writable root: a build's alone, approved for its role
    models             a link to the model store, which this launch itself cannot write
    model-copies/      scratch: the models asked for, copied with their holes kept, to be read
    WHERE.json         what the folder holds, from where, and for which ticket

The home runs a worker under an account of its own and hands that account nothing: neither the
owner nor the group of a file is ever changed. So the bits for others are all a worker has in a
bundle: it enters and reads every folder, reads every file, and writes `out` and CLIMB-HANDOFF
alone. What it leaves there must be open to others in turn: a return that meets a file it may not
read is refused. The mirror's own mode says who gets as far as the bundle, and a root and the store
keep theirs. The home's unit on Linux (hosts/job-unit) shows its worker less than that: its walls
hide the mirror but for the entry and the pinned names, each bound read-only, whatever the rest
allows.

`collect` (phase `after`, or a later `tick`) runs when the job's report stands. `source` is the
report, `revision` its result handle and `input` {}. The report is looked for on every page of
`gpu.report.page`. Only a Done order whose last attempt exited 0 and whose COMPLETE marker names
this ticket, product, digest and model is a return. Every other end is kept beside the report as a
WHERE that gives its reason, is answered `refused`, and is never acknowledged.

A return goes to the lead's private artifact place as fresh files named REPORT/NAME, never as a
link and never from scratch:

- a build: RESULT, the files of `out` and CLIMB-HANDOFF (a file, or a folder with its evidence).
  A handoff that proposes a GPU job is carried like any file: nothing here places an order.
- ideas: IDEAS as handed in; WHERE lists the ranks with each first test and cost.
- a review by astra: MUST-FIX, the findings that show their evidence and no other. With none to
  show it says why, and says `none` only when the verdict and the findings both do. Each NICE and
  SKIP goes once into the room's one LATER. The whole review stays the order's own output.
- a review by fable: REVIEW as handed in; WHERE says whether it holds its three sections.

WHERE names the source, every file with its pin, what was left out and why, and the checks. Its
first version is the plan, written before the first file; the next is the outcome, written after
the last. A run that stopped midway is taken up from what stands, and changed content is refused.
Only then is the report acknowledged, once, and only when the home has recorded its intake; until
then the answer is `waiting`. No turn or note is written, so nothing here wakes the lead.
"""

import contextlib
import errno
import fcntl
import hashlib
import json
import os
import re
import secrets
import shutil
import socket
import stat
import subprocess
import sys


FRAME = {'vault', 'place', 'room', 'lead', 'phase', 'source', 'revision', 'settings', 'input'}
LAUNCH = ('ONEIRON_PROGRAM', 'ONEIRON_DOOR', 'ONEIRON_AS', 'ONEIRON_KIT_PROFILE')
SCOPE = ('vault', 'place', 'room', 'lead')
AXES = ('facet', 'relationship', 'project')
PHASES = {'stage': ('before',), 'collect': ('after', 'tick')}
IDENTIFIER = re.compile('01[0-9a-f]{64}')
# The vault's words for a call out of the seat's reach; it refuses the rest for reasons of its own.
UNREACHED = ('grant.', 'scope.', 'people.', 'gpu.invalid_binding', 'gpu.report_denied',
             'gpu.result_denied')

# What a job is, by the helper that does it and the file it hands in.
KINDS = {('astra', 'RESULT'): 'build', ('astra', 'IDEAS'): 'ideas',
         ('astra', 'REVIEW'): 'review', ('fable', 'REVIEW'): 'fable'}
PRODUCTS = {'RESULT': 'Result', 'IDEAS': 'Ideas', 'REVIEW': 'Review'}
MARKER = 'COMPLETE'
MARKER_FIELDS = {'ticket', 'product', 'digest', 'reported_model'}
HANDOFF = 'CLIMB-HANDOFF'
MANIFEST = 'WHERE.json'
# The bundle's own names: no pinned input stands at one of them.
OWN_NAMES = ('out', 'roots', 'models', 'model-copies', MANIFEST, HANDOFF)
# What is left out by rule: it is listed, and it is no reason to look closer.
BY_RULE = ('link-of-the-bundle', 'scratch', 'kept-by-its-order')
# The modes of a bundle, whose worker is neither its owner nor in its group. A folder the worker
# writes is sticky: no third account takes away what stands in it.
READ_ONLY = 0o444
ENTERED = 0o755
WRITTEN = 0o1777

PAGE = 16
FILES_PAGE = 256
CHUNK = 1 << 20
FILE_BYTES = 16 << 20
TOTAL_BYTES = 64 << 20
ENTRIES = 1_000
NAME_BYTES = 400
FOLDER = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
FILE = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC


class Outcome(Exception):
    """A run that ends short of done. Its reason is a fixed word that quotes nothing given."""

    def __init__(self, state, reason, refs=()):
        super().__init__(reason)
        self.state = state
        self.reason = reason
        self.refs = list(refs)


class Unfit(Exception):
    """A job's end that is no return, in one fixed word: kept beside the report, never acked."""


def require(ok, reason='invalid-request'):
    if not ok:
        raise Outcome('refused', reason)


def fit(ok, why):
    if not ok:
        raise Unfit(why)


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


def identifier(value):
    return isinstance(value, str) and IDENTIFIER.fullmatch(value) is not None


def digest(data):
    return hashlib.sha256(data).hexdigest()


def bound(*fields):
    """One digest over the fields, each behind its own length: no two lists of them read alike."""
    whole = hashlib.sha256()
    for field in fields:
        data = encode(field).encode()
        whole.update(len(data).to_bytes(8, 'big') + data)
    return whole.hexdigest()


def hash_text(value):
    """A vault hash, 32 numbers in the door's JSON, as text."""
    require(isinstance(value, list) and len(value) == 32, 'door-refused')
    return bytes(value).hex()


def parts_of(name):
    """The folders and the file of a relative name; no root, no step up, no odd character."""
    require(isinstance(name, str) and name.isprintable() and len(name.encode()) <= NAME_BYTES,
            'unsafe-name')
    parts = name.split('/')
    require(all(part not in ('', '.', '..') for part in parts), 'unsafe-name')
    return parts


def inside(place, outer):
    """Whether a place is the other one or lies in it: who reaches the outer one reaches both."""
    return same(place['world'], outer['world']) and all(
        outer[axis] == 'Whole' or same(place[axis], outer[axis]) for axis in AXES)


def real_folder(path):
    """An absolute folder with no link on the way to it."""
    require(isinstance(path, str) and os.path.isabs(path), 'invalid-launch')
    require(os.path.realpath(path) == path and os.path.isdir(path), 'invalid-launch')
    return path


def apart(path, others):
    """Whether neither folder holds the other."""
    return all(os.path.commonpath([path, other]) not in (path, other) for other in others)


# --------------------------------------------------------------------------------------- the launch


def load_profile():
    path = os.environ['ONEIRON_KIT_PROFILE']
    require(os.path.isabs(path), 'invalid-launch')
    try:
        # Never wait on a FIFO that stands where the profile should be.
        handle = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_CLOEXEC)
        with os.fdopen(handle, 'rb') as file:
            mode = os.fstat(file.fileno()).st_mode
            require(stat.S_ISREG(mode) and not mode & 0o022, 'invalid-launch')
            profile = readable(file.read())
    except OSError:
        raise Outcome('refused', 'invalid-launch') from None
    require(profile is not None, 'invalid-launch')
    source, helpers = profile.get('source'), profile.get('helpers')
    require(isinstance(source, dict) and set(SCOPE) <= set(source), 'invalid-launch')
    require(isinstance(helpers, dict) and set(helpers.values()) <= {'astra', 'fable'},
            'invalid-launch')
    # A place the room's people reach is not private, whatever it is called.
    require(not inside(profile['artifacts'], source['place']), 'invalid-launch')
    folders = [real_folder(profile['bundles'])]
    # Nobody but the mirror's own account lays anything into it.
    require(not os.stat(folders[0]).st_mode & 0o022, 'invalid-launch')
    if profile.get('models') is not None:
        folders.append(real_folder(profile['models']))
        require(apart(folders[1], folders[:1]), 'invalid-launch')
    for root in profile.get('roots', {}).values():
        require(apart(real_folder(root['path']), folders), 'invalid-launch')
        require(isinstance(root['roles'], list), 'invalid-launch')
    return profile


def check_frame(op, frame, profile):
    require(isinstance(frame, dict) and frame.keys() == FRAME)
    require(frame['phase'] in PHASES[op] and isinstance(frame['place'], dict))
    require(all(identifier(frame[key])
                for key in ('vault', 'room', 'lead', 'source', 'revision')))
    require(isinstance(frame['settings'], dict) and isinstance(frame['input'], dict))
    # The frame's scope is the one the profile binds, exactly.
    require(all(same(frame[key], profile['source'][key]) for key in SCOPE), 'not-authorized')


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


# ----------------------------------------------------------------------------------------- the door


def varint(number):
    data = bytearray()
    while number > 0x7f:
        data.append(number & 0x7f | 0x80)
        number >>= 7
    return bytes(data + bytes([number]))


class Door:
    """The lead's own seat: every call goes through the linked program, answered to the lead."""

    wrote = False

    def __init__(self, frame):
        self.program = os.environ['ONEIRON_PROGRAM']
        require(os.path.isabs(self.program), 'invalid-launch')
        self.socket = os.environ['ONEIRON_DOOR']
        self.seat = ['--as', os.environ['ONEIRON_AS']]
        self.frame = frame
        status = readable(self.run(['status'])[1])
        if status is None:
            raise Outcome('unknown', 'door-unanswered')
        require(status.get('vault') == frame['vault'], 'not-authorized')
        require(status.get('first_person') != frame['lead'], 'not-authorized')
        rooms = self.call(frame['place'], 'scope.read_rooms', None)
        require(any(room['room'] == frame['room'] and same(room['place'], frame['place'])
                    and room['in_now'] is True for room in rooms), 'not-authorized')

    def run(self, command, data=b''):
        # No limit of the kit's own on a call: the launcher that runs the piece bounds its time.
        try:
            done = subprocess.run([self.program, *command], input=data, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, env={'ONEIRON_DOOR': self.socket},
                                  check=False)
        except OSError:
            raise Outcome('unknown', 'door-unavailable') from None
        return done.returncode, done.stdout

    def call(self, place, verb, args, key=None):
        command = [*self.seat, 'call', verb, '--place', encode(place), '--args-stdin']
        if key is not None:
            command += ['--call', key]
            Door.wrote = True
        code, raw = self.run(command, encode(args).encode())
        reply = readable(raw)
        if reply is None:
            # No answer that reads: the call may or may not have landed.
            raise Outcome('unknown', 'door-unanswered')
        if 'answer' not in reply:
            data = reply.get('data')
            word = data.get('word') if isinstance(data, dict) else None
            if not isinstance(word, str) or not word:
                raise Outcome('unknown', 'door-unanswered')
            require(word != 'gate.call_id_reused', 'duplicate')
            require(not word.startswith(UNREACHED), 'not-authorized')
            raise Outcome('refused', 'door-refused')
        if code != 0:
            raise Outcome('unknown', 'door-unanswered')
        if reply['answer'] == 'held':
            raise Outcome('waiting', 'held')
        receipt = reply['receipt']
        require(reply['answer'] == 'done' and receipt['end'] == 'Applied', 'not-authorized')
        require(receipt['verb'] == verb and same(receipt['place'], place), 'not-authorized')
        require(same(receipt['actor'], {'kind': 'Person', 'id': self.frame['lead']}),
                'not-authorized')
        return reply['output']

    def facts(self, method, params):
        """One of the door's own reads, which no `call` reaches, under one fresh proof by the
        lead's key: the door runs the lead's own read verb with it and writes nothing."""
        name = secrets.token_hex(32)
        proof = readable(self.run([*self.seat, 'prove', name])[1])
        if proof is None:
            raise Outcome('unknown', 'door-unanswered')
        params = {'place': self.frame['place'], 'calls': [{'call': name, 'as': proof}], **params}
        request = {'jsonrpc': '2.0', 'id': 1, 'method': method, 'params': params}
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as line:
                line.connect(self.socket)
                line.sendall(encode(request).encode() + b'\n')
                with line.makefile('rb') as answers:
                    reply = readable(answers.readline())
        except OSError:
            raise Outcome('unknown', 'door-unavailable') from None
        if reply is None or not isinstance(reply.get('result'), dict):
            raise Outcome('unknown', 'door-unanswered')
        result = reply['result']
        require(result['status'] != 'denied', 'not-authorized')
        if result['status'] == 'held':
            raise Outcome('waiting', 'held')
        return result


class Shelf:
    """The lead's private artifact place: files found by name, written by this lead alone."""

    def __init__(self, door, profile):
        self.door = door
        self.frame = door.frame
        self.place = profile['artifacts']
        self.files = None

    def key(self, operation, destination):
        """The one name of an effect. It holds no content: other content under it is refused."""
        frame = self.frame
        return 'kit-bundles/' + bound(frame['vault'], self.place, operation, frame['lead'],
                                      frame['source'], frame['revision'], destination)

    def listed(self):
        """Every file of the place by its name, from every page. The seat's lock is held for the
        whole run and only this kit writes these names, so the list holds until the run ends."""
        files, after = {}, None
        while True:
            page = self.door.call(self.place, 'artifacts.list',
                                  {'after': after, 'count': FILES_PAGE})
            for entry in page:
                files.setdefault(entry['name'], []).append(entry['file'])
            if len(page) < FILES_PAGE:
                return files
            after = page[-1]['file']

    def find(self, name):
        """The one file of this name, or None."""
        if self.files is None:
            self.files = self.listed()
        found = self.files.get(name, [])
        require(len(found) <= 1, 'duplicate')
        return found[0] if found else None

    def pin(self, file, version=None):
        """What one version (or the newest one) is, once it is seen to be this lead's own."""
        require(identifier(file))
        artifact = {'table': 'memory.entity', 'key': list(bytes.fromhex(file))}
        versions = self.door.call(self.place, 'artifacts.versions', {'artifact': artifact})
        if version is None:
            versions = [row for row in versions if not row['archived']][-1:]
        else:
            versions = [row for row in versions if same(row['number'], version)]
        require(len(versions) == 1, 'changed')
        row = versions[0]
        require(row['writer'] == self.frame['lead'], 'not-authorized')
        return {'name': row['name'], 'file': file, 'version': row['number'],
                'hash': hash_text(row['hash']), 'bytes': row['bytes']}

    def read(self, pin):
        """The bytes a pin names, whole."""
        require(pin['bytes'] <= FILE_BYTES, 'over-limit')
        artifact = {'table': 'memory.entity', 'key': list(bytes.fromhex(pin['file']))}
        data = bytearray()
        while len(data) < pin['bytes']:
            part = self.door.call(self.place, 'artifacts.read', {
                'artifact': artifact, 'version': pin['version'], 'from': len(data), 'len': CHUNK})
            require(part['bytes'] and hash_text(part['hash']) == pin['hash'], 'changed')
            data += bytes(part['bytes'])
        require(len(data) == pin['bytes'], 'changed')
        return bytes(data)

    def write(self, name, data, media, operation, file=None):
        """One fresh file, or the next version of one, read back before it counts."""
        made = self.door.call(self.place, 'artifacts.upload', {
            'file': file, 'name': name, 'media_type': media, 'bytes': list(data),
            'fork_from': None, 'made_from': None,
        }, self.key(operation, name))
        pin = self.pin(made['file'], made['version'])
        require(pin['name'] == name and self.read(pin) == data, 'changed')
        self.files[name] = [made['file']]
        return pin

    def keep(self, name, data, media):
        """The file of this name: the one that stands, when it holds these bytes, or a new one."""
        file = self.find(name)
        if file is None:
            return self.write(name, data, media, 'artifacts.upload')
        pin = self.pin(file)
        require(self.read(pin) == data, 'changed')
        return pin


# --------------------------------------------------------------------------------------- the ticket


def role_of(ticket):
    """The role the ticket's frozen plan was made for: the first field of its `plan-v1` rule."""
    prefix, _, rule = ticket['rule'].partition(':')
    require(prefix == 'plan-v1', 'unapproved-helper')
    raw = bytes.fromhex(rule)
    size, at = 0, 0
    while True:
        size |= (raw[at] & 0x7f) << (7 * at)
        at += 1
        if raw[at - 1] < 0x80:
            break
    require(0 < size <= len(raw) - at, 'unapproved-helper')
    return raw[at:at + size].decode()


def job_of(ticket, profile):
    """(kind, role): what the job is, from the ticket's own plan and the launch's list of roles."""
    role = role_of(ticket)
    kind = KINDS.get((profile['helpers'].get(role), ticket['deliverable']))
    require(kind is not None, 'unapproved-helper')
    return kind, role


def check_target(ticket, frame):
    target = ticket['target']
    require(same(target['place'], frame['place']), 'not-authorized')
    require(target['room'] == frame['room'] and target['lead'] == frame['lead'], 'not-authorized')


def bundle_name(ticket):
    """The one folder all the ticket's inputs lie in, or None when they do not share one."""
    names = [name.split('/') for name, _ in ticket['inputs']]
    tops = {parts[0] for parts in names}
    if len(tops) != 1 or any(len(parts) < 2 for parts in names):
        return None
    return tops.pop()


# -------------------------------------------------------------------------------------------- stage


def plain(value):
    """A setting's value without its type: {"Map": {...}} and {"Int": 3} are {...} and 3."""
    if isinstance(value, dict) and len(value) == 1 and next(iter(value)) in ('Map', 'Int'):
        return next(iter(value.values()))
    return value


def fable_budget(settings):
    """The most bytes a fable reads, or None: a budget the settings do not name is no limit."""
    helpers = plain(plain(settings).get('helpers', {}))
    require(isinstance(helpers, dict))
    if 'fable_kib' not in helpers:
        return None
    kib = plain(helpers['fable_kib'])
    require(type(kib) is int and kib > 0)
    return kib << 10


def attachments(shelf, ticket, asked):
    """Every input the ticket pins, from the fixed version of a file that is the lead's own."""
    pins = dict(ticket['inputs'])
    require(isinstance(asked, dict) and asked.keys() == pins.keys(), 'unapproved-input')
    files, contents = [], {}
    for name, pinned in ticket['inputs']:
        require(isinstance(asked[name], dict) and asked[name].keys() == {'file', 'version'})
        require(type(asked[name]['version']) is int, 'unapproved-input')
        pin = shelf.pin(asked[name]['file'], asked[name]['version'])
        require(pin['hash'] == hash_text(pinned), 'pin-mismatch')
        contents[name] = shelf.read(pin)
        files.append({**pin, 'name': name, 'sha256': digest(contents[name])})
    return files, contents


def writable_roots(asked, profile, kind, role):
    """The roots this job may write: a build's alone, each one approved for the job's own role."""
    require(isinstance(asked, list) and all(isinstance(name, str) for name in asked))
    require(len(set(asked)) == len(asked))
    roots = []
    for name in sorted(asked):
        root = profile.get('roots', {}).get(name)
        require(kind == 'build' and root is not None and role in root['roles'], 'unapproved-root')
        require(len(parts_of(name)) == 1, 'unsafe-name')
        roots.append({'name': name, 'path': root['path']})
    return roots


def asked_models(asked, profile):
    """The model store, once this launch is seen not to be able to write it, and the models to
    copy out of it."""
    require(isinstance(asked, list) and len(set(asked)) == len(asked))
    store = profile.get('models')
    if store is None:
        require(not asked, 'unapproved-model')
        return None, []
    require(not os.access(store, os.W_OK), 'store-writable')
    models = []
    for name in sorted(asked):
        path = os.path.join(store, *parts_of(name))
        info = os.lstat(path) if os.path.realpath(path) == path else None
        require(info is not None and stat.S_ISREG(info.st_mode), 'unapproved-model')
        require(not os.access(path, os.W_OK), 'store-writable')
        models.append({'name': name, 'bytes': info.st_size})
    return store, models


def copy_sparse(path, copy):
    """A model with its holes kept: only the stretches that hold data are read and written."""
    with open(os.open(path, FILE), 'rb') as source, open(copy, 'xb') as target:
        before = os.fstat(source.fileno())
        os.ftruncate(target.fileno(), before.st_size)
        at = 0
        while at < before.st_size:
            try:
                at = os.lseek(source.fileno(), at, os.SEEK_DATA)
            except OSError as error:
                if error.errno != errno.ENXIO:
                    raise
                # No data after this point: the rest is one hole.
                break
            end = os.lseek(source.fileno(), at, os.SEEK_HOLE)
            while at < end:
                data = os.pread(source.fileno(), min(end - at, CHUNK), at)
                require(data, 'changed')
                at += os.pwrite(target.fileno(), data, at)
        os.fchmod(target.fileno(), READ_ONLY)
        os.fsync(target.fileno())
        require(settled(before) == settled(os.fstat(source.fileno())), 'changed')


def settled(info):
    """What tells a file apart from the same file after a write to it."""
    return info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns


def sync_folder(path):
    handle = os.open(path, FOLDER)
    try:
        os.fsync(handle)
    finally:
        os.close(handle)


def lay(folder, plan, contents):
    """The whole bundle at a name of its own, durable before it takes the name its worker reads. It
    is laid closed to every other account, and opened from the inside out once it is whole."""
    written = [os.path.join(folder, name) for name in ('out', HANDOFF)]
    os.mkdir(folder, 0o700)
    for name, data in contents.items():
        path = os.path.join(folder, *name.split('/')[1:])
        os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
        with open(path, 'xb') as file:
            file.write(data)
            os.fchmod(file.fileno(), READ_ONLY)
            file.flush()
            os.fsync(file.fileno())
    if plan['kind'] == 'build':
        for path in written:
            os.mkdir(path, 0o700)
    if plan['roots']:
        os.mkdir(os.path.join(folder, 'roots'), 0o700)
    for root in plan['roots']:
        os.symlink(root['path'], os.path.join(folder, 'roots', root['name']))
    if plan['models'] is not None:
        os.symlink(plan['models'], os.path.join(folder, 'models'))
    os.mkdir(os.path.join(folder, 'model-copies'), 0o700)
    for model in plan['model_copies']:
        path = os.path.join(folder, 'model-copies', *model['name'].split('/'))
        os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
        copy_sparse(os.path.join(plan['models'], *model['name'].split('/')), path)
    for path, _, _ in os.walk(folder, topdown=False):
        # Set here and not where it is made: this run's umask takes the bits for others.
        os.chmod(path, WRITTEN if path in written else ENTERED)
        sync_folder(path)


def stands(folder, contents):
    """Whether the folder still holds exactly the bytes that were laid into it."""
    try:
        for name, data in contents.items():
            path = os.path.join(folder, *name.split('/')[1:])
            with open(os.open(path, FILE), 'rb') as file:
                if file.read(len(data) + 1) != data:
                    return False
    except OSError:
        return False
    return True


def check_unstarted(door, ticket):
    """A bundle is laid before the worker runs: not once it was launched, or its order is over."""
    place = door.frame['place']
    order = door.call(place, 'gpu.order.for_ticket', ticket['ticket'])['order']
    if order is not None:
        placed = door.call(place, 'gpu.order.bound', {'order': order})['order']
        state = placed['state']['state']
        require(not placed['attempts'], 'already-started')
        require(isinstance(state, dict) and 'GivenUp' not in state, 'order-over')


def stage(door, shelf, profile):
    frame, asked = door.frame, door.frame['input']
    require(asked.keys() == {'brief', 'files', 'roots', 'models'})
    # The ticket as the vault froze it: an authorisation is read, never made here.
    fact = door.facts('detached_facts', {'args': {
        'ticket': frame['source'], 'lead': frame['lead'], 'role': None, 'difficulty': None,
        'need': None, 'max_ms': None, 'existing_only': True}})
    require(fact['status'] != 'none', 'no-such-ticket')
    if fact['status'] != 'existing':
        raise Outcome('unknown', 'door-unanswered')
    ticket = fact['ticket']
    check_target(ticket, frame)
    require(ticket['ticket'] == frame['source'] and ticket['revision'] == frame['revision'],
            'changed')
    kind, role = job_of(ticket, profile)
    top = bundle_name(ticket)
    require(top is not None and not top.startswith('.'), 'unsafe-name')
    for name, _ in ticket['inputs']:
        require(parts_of(name)[1] not in OWN_NAMES, 'unsafe-name')
    require(ticket['entry'].split('/')[0] != top, 'unsafe-name')
    require(asked['brief'] in dict(ticket['inputs']), 'unapproved-input')
    files, contents = attachments(shelf, ticket, asked['files'])
    if kind == 'fable':
        most = fable_budget(frame['settings'])
        require(most is None or sum(map(len, contents.values())) <= most, 'over-limit')
    roots = writable_roots(asked['roots'], profile, kind, role)
    store, models = asked_models(asked['models'], profile)
    plan = {
        **{key: frame[key] for key in SCOPE}, 'ticket': ticket['ticket'],
        'revision': ticket['revision'], 'kind': kind, 'role': role, 'model': ticket['model'],
        'deliverable': ticket['deliverable'], 'brief': asked['brief'], 'files': files,
        'roots': roots, 'models': store, 'model_copies': models,
    }
    manifest = (encode(plan) + '\n').encode()
    contents[f'{top}/{MANIFEST}'] = manifest
    folder = os.path.join(profile['bundles'], top)
    if os.path.lexists(folder):
        # The same request again is the bundle that stands; any other folder is never touched.
        require(os.path.realpath(folder) == folder and stands(folder, contents), 'changed')
    else:
        check_unstarted(door, ticket)
        fresh = os.path.join(profile['bundles'], f".{ticket['ticket']}.new")
        if os.path.lexists(fresh):
            # A run that stopped before its bundle took its name left nothing a worker reads.
            shutil.rmtree(fresh)
        try:
            lay(fresh, plan, contents)
            os.rename(fresh, folder)
        except BaseException:
            shutil.rmtree(fresh, ignore_errors=True)
            raise
        sync_folder(profile['bundles'])
    refs = [{'name': MANIFEST, 'ticket': ticket['ticket'], 'sha256': digest(manifest)}]
    refs += [{key: file[key] for key in ('file', 'version', 'hash', 'bytes')} for file in files]
    return 'done', 'ok', refs


# --------------------------------------------------------------------------- what the job handed in


def find_report(door):
    """The lead's report, looked for on every page, and the cursor its page starts after."""
    frame, after, seen = door.frame, None, set()
    while True:
        page = door.call(frame['place'], 'gpu.report.page', {'after': after, 'limit': PAGE})
        for item in page['items']:
            if item['report'] == frame['source']:
                require(item['handle'] == frame['revision'], 'changed')
                return item, after
        after = page['next']
        require(after is not None, 'no-such-report')
        require(encode(after) not in seen, 'door-refused')
        seen.add(encode(after))


def same_model(pinned, reported):
    """The model the ticket froze. A catalogue id may carry its revision behind an `@`: a worker
    that adds one names the same model, and one that names another revision does not."""
    return reported == pinned or ('@' not in pinned and reported.split('@', 1)[0] == pinned)


def output(door, order, n, name, row, limit):
    """One output as the order keeps it, in stretches that never reach past its end."""
    fit(row['bytes'] <= limit, 'over-limit')
    data = bytearray()
    while len(data) < row['bytes']:
        part = door.call(door.frame['place'], 'gpu.output.read', {
            'order': order, 'n': n, 'name': name, 'from': len(data),
            'len': min(row['bytes'] - len(data), CHUNK)})
        require(part['bytes'], 'changed')
        data += bytes(part['bytes'])
    return bytes(data)


def handed_in(door, result, ticket, attempts, checks):
    """The product, once the order, its exit and the worker's own marker all say the same. Each
    check is down as failed until it holds, so an end that is no return shows where it stopped."""
    checks['exit'] = False
    fit(result['state'] != 'Cancelled', 'cancelled')
    fit(attempts, 'never-ran')
    n, attempt = max(attempts, key=lambda pair: pair[0])
    end = attempt['end']
    fit(attempt['phase'] == 'Ended' and end is not None and end['exit'] == 0, 'exit-mismatch')
    fit(end['cause'] in ('gpu.exited', 'gpu.output_mismatch'), 'exit-mismatch')
    checks.update(exit=True, marker=False)
    # The home's own word for a marker, digest or file that is missing or does not match.
    fit(end['cause'] == 'gpu.exited' and result['state'] == 'Done', 'output-mismatch')
    rows = {name: row for at, name, row in result['outputs']
            if at == n and row['declared'] and row['refused'] is None}
    deliverable = ticket['deliverable']
    fit(MARKER in rows, 'marker-missing')
    fit(deliverable in rows, 'product-missing')
    marker = readable(output(door, result['order'], n, MARKER, rows[MARKER], CHUNK))
    fit(marker is not None and marker.keys() == MARKER_FIELDS, 'marker-unreadable')
    fit(isinstance(marker['reported_model'], str), 'marker-unreadable')
    fit(marker['ticket'] == ticket['ticket'], 'marker-mismatch')
    fit(marker['product'] == PRODUCTS[deliverable], 'marker-mismatch')
    checks.update(marker=True, digest=False)
    fit(same(marker['digest'], rows[deliverable]['hash']), 'digest-mismatch')
    checks.update(digest=True, model=False)
    fit(same_model(ticket['model'], marker['reported_model']), 'model-mismatch')
    checks['model'] = True
    data = output(door, result['order'], n, deliverable, rows[deliverable], FILE_BYTES)
    try:
        text = data.decode()
    except UnicodeDecodeError:
        raise Unfit('product-unreadable') from None
    product = {'output': deliverable, 'attempt': n, 'hash': hash_text(rows[deliverable]['hash']),
               'bytes': len(data)}
    return product, marker['reported_model'], data, text


class Sweep:
    """The regular files of a bundle's own folders, read without following a link. What cannot
    come whole stops the return, and the lead may mend it: a file is never dropped in silence."""

    def __init__(self):
        self.files = {}
        self.omitted = []
        self.count = 0
        self.total = 0

    def omit(self, path, why):
        self.omitted.append({'name': os.fsencode(path).decode('utf-8', 'backslashreplace'),
                             'why': why})

    def entry(self, parent, name, path):
        self.count += 1
        require(self.count <= ENTRIES and path.count('/') < 32, 'over-limit')
        info = os.lstat(name, dir_fd=parent)
        if stat.S_ISDIR(info.st_mode):
            folder = os.open(name, FOLDER, dir_fd=parent)
            try:
                for inner in sorted(os.listdir(folder)):
                    self.entry(folder, inner, f'{path}/{inner}')
            finally:
                os.close(folder)
        elif stat.S_ISREG(info.st_mode) and info.st_nlink == 1:
            self.files[path] = self.read(parent, name, path, info)
        else:
            linked = stat.S_ISLNK(info.st_mode) or stat.S_ISREG(info.st_mode)
            self.omit(path, 'link' if linked else 'special')

    def read(self, parent, name, path, info):
        """One file, unchanged while it is read."""
        require(path.isprintable() and len(path.encode()) <= NAME_BYTES, 'unsafe-name')
        self.total += info.st_size
        require(info.st_size <= FILE_BYTES and self.total <= TOTAL_BYTES, 'over-limit')
        with open(os.open(name, FILE, dir_fd=parent), 'rb') as file:
            require(settled(os.fstat(file.fileno())) == settled(info), 'changed')
            data = file.read(info.st_size + 1)
            require(settled(os.fstat(file.fileno())) == settled(info), 'changed')
        require(len(data) == info.st_size, 'changed')
        return data


def left_behind(profile, ticket):
    """What a build left in the bundle staged for this very ticket, or None without one."""
    top = bundle_name(ticket)
    if top is None:
        return None
    sweep = Sweep()
    try:
        root = os.open(profile['bundles'], FOLDER)
        try:
            folder = os.open(top, FOLDER, dir_fd=root)
        finally:
            os.close(root)
    except OSError:
        return None
    try:
        names = sorted(os.listdir(folder))
        info = os.lstat(MANIFEST, dir_fd=folder) if MANIFEST in names else None
        if info is None or not stat.S_ISREG(info.st_mode):
            return None
        plan = readable(sweep.read(folder, MANIFEST, MANIFEST, info))
        if plan is None or plan.get('ticket') != ticket['ticket']:
            return None
        for name in ('out', HANDOFF):
            if name in names:
                sweep.entry(folder, name, name)
        inputs = {name.split('/')[1] for name, _ in ticket['inputs']}
        for name in names:
            if name in ('roots', 'models'):
                sweep.omit(name, 'link-of-the-bundle')
            elif name == 'model-copies':
                sweep.omit(name, 'scratch')
            elif name not in inputs and name not in ('out', HANDOFF, MANIFEST):
                sweep.omit(name, 'stray')
    finally:
        os.close(folder)
    return sweep


# ------------------------------------------------------------------------------ what a helper wrote


# Every repeat is bounded where two could share a character: a helper's text sets no pace here.
RANK = re.compile(r' {0,3}(?:#{1,6} *)?[*_]{0,3}(\d{1,4}) ?[.):]\s*(.*\S)')
FIELD = re.compile(r'[\s*_+-]{0,40}(first[ _-]test|cost)[*_ ]{0,4}:[*_\s]*(.*\S)', re.IGNORECASE)
# A class stands alone or with its count in brackets, and a mark parts it from the words behind it.
# Or it bears the number of its finding, and then a space stands behind the mark: a line that begins
# `Skip 2-byte` or `Nice 1.5` is no class.
CLASS = re.compile(r'[\s#>*_+-]{0,40}(?:\d{1,4}[.)] {1,4})?[*_\[]{0,4}'
                   r'(MUST[ _-]?FIX(?:ES)?|NICE(?:[ _-]TO[ _-]HAVE)?|NIT|SKIP)[\]*_]{0,4}'
                   r'(?:(?: {0,4}\(\d{1,4}\))? {0,4}(?:[:–—-]+[*_]{0,3}\s*(.*))?'
                   r'| {1,4}#?\d{1,4}[\]*_]{0,4}(?: {0,4}[:.)–—-]{1,3}[*_]{0,3}(?:\s+(.*))?)?)',
                   re.IGNORECASE)
ITEM = re.compile(r'(\s*)(?:[-*+]|\d{1,4}[.)])\s+(.*\S)')
# A heading by its level, and its words without their number.
HEADING = re.compile(r'(#{1,6})\s+(?:\d{1,4}[.)]\s+)?(.*\S)')
DEEPEST = 6
FENCE = re.compile(r'\s*(?:`{3,}[^`]*|~{3,}.*)')
# A class that says it is empty begins like this.
EMPTY = re.compile(r'(?m)[\s*_(]{0,4}'
                   r'(?:n/a|none|nothing|no (?:must[ -]fix(?:es)?|findings?|issues?))'
                   r'(?: (?:findings?|issues?|found)){0,2}[*_)]{0,4}(?: ?[.,:;!–—]| -|$)',
                   re.IGNORECASE)
TITLE = re.compile(r'[*_ ]{0,4}[A-Za-z]{1,40}[*_ ]{0,4}:?[*_ ]{0,4}')
# A finding shows its evidence: the file and line it is about, or a line that says how to see it.
PLACED = re.compile(r'(?<=[\w@+-])[./][A-Za-z_][\w-]{0,200}:\d+')
EVIDENCE = re.compile(r'(?m)^[ \t*_+-]{0,40}(?:evidence|repro(?:duce|duction)?|proof)[*_ ]{0,4}:'
                      r'[*_ \t]*[^\s*_]', re.IGNORECASE)


def ranked(text):
    """The ideas in the order their author ranked them, each with its first test and its cost."""
    ideas = []
    for line in map(str.rstrip, text.splitlines()):
        field, rank = FIELD.fullmatch(line), RANK.fullmatch(line)
        if field is not None and ideas:
            name = 'cost' if field[1].lower() == 'cost' else 'first_test'
            ideas[-1].setdefault(name, field[2])
        elif rank is not None and int(rank[1]) == len(ideas) + 1:
            ideas.append({'rank': len(ideas) + 1, 'idea': rank[2]})
    return ideas


def proved(words):
    """Whether a finding shows its evidence."""
    return PLACED.search(words) is not None or EVIDENCE.search(words) is not None


def findings(text):
    """(class, words) of every finding, and how many lines stand under no class. A class opens
    one finding on its own line, or a section whose list holds one finding an item. The section of
    a class heading runs on to the next heading that is no deeper. Each deeper one in it names a
    finding, and all that stands below that one, headings deeper still too, is part of it."""
    found, loose, fenced = [], 0, False
    # The class headings a line stands under, the outermost first, and the level of the heading
    # that named the last finding.
    classes, current, named, margin, section = [], None, DEEPEST, None, False
    for line in map(str.rstrip, text.splitlines()):
        head, item = CLASS.fullmatch(line), ITEM.fullmatch(line)
        # In a fenced block of code a `#` opens a comment and no heading.
        fenced ^= FENCE.fullmatch(line) is not None
        heading = None if fenced else HEADING.fullmatch(line)
        if head is not None:
            current = next(name for name in ('MUST FIX', 'NICE', 'NIT', 'SKIP')
                           if head[1].upper().startswith(name.split(' ')[0]))
            level = 0 if fenced else line.count('#', 0, head.start(1))
            words = head[2] or head[3]
            if level:
                classes = [one for one in classes if one[0] < level] + [(level, current)]
            named = level if level and words else DEEPEST
            margin, section = None, not words
            if words:
                found.append((current, [words]))
        elif heading is not None:
            level = len(heading[1])
            classes = [one for one in classes if one[0] < level]
            current = classes[-1][1] if classes else None
            if current is None:
                continue
            if level > named:
                found[-1][1].append(heading[2])
            else:
                named, section = level, False
                found.append((current, [heading[2]]))
        elif not line:
            continue
        elif current is None:
            loose += 1
        elif section and item is not None and (margin is None or len(item[1]) <= margin):
            margin = len(item[1])
            found.append((current, [item[2]]))
        elif section and margin is None:
            margin = 0
            found.append((current, [line.strip()]))
        else:
            found[-1][1].append(line.strip())
    whole = []
    for name, lines in found:
        words = '\n'.join(lines)
        empty = EMPTY.match(words)
        if empty is None or proved(words):
            whole.append((name, words))
        elif any(map(str.isalnum, words[empty.end():])):
            # The class is empty, and what it says beside that is no finding of it.
            loose += len(lines)
    return whole, loose


def bullet(words):
    return '- ' + words.replace('\n', '\n  ') + '\n'


def sections(text):
    """Which of a fable review's three parts have a heading of their own."""
    words = set()
    for line in text.splitlines():
        if line.startswith('#') or TITLE.fullmatch(line):
            words |= {word.rstrip('s') for word in re.findall('[a-z]+', line.lower())}
    return {part: part.rstrip('s') in words for part in ('ideas', 'architecture', 'questions')}


class Return:
    """The files of one kind of return, with what was left out of them and what was checked."""

    def __init__(self, checks):
        self.parts = []
        self.later = []
        self.omissions = []
        self.checks = checks
        self.notes = {}

    def add(self, name, data, media='text/plain'):
        self.parts.append((name, data, media))


def build(back, data, _text, _verdict, bundle):
    back.add('RESULT', data)
    back.checks['bundle'] = bundle is not None
    if bundle is None:
        back.omissions.append({'name': 'out', 'why': 'no-bundle'})
        return
    for name, content in bundle.files.items():
        back.add(name, content, 'application/octet-stream')
    back.omissions += bundle.omitted


def ideas(back, data, text, _verdict, _bundle):
    back.add('IDEAS', data)
    back.notes['ideas'] = ranked(text)
    back.checks['ranked'] = bool(back.notes['ideas'])
    back.checks['first_test_and_cost'] = bool(back.notes['ideas']) and (
        back.notes['ideas'][0].keys() >= {'first_test', 'cost'})


def review(back, _data, text, verdict, _bundle):
    found, loose = findings(text)
    must = [words for name, words in found if name == 'MUST FIX']
    shown = [words for words in must if proved(words)]
    clean = verdict.strip().lower().startswith('no must-fix')
    back.checks['classed'] = bool(found) or clean
    back.checks['verdict_agrees'] = clean != bool(must)
    # A review whose findings do not read, or do not bear its verdict out, is never passed off as
    # one without a must-fix.
    if must:
        instead = 'unproved: no must-fix of this review shows evidence, and WHERE lists each one\n'
    elif clean:
        instead = 'none\n'
    elif found:
        instead = 'unread: no finding is classed must-fix, and the verdict does not rule one out\n'
    else:
        instead = 'unread: this review classes no finding\n'
    back.add('MUST-FIX', (''.join(map(bullet, shown)) or instead).encode())
    back.later = [bullet(f'{name}: {words}') for name, words in found if name != 'MUST FIX']
    back.omissions += [{'name': 'REVIEW', 'why': 'no-evidence', 'text': words}
                       for words in must if words not in shown]
    if loose:
        back.omissions.append({'name': 'REVIEW', 'why': 'unclassed', 'lines': loose})
    back.omissions.append({'name': 'REVIEW', 'why': 'kept-by-its-order'})


def fable(back, data, text, _verdict, _bundle):
    back.add('REVIEW', data)
    back.checks.update(sections(text))


RETURNS = {'build': build, 'ideas': ideas, 'review': review, 'fable': fable}


# ------------------------------------------------------------------------------------------ collect


def keep_later(shelf, items):
    """The room's one LATER: each item goes in once, however many reviews say it."""
    name = f"{shelf.frame['room']}/LATER"
    file = shelf.find(name)
    pin = None if file is None else shelf.pin(file)
    text = '' if pin is None else shelf.read(pin).decode()
    if text and not text.endswith('\n'):
        text += '\n'
    known = set(re.split(r'(?m)^(?=- )', text))
    fresh = [item for item in dict.fromkeys(items) if item not in known]
    if not fresh:
        return pin
    try:
        return shelf.write(name, (text + ''.join(fresh)).encode(), 'text/plain', 'later', file)
    except Outcome as outcome:
        # This report's items went in before, and the lead has edited LATER since: once is once.
        if outcome.reason != 'duplicate' or pin is None:
            raise
        return pin


def where_bytes(where):
    return (json.dumps(where, sort_keys=True, indent=1, ensure_ascii=False) + '\n').encode()


def refs_of(where, pin):
    """The pins of the return, in the piece's order, each by the fixed name of its part: a
    helper's own words and file names stay in the private WHERE."""
    files = [*where['files'], {**pin, 'name': 'WHERE'}]
    return [{'name': file['name'].split('/')[0],
             **{key: file[key] for key in ('file', 'version', 'hash', 'bytes')}} for file in files]


def settle(shelf, where, back, state):
    """The plan, then each file, then the outcome. A run that stopped midway is taken up from what
    stands, and nothing that stands is written again."""
    name = f"{shelf.frame['source']}/WHERE"
    planned = [{'name': part, 'bytes': len(data), 'sha256': digest(data)}
               for part, data, _ in back.parts]
    plan = {**where, 'state': 'returning', 'files': planned}
    pin = shelf.keep(name, where_bytes(plan), 'application/json')
    files = []
    for entry, (part, data, media) in zip(planned, back.parts):
        made = shelf.keep(f"{shelf.frame['source']}/{part}", data, media)
        files.append({**made, 'name': part, 'sha256': entry['sha256']})
    # The vault's own hash of the product's copy is the digest its worker signed for.
    product = where['source']['product']
    copies = [file for file in files if file['name'] == product['output']]
    require(all(file['hash'] == product['hash'] for file in copies), 'changed')
    if back.later:
        later = keep_later(shelf, back.later)
        if later is not None:
            files.append({**later, 'name': 'LATER'})
    outcome = {**where, 'state': 'returned', 'files': files, 'report_state': state}
    if state == 'Acked':
        # The home's own clock acknowledged it before the return was whole: said, never hidden.
        outcome['reason'] = 'see-where'
    pin = shelf.write(name, where_bytes(outcome), 'application/json', 'outcome', pin['file'])
    return outcome, pin


def standing(shelf):
    """The WHERE that already closed this report, with its pin, or (None, None). Every file it
    names is looked up again: a return counts while all of it stands."""
    file = shelf.find(f"{shelf.frame['source']}/WHERE")
    if file is None:
        return None, None
    pin = shelf.pin(file)
    where = readable(shelf.read(pin))
    require(where is not None and where['source']['result'] == shelf.frame['revision'], 'changed')
    if where['state'] == 'returning':
        return None, None
    for entry in where['files']:
        kept = shelf.pin(entry['file'], entry['version'])
        require(all(kept[key] == entry[key] for key in ('hash', 'bytes')), 'changed')
    return where, pin


def state_of(item):
    return item['state'] if isinstance(item['state'], str) else next(iter(item['state']))


def acknowledge(door):
    """Whether the report is acknowledged, by this run or before it. Its intake is the home's to
    record, when the lead has taken the report into a turn: this never stands in for that."""
    frame = door.frame
    item, after = find_report(door)
    state = state_of(item)
    if state != 'Received':
        return state == 'Acked'
    cursor = b'\0' if after is None else (
        b'\1' + varint(after[0]) + b'\x21' + bytes.fromhex(after[1]))
    page = door.facts('report_intake_for', {'args_raw': (cursor + varint(PAGE)).hex()})
    intake = [one['intake'] for one in page['items'] if one['report'] == frame['source']]
    if not intake:
        return False
    # The name the clock gives the same acknowledgement: whoever comes second writes nothing.
    acked = door.call(frame['place'], 'gpu.report.ack', {
        'report': frame['source'], 'intake': intake[0],
        'key': list(bytes.fromhex(frame['source'])),
    }, f"job-ack/{frame['vault']}/{frame['source']}")
    require(acked == frame['source'], 'door-refused')
    return True


def returned(door, shelf, profile):
    """This report's closed WHERE and its pin: the one that stands, or the one this run writes."""
    frame = door.frame
    where, pin = standing(shelf)
    if where is not None:
        return where, pin
    item, _ = find_report(door)
    seen = door.call(frame['place'], 'gpu.result.read', {'order': item['order']})
    placed = door.call(frame['place'], 'gpu.order.bound', {'order': item['order']})
    result, ticket = seen['result'], placed['ticket']
    require(result is not None and result['report'] == item['report'], 'changed')
    require(result['handle'] == item['handle'], 'changed')
    require(same(result['target'], ticket['target']), 'changed')
    check_target(ticket, frame)
    kind, role = job_of(ticket, profile)
    source = {
        **{key: frame[key] for key in SCOPE}, 'report': item['report'], 'result': item['handle'],
        'order': item['order'], 'ticket': ticket['ticket'], 'kind': kind, 'role': role,
        'model': ticket['model'], 'deliverable': ticket['deliverable'],
        'verdict': result['verdict'],
        'inputs': [{'name': name, 'hash': hash_text(pinned)} for name, pinned in ticket['inputs']],
    }
    checks = {}
    try:
        product, reported, data, text = handed_in(door, result, ticket,
                                                  placed['order']['attempts'], checks)
    except Unfit as unfit:
        where = {'state': 'refused', 'reason': str(unfit), 'source': source, 'files': [],
                 'checks': checks, 'omissions': [{'name': name, 'why': 'not-a-return'}
                                                 for _, name, _ in result['outputs']]}
        name = f"{frame['source']}/WHERE"
        return where, shelf.keep(name, where_bytes(where), 'application/json')
    source.update(product=product, reported_model=reported)
    back = Return(checks)
    bundle = left_behind(profile, ticket) if kind == 'build' else None
    RETURNS[kind](back, data, text, result['verdict'], bundle)
    closer = not all(back.checks.values()) or any(
        omission['why'] not in BY_RULE for omission in back.omissions)
    where = {'reason': 'see-where' if closer else 'ok', 'source': source, 'checks': back.checks,
             'omissions': back.omissions, **back.notes}
    return settle(shelf, where, back, state_of(item))


def collect(door, shelf, profile):
    require(door.frame['input'] == {})
    where, pin = returned(door, shelf, profile)
    refs = refs_of(where, pin)
    if where['state'] == 'refused':
        raise Outcome('refused', where['reason'], refs)
    try:
        acked = acknowledge(door)
    except Outcome as outcome:
        # The return is home whatever became of its acknowledgement.
        raise Outcome(outcome.state, outcome.reason, refs) from None
    if not acked:
        raise Outcome('waiting', 'intake-pending', refs)
    return 'done', where['reason'], refs


OPS = {'stage': stage, 'collect': collect}


def run(op):
    require(op in OPS)
    # Exactly the launch's four names are read, and nothing else of the environment.
    require(all(os.environ.get(name) for name in LAUNCH), 'invalid-launch')
    require(os.path.isdir(os.environ['ONEIRON_AS']), 'invalid-launch')
    frame = decode(sys.stdin.buffer.read())
    profile = load_profile()
    check_frame(op, frame, profile)
    with serialized():
        door = Door(frame)
        return OPS[op](door, Shelf(door, profile), profile)


def main():
    os.umask(0o077)
    sys.stderr = open(os.devnull, 'w')
    try:
        require(len(sys.argv) == 2)
        state, reason, refs = run(sys.argv[1])
    except Outcome as outcome:
        state, reason, refs = outcome.state, outcome.reason, outcome.refs
    except Exception:
        # Whatever else went wrong quotes nothing; once a write went out, its end is not known.
        state, reason, refs = ('unknown', 'unsettled', []) if Door.wrote else (
            'refused', 'invalid-request', [])
    answer = json.dumps({'state': state, 'refs': refs, 'reason': reason}, separators=(',', ':'))
    sys.stdout.write(answer + '\n')
    sys.stdout.flush()
    return 1 if state == 'unknown' else 0


if __name__ == '__main__':
    sys.exit(main())
