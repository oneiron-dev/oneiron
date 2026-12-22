//! A house stage run alone: [`Stage`] keeps one `python3 -I` beside the Python files of a folder of `tools/house/`,
//! loads the asked module afresh for every call and hands its `run(op, args, port)` a port in memory: the context a
//! test sets, records with revisions, and a counterparty that keeps every handoff it was given.
//!
//! ```text
//! let mut stage = Stage::of("jobs_grants");
//! stage.ctx["rights"] = json!({"plan": true});
//! let planned = stage.step("sources", "plan", json!({"family": "feed"}));
//! assert_eq!(stage.handoffs[0]["kind"], "feed");
//! ```

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const PORT: &str = r#"
import copy, importlib, io, json, sys
sys.dont_write_bytecode = True
sys.path.insert(0, sys.argv[1])
wire, sys.stdout, sys.stderr = sys.stdout, io.StringIO(), io.StringIO()
rows, kept, count = {}, {}, [0]

class Stopped(BaseException):
    pass

def number():
    count[0] += 1
    return str(count[0])

def put(kind, ref, data):
    ref = ref or f'{kind}-{number()}'
    rows.pop((kind, ref), None)
    rows[kind, ref] = {'ref': ref, 'rev': number(), 'data': copy.deepcopy(data)}
    return {'ref': ref, 'rev': rows[kind, ref]['rev']}

def newest(kind):
    return next((r for k, r in reversed(rows) if k == kind), None)

class Port:
    def __init__(self, ask):
        self.ask, self.calls, self.handoffs = ask, [], []

    def said(self, call, kind):
        self.calls.append([call, kind])
        answers = self.ask['answers']
        return copy.deepcopy(answers.get(f'{call}:{kind}', answers.get(call)))

    def done(self, row):
        return dict(copy.deepcopy(row), **self.ask['mark'])

    def context(self):
        return copy.deepcopy(self.ask['ctx'])

    def read(self, kind, ref):
        said = self.said('read', kind)
        ref = ref or newest(kind)
        if said is not None or (kind, ref) not in rows:
            return said or {'status': 'held', 'reason': 'missing'}
        return self.done(rows[kind, ref])

    def commit(self, kind, ref, rev, data):
        said = self.said('commit', kind)
        if said is not None:
            return said
        if rev != rows.get((kind, ref), {'rev': None})['rev']:
            return {'status': 'conflict', 'reason': 'the revision moved'}
        return self.done(put(kind, ref, data))

    def handoff(self, kind, event, binding):
        said = self.said('handoff', kind)
        self.handoffs.append({'kind': kind, 'event': event, 'binding': copy.deepcopy(binding)})
        if isinstance(said, dict):
            return said
        kept.setdefault(event, receipt(kind, event, binding, 'done' if said == 'deliver' else 'held'))
        if said == 'stop':
            raise Stopped
        return copy.deepcopy(kept[event])

    def lookup(self, kind, event):
        said = self.said('lookup', kind)
        return said or copy.deepcopy(kept.get(event, {'status': 'unknown', 'receipt': None, 'ref': None}))

def receipt(kind, event, binding, status):
    held = {'kind': kind, 'event_id': event, 'binding': copy.deepcopy(binding), 'ref': 'item-' + event,
            'status': status, 'durable': True, 'recoverable': status == 'held', 'delivered': status == 'done'}
    return {'status': status, 'receipt': held, 'ref': held['ref']}

def run(ask):
    port = Port(ask)
    try:
        reply = importlib.import_module(ask['module']).run(ask['op'], copy.deepcopy(ask['args']), port)
    except Stopped:
        reply = None
    for name, module in list(sys.modules.items()):
        if (getattr(module, '__file__', None) or '').startswith(sys.argv[1]):
            del sys.modules[name]
    return {'reply': reply, 'calls': port.calls, 'handoffs': port.handoffs,
            'printed': sys.stdout.getvalue() + sys.stderr.getvalue()}

def ask(asked):
    # One plain function of a module: what it gives, bytes by their number, or the words of the ValueError it raises.
    module = importlib.import_module(asked['module'])
    try:
        return {'given': getattr(module, asked['function'])(*asked['args'])}
    except ValueError as said:
        return {'raised': str(said)}

def deliver(event):
    row = kept[event]['receipt']
    kept[event] = receipt(row['kind'], event, row['binding'], 'done')

for line in sys.stdin:
    told = json.loads(line)
    print(json.dumps({'run': run, 'ask': ask, 'put': lambda a: put(a['kind'], a['ref'], a['data']),
                      'row': lambda a: rows[a['kind'], a['ref'] or newest(a['kind'])]['data'],
                      'deliver': lambda a: deliver(a['event'])}[told['do']](told), default=len), file=wire, flush=True)
"#;

/// The stages of one folder, their port, and what the last call did with it.
pub struct Stage {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
    /// What the port's `context()` answers.
    pub ctx: Value,
    /// The fields of a call's arguments beside `inputs` and `body`.
    pub args: Value,
    /// The newest handle of each record the stages gave out, the `inputs` of the next [`Stage::step`].
    pub pins: Value,
    /// Answers of the port for the next call instead of its own, by `call` or `call:kind`: an object as it stands, or
    /// for a handoff `"deliver"` (delivered at once) and `"stop"` (kept, and the stage is cut off before it hears).
    pub answers: Value,
    /// What a done read or commit carries beside its handle.
    pub mark: Value,
    /// The port calls of the last run, as `[call, kind]`.
    pub calls: Vec<Value>,
    /// Every handoff of this port: its kind, event and binding.
    pub handoffs: Vec<Value>,
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Stage {
    /// The stages of `tools/house/<folder>`.
    pub fn of(folder: &str) -> Stage {
        Stage::at(&format!("tools/house/{folder}"))
    }

    /// The Python files of a folder of the repository.
    pub fn at(folder: &str) -> Stage {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut child = Command::new("python3")
            .args(["-I", "-B", "-c", PORT])
            .arg(repository.join(folder))
            .current_dir("/")
            .env_clear()
            .env("PATH", std::env::var_os("PATH").expect("a PATH"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("python3 starts");
        Stage {
            to: child.stdin.take().expect("its input"),
            from: BufReader::new(child.stdout.take().expect("its output")),
            child,
            ctx: json!({}),
            args: json!({}),
            pins: json!({}),
            answers: json!({}),
            mark: json!({}),
            calls: vec![],
            handoffs: vec![],
        }
    }

    fn tell(&mut self, ask: Value) -> Value {
        writeln!(self.to, "{ask}").expect("the port hears");
        let mut line = String::new();
        self.from.read_line(&mut line).expect("the port answers");
        serde_json::from_str(&line).expect("one JSON line")
    }

    /// One plain function of a module with these arguments: what it gives, bytes as their number, or the words of the
    /// `ValueError` it raises.
    pub fn ask(&mut self, module: &str, function: &str, args: Value) -> Result<Value, String> {
        let mut told =
            self.tell(json!({"do": "ask", "module": module, "function": function, "args": args}));
        match told["raised"].as_str() {
            Some(words) => Err(words.to_string()),
            None => Ok(told["given"].take()),
        }
    }

    /// One call of a stage with these arguments; Null when a scripted answer cut it off.
    pub fn run(&mut self, module: &str, op: &str, args: Value) -> Value {
        let answers = std::mem::replace(&mut self.answers, json!({}));
        let mut told = self.tell(json!({"do": "run", "module": module, "op": op, "args": args, "ctx": self.ctx, "mark": self.mark, "answers": answers}));
        assert_eq!(told["printed"], "", "a stage prints nothing");
        self.calls = told["calls"].as_array().expect("the calls").clone();
        self.handoffs
            .extend(told["handoffs"].as_array().expect("the handoffs").clone());
        told["reply"].take()
    }

    /// The same with [`Stage::args`], this body and the newest handles, which the answer's `outputs` renew.
    pub fn step(&mut self, module: &str, op: &str, body: Value) -> Value {
        let mut args = self.args.clone();
        args["inputs"] = self.pins.clone();
        args["body"] = body;
        let reply = self.run(module, op, args);
        for (kind, handle) in reply["outputs"].as_object().into_iter().flatten() {
            self.pins[kind] = handle.clone();
        }
        reply
    }

    /// Writes a record as another writer would, over `ref` when it is given: its handle.
    pub fn put(&mut self, kind: &str, reference: Option<&Value>, data: Value) -> Value {
        self.tell(json!({"do": "put", "kind": kind, "ref": reference, "data": data}))
    }

    /// The data of the newest record of a kind as it is kept now, or of the one behind a handle.
    pub fn row(&mut self, kind: &str, handle: Option<&Value>) -> Value {
        self.tell(json!({"do": "row", "kind": kind, "ref": handle.map(|handle| &handle["ref"])}))
    }

    /// The counterparty delivers what it held for an event.
    pub fn deliver(&mut self, event: &Value) {
        self.tell(json!({"do": "deliver", "event": event}));
    }
}
