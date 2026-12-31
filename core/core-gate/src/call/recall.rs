//! A short run of independent reads at the door. The Gate stays on the calling thread.
//! Only a body's own narrowed view travels, never the writer or a port back to it.

use super::*;
use crate::core_body::part_a::memory;
use crate::view::NarrowedView;
use core_pack_api::{BoundEnvelope, CoreCalls, InnerCall, Phase, PortAnswer, PortCall, VerbMark};
use core_rows::store::{BlobHash, ByteRange};
use std::cell::Cell;

impl Gate {
    /// Sign, plan, charter, memory list, up to five carried turns and outside page.
    /// Keep the bound independent of line length.
    pub const MAX_RECALL_READS: usize = 10;

    /// Only the reads their pack marks ([`VerbMark::ReadBeside`]), and the core's own of a document, can use the
    /// read port. One that can need an inner call stays on the Gate thread
    /// ([`VerbMark::ReadBesideOnTheGatesThread`]). No logged read, hook or missing body is crossed.
    pub fn recall_read(&self, name: &Name) -> bool {
        let Some(row) = self.verbs.get(name) else {
            return false;
        };
        let known = match row.body {
            VerbBody::Pack(_) => {
                row.entry.marks.contains(&VerbMark::ReadBeside) || first_on_the_gates_thread(row)
            }
            VerbBody::Core(_) => name.as_str() == "memory.read_document_at",
            VerbBody::Sandboxed { .. }
            | VerbBody::Wasm { .. }
            | VerbBody::Organ { .. }
            | VerbBody::NotHere => false,
        };
        known
            && !row.entry.decl.is_write()
            && row.entry.decl.logged_in.is_none()
            && row.entry.decl.money.is_none()
            && row.entry.decl.ports.is_empty()
            && [Phase::Before, Phase::After]
                .into_iter()
                .all(|p| self.tables.hooks_on(name, p).next().is_none())
    }

    /// Dispatch a run on one snapshot. Decline it before dispatch if any call needs
    /// the ordinary path (including the repeat of a possibly held write). `span`
    /// measures each worker from inside it; it sees no answer or authority.
    /// The returned prefix ends at the first Gate-thread probe needing an inner call
    /// or row Settings. A worker missing row Settings retries in its own slot.
    pub fn recall_reads<F: FnOnce()>(
        &mut self,
        requests: &[CallReq],
        mut dispatch: impl FnMut(CallId) -> (Times, Times),
        span: &(impl Fn(CallId, &Name) -> F + Sync),
    ) -> Option<Vec<CallAnswer>> {
        let snapshot = self.store.snapshot();
        if !(2..=Self::MAX_RECALL_READS).contains(&requests.len())
            || requests.iter().any(|r| {
                !self.recall_read(&r.verb) || commit::find_call(&snapshot, &r.call).is_some()
            })
        {
            return None;
        }
        // No commit until every view has its own clone of this same snapshot. Start
        // the first read while proving the next, and commit the front as soon as it
        // finishes, without waiting for the slowest read.
        Some(std::thread::scope(|scope| {
            let mut pending = Vec::with_capacity(requests.len());
            let mut state = None;
            for req in requests {
                let (asked, times) = dispatch(req.call);
                self.asked_at = Some((req.call, asked.authority));
                // A fresh dispatch time per call, but one fold and snapshot.
                let read = state.get_or_insert_with(|| self.read_state(times));
                read.times = times;
                let flight = flight_of(
                    self,
                    read,
                    req.clone(),
                    Origin::Host,
                    FirstProof::default(),
                    times,
                );
                self.asked_at = None;
                let mut boundary = false;
                let work = flight.map(|f| {
                    let judged = judge_flight(self, read, &f, true).and_then(|j| {
                        GATE_LIFE.go(ActState::Called, ActMove::ProveAndJudge, ActState::Go)?;
                        Ok(j)
                    });
                    let job = judged.map(|j| {
                        let view = j.view(read);
                        let cx = j.context();
                        let body = f.row.body.clone();
                        let call = f.call;
                        // Who the Owners are, told as a call on its own tells it: from this
                        // snapshot's fold, on the Gate thread.
                        let owners: Vec<Id> =
                            read.folded.owners().iter().map(|owner| owner.0).collect();
                        let readers = j.readers.clone();
                        let audience = j.audience.readers.clone();
                        let read_body = move |nested: &Cell<bool>| {
                            let stop = span(call, &req.verb);
                            let result =
                                lookup(req, body, &cx, view, nested, owners, readers, audience);
                            stop();
                            result
                        };
                        let task = Task::start(scope, first_on_the_gates_thread(&f.row), read_body);
                        boundary = matches!(task, Task::Gate);
                        (j, task)
                    });
                    (f, job)
                });
                pending.push((req.call, times, work));
                if boundary {
                    break;
                }
            }
            pending
                .into_iter()
                .map(|(call, times, work)| {
                    self.own_key.runs(call);
                    let answer = match work {
                        Err(turn) => turn.answer,
                        Ok((f, Err(r))) => refuse(self, &f, None, r, Stage::Judging, times),
                        Ok((f, Ok((_, Task::Gate)))) => go_on(self, f, times, &mut Vec::new()),
                        Ok((f, Ok((j, Task::Ready(r))))) => self.finish_read(f, j, *r),
                        Ok((f, Ok((j, Task::Worker(task))))) => {
                            let result = task.join().unwrap();
                            match result {
                                Err(r) if r.word == core_pack_api::words::NO_SETTING_AT_ROW => {
                                    go_on(self, f, times, &mut Vec::new())
                                }
                                other => self.finish_read(f, j, other),
                            }
                        }
                    };
                    self.own_key.ran(call, false);
                    as_its_caller_sees(self, answer, times)
                })
                .collect()
        }))
    }

    fn finish_read(&mut self, f: Flight, j: Judged, result: Result<Lookup, Refusal>) -> CallAnswer {
        let times = j.times;
        // As on the single-call path, the edit base is recorded at body return,
        // what the read was handed is fed as used, then write does the full
        // served-row checks and GA-2 on a NEW read state.
        match result {
            Ok(lookup) => {
                feed_and_write(self, &f, &j, lookup.finish(self.machine), Vec::new(), times)
            }
            Err(r) => refuse(self, &f, Some(&j), r, Stage::Body, times),
        }
    }
}

fn first_on_the_gates_thread(row: &VerbRow) -> bool {
    row.entry
        .marks
        .contains(&VerbMark::ReadBesideOnTheGatesThread)
}

enum Task<'scope> {
    Gate,
    Ready(Box<Result<Lookup, Refusal>>),
    Worker(std::thread::ScopedJoinHandle<'scope, Result<Lookup, Refusal>>),
}

impl<'scope> Task<'scope> {
    fn start(
        scope: &'scope std::thread::Scope<'scope, '_>,
        first_here: bool,
        read: impl FnOnce(&Cell<bool>) -> Result<Lookup, Refusal> + Send + 'scope,
    ) -> Self {
        if !first_here {
            return Self::Worker(scope.spawn(move || read(&Cell::new(false))));
        }
        // An indexed turn needs no inner act; on an old room its pack may ask
        // for a roster. Detect that on the Gate thread before admitting any
        // later call. The read port made no such act, so in that case discard
        // the probe and run the body with the ordinary Gate in its own slot.
        let nested = Cell::new(false);
        let found = read(&nested);
        if nested.get() {
            Self::Gate
        } else {
            Self::Ready(Box::new(found))
        }
    }
}

struct Lookup {
    out: BodyOut,
    document: Option<memory::DocumentLookup>,
}

impl Lookup {
    fn finish(mut self, machine: Id) -> BodyOut {
        if let Some(document) = self.document {
            self.out.output = document.finish(machine).output;
        }
        self.out
    }
}

#[allow(clippy::too_many_arguments)]
fn lookup(
    req: &CallReq,
    body: VerbBody,
    cx: &core_pack_api::ActContext,
    view: NarrowedView,
    nested: &Cell<bool>,
    owners: Vec<Id>,
    readers: Vec<crate::view::Reader>,
    audience: Vec<crate::view::Reader>,
) -> Result<Lookup, Refusal> {
    let (output, document) = match body {
        VerbBody::Core(_) => (
            Vec::new(),
            Some(memory::lookup_document(cx, &view, &req.input)?),
        ),
        VerbBody::Pack(body) => {
            let calls = Reads(view.memory(), nested, owners, readers, audience);
            let mut answer = body.call(&req.verb, cx, &view, &req.input, &calls)?;
            let output = std::mem::take(&mut answer.output);
            if answer != core_pack_api::Answer::default() {
                return Err(no_effect());
            }
            (output, None)
        }
        VerbBody::Sandboxed { .. }
        | VerbBody::Wasm { .. }
        | VerbBody::Organ { .. }
        | VerbBody::NotHere => {
            return Err(no_effect());
        }
    };
    let out = BodyOut {
        output,
        exact_grants: None,
        batch: Batch::new(),
        acts: Vec::new(),
        outside: Vec::new(),
        bound: Batch::new(),
        gate_ops: Vec::new(),
        shown: view.shown(),
        sources: view.sources(),
        served: view.served(),
        weighed: view.weighed(),
        read_inside: Vec::new(),
        asked: Vec::new(),
        after: hands::After::Nothing,
        staged: Default::default(),
        read_bytes: false,
        arms: Vec::new(),
        work: Vec::new(),
        work_about: Vec::new(),
        logged_from: Vec::new(),
        next: Default::default(),
        made: view.made_by_memory(),
        ends_in: None,
        named: Default::default(),
        paid: Default::default(),
        floor: view.served_floor(),
        held_from_helper: false,
        run_facts: Vec::new(),
        searched: view.was_searched(),
        partial: false,
    };
    Ok(Lookup { out, document })
}

// This port admits only Memory through this call's view. No inner act (not
// even an inner read and its receipt), staging, import or effect on a worker.
// The last field is who the Owners are in the run's snapshot: plain ids, no power.
struct Reads<'a>(
    crate::memory_door::ActMemory<'a>,
    &'a Cell<bool>,
    Vec<Id>,
    Vec<crate::view::Reader>,
    Vec<crate::view::Reader>,
);
fn no_effect() -> Refusal {
    Refusal::new(
        crate::words::READ_WROTE,
        "a recall read cannot start another act or write",
    )
}
impl CoreCalls for Reads<'_> {
    fn memory(&self) -> &dyn core_rows::memory::MemoryCalls {
        &self.0
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(self.2.clone())
    }
    fn readers_cover_place(&self, place: &core_rows::scope::Place) -> bool {
        crate::judge::effective_readers_cover_place(&self.3, &self.4, place)
    }
    fn setting_at_row(
        &self,
        _: &Name,
        _: &Name,
        _: &RowKey,
        _: Option<Id>,
    ) -> Result<core_decls::setting::Value, Refusal> {
        self.1.set(true);
        Err(Refusal::new(
            core_pack_api::words::NO_SETTING_AT_ROW,
            "a recall read has no row Settings; retry on the Gate thread",
        ))
    }
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        self.1.set(true);
        InnerCall::Refused(no_effect())
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(no_effect())
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(no_effect())
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(no_effect())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        Some(PortAnswer::Refused(no_effect()))
    }
}

#[test]
fn row_settings_end_the_probed_prefix_and_retry_the_list_on_the_gate() {
    use core_rows::memory::Source;
    use pack_notes::forms::{CreateArgs, Created, KindArgs, KindNamed, ListArgs, NoteSeen};
    use pack_notes::note_kinds::{Extraction, Level, Retention};
    use pack_notes::verbs;
    use proofs_host::{Build, Vault, decode, done, frame, log_place};

    let declaration = pack_notes::declaration();
    let build = Build::default().with_pack(declaration.clone(), pack_notes::body());
    let mut v = Vault::open(build);
    v.install(&declaration);
    let place = log_place();
    let reader = v.let_in("Bea", Some(place));
    let kind = KindArgs {
        kind: "memo".into(),
        name: "Memo".into(),
        extraction: Extraction::Allowed,
        level: Level::Vault,
        retention: Retention::Durable,
        archive_after_days: None,
    };
    let _: KindNamed = v.owner(verbs::KIND_REGISTER, &kind, place);
    let note = CreateArgs {
        kind: kind.kind,
        title: "Depth".into(),
        text: "two metres".into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Default::default(),
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    };
    let made: Created = v.owner(verbs::CREATE, &note, place);
    let requests = [b"first", b"later"].map(|label| {
        let call = CallId::of(&[label]);
        CallReq {
            call,
            verb: verbs::LIST,
            input: frame(postcard::to_allocvec(&ListArgs::default()).unwrap()),
            presented: v.proof_of(call, &reader.key),
            for_whom: None,
            place,
        }
    });
    let mut answers = v.host().recall_reads(&requests, &|_, _| || {}).unwrap();
    assert_eq!(answers.len(), 1, "the next probe must wait for the retry");
    let listed: Vec<NoteSeen> = decode(&done(answers.pop().unwrap(), &verbs::LIST).0);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].note, made.note);
}
