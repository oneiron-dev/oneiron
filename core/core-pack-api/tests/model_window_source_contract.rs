//! Contract tests for `core_pack_api::leave` and the model-window hooks on `CoreCalls` and
//! `CompiledBody`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::leave::{
    Facts, Group, Input, PlainMark, Plan, Reason, Report, Selection, Source, Total, WaitMode,
    Window, WindowCodec,
};
use core_pack_api::rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, Stamp, View};
use core_pack_api::{
    ActContext, ActInput, Answer, Audience, BoundEnvelope, CompiledBody, ContentHash, CoreCalls,
    HeldAct, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer, PortCall, Recipient,
    RecipientRole, Version,
};
use std::cell::Cell;

fn test_id(label: &str) -> Id {
    Id::of(
        Purpose::new("test.model_window_source_contract"),
        &[label.as_bytes()],
    )
}

fn test_row(kind: &'static str, body: &[u8], tag: &str) -> Row {
    let stamp = Stamp {
        who: test_id(&format!("who:{tag}")),
        when: Moment(1_700_000_000_000),
        basis: test_id(&format!("basis:{tag}")),
        machine: test_id(&format!("machine:{tag}")),
    };
    Row::new(
        Name::new(kind),
        Place::whole_world(test_id("world.primary")),
        stamp,
        body.to_vec(),
    )
}

fn source_of(key: &RowKey, row: &Row) -> Source {
    Source {
        key: key.clone(),
        revision: row.version(),
    }
}

fn mark_of(key: &RowKey, row: &Row) -> PlainMark {
    PlainMark {
        source: source_of(key, row),
        kind: row.kind.clone(),
        body: ContentHash::of(&row.body),
    }
}

struct StubMemory;

impl MemoryCalls for StubMemory {
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        unreachable!("not called in window contract test")
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        unreachable!("not called in window contract test")
    }
    fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
        None
    }
    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        Vec::new()
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        Vec::new()
    }
}

struct FailClosedCore {
    memory: StubMemory,
    verb_calls: Cell<u32>,
    port_calls: Cell<u32>,
}

impl FailClosedCore {
    fn new() -> Self {
        Self {
            memory: StubMemory,
            verb_calls: Cell::new(0),
            port_calls: Cell::new(0),
        }
    }
}

impl CoreCalls for FailClosedCore {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        self.verb_calls.set(self.verb_calls.get() + 1);
        InnerCall::Done(Vec::new())
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        self.port_calls.set(self.port_calls.get() + 1);
        PortAnswer::Answered(Vec::new())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("not called")
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("not called")
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &self.memory
    }
}

struct DefaultBody;

impl CompiledBody for DefaultBody {
    fn pin(&self) -> Pin {
        Pin {
            name: Name::new("test.default_body"),
            version: Version::new(1, 0, 0),
            hash: ContentHash::of(b"default-body"),
        }
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct PureCodec {
    recipe: Name,
}

impl WindowCodec for PureCodec {
    fn resolve(&self, place: &Place, input: &[u8], catalogue: &[(RowKey, Row)]) -> Option<Facts> {
        if input.is_empty() {
            return None;
        }
        let find_kind = |kind: &'static str| {
            catalogue
                .iter()
                .find(|(_, row)| row.kind == Name::new(kind) && row.place == *place)
                .map(|(key, row)| source_of(key, row))
        };
        Some(Facts {
            offer: find_kind("model.offer")?,
            provider: find_kind("model.provider")?,
            model: find_kind("model.entry")?,
            report: find_kind("model.report"),
            turn: find_kind("model.turn"),
        })
    }

    fn project(&self, selection: &Selection<'_>, values: &[(Input, Vec<u8>)]) -> Option<Vec<u8>> {
        if selection.plan().recipe != self.recipe || selection.indices().is_empty() {
            return None;
        }
        let lookup = |wanted: &Input| {
            values
                .iter()
                .find(|(input, _)| input == wanted)
                .map(|(_, bytes)| bytes.as_slice())
        };
        let mut out = Vec::new();
        if let Some(prefix) = lookup(&Input::Fixed(0)) {
            out.extend_from_slice(prefix);
        }
        for &idx in selection.indices() {
            let group = selection.plan().groups.get(idx)?;
            let chunk = lookup(&group.root)?;
            out.extend_from_slice(b"|");
            out.extend_from_slice(chunk);
        }
        Some(out)
    }
}

struct CodecBody {
    codec: PureCodec,
}

impl CompiledBody for CodecBody {
    fn pin(&self) -> Pin {
        Pin {
            name: Name::new("test.codec_body"),
            version: Version::new(1, 2, 3),
            hash: ContentHash::of(b"codec-body"),
        }
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
    fn window_codec(&self) -> Option<&dyn WindowCodec> {
        Some(&self.codec)
    }
}

struct ScriptedWindowCore {
    memory: StubMemory,
    rejected: Vec<(usize, Reason)>,
    immediate_blocks: bool,
    held_call: bool,
    preview_effects: Cell<u32>,
}

impl CoreCalls for ScriptedWindowCore {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!("window methods must not delegate to call_verb")
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!("window methods must not delegate to call_port")
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("not called")
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("not called")
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &self.memory
    }

    fn call_window<'p>(
        &'p self,
        _verb: &Name,
        input: &[u8],
        plan: &'p Plan,
        mode: WaitMode,
    ) -> Window<'p, InnerCall> {
        if matches!(mode, WaitMode::Immediate) && self.immediate_blocks {
            return Window::ImmediateUnavailable;
        }
        let mut report = Report::default();
        let Some(selection) = report.record(plan, &self.rejected) else {
            return Window::Unavailable;
        };
        selection.finish(report, |picked| {
            if self.held_call {
                InnerCall::Held(HeldAct(test_id("held.inner")))
            } else {
                let mut answer = input.to_vec();
                answer.push(picked.indices().len() as u8);
                InnerCall::Done(answer)
            }
        })
    }

    fn fill_window<'p>(
        &'p self,
        _call: &PortCall,
        request: &[u8],
        _bound: Option<&BoundEnvelope>,
        plan: &'p Plan,
        mode: WaitMode,
    ) -> Window<'p, PortAnswer> {
        if matches!(mode, WaitMode::Immediate) && self.immediate_blocks {
            return Window::ImmediateUnavailable;
        }
        let mut report = Report::default();
        let Some(selection) = report.record(plan, &self.rejected) else {
            return Window::Unavailable;
        };
        selection.finish(report, |picked| {
            let mut answer = request.to_vec();
            answer.push(picked.indices().len() as u8);
            PortAnswer::Answered(answer)
        })
    }

    fn preview_window(&self, _verb: &Name, _input: &[u8], plan: &Plan) -> Option<Report> {
        let mut report = Report::default();
        report.record(plan, &self.rejected)?;
        Some(report)
    }
}

fn check_plan_inputs_and_presentation() {
    let k_note = RowKey::new(Name::new("notes.entry"), b"note-1".to_vec());
    let r_note = test_row("notes.entry", b"note body v1", "note-v1");
    let r_note_v2 = test_row("notes.entry", b"note body v2", "note-v2");

    let k_dep = RowKey::new(Name::new("notes.ancestor"), b"anc-1".to_vec());
    let r_dep = test_row("notes.ancestor", b"ancestor bytes", "anc-v1");

    let k_blob_owner = RowKey::new(Name::new("files.item"), b"file-1".to_vec());
    let r_blob_owner = test_row("files.item", b"file metadata", "file-v1");

    let k_work = RowKey::new(Name::new("run.item"), b"work-1".to_vec());
    let r_work = test_row("run.item", b"work payload", "work-v1");

    let s_note = source_of(&k_note, &r_note);
    let s_dep = source_of(&k_dep, &r_dep);
    let s_blob_owner = source_of(&k_blob_owner, &r_blob_owner);
    let s_work = source_of(&k_work, &r_work);
    let blob_hash = BlobHash::of(b"blob-content-bytes");

    let mark_note = mark_of(&k_note, &r_note);

    let plan = Plan {
        recipe: Name::new("model.recipe.chat"),
        groups: vec![
            Group {
                part: Name::new("scaffolding"),
                occurrence: 0,
                root: Input::Fixed(0),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("prompt"),
                occurrence: 0,
                root: Input::Ingress(0),
                dependencies: vec![Input::Row(s_dep.clone())],
            },
            Group {
                part: Name::new("notes"),
                occurrence: 0,
                root: Input::Row(s_note.clone()),
                dependencies: vec![Input::Nested {
                    call: 1,
                    range: ByteRange { from: 4, len: 12 },
                }],
            },
            Group {
                part: Name::new("attachments"),
                occurrence: 0,
                root: Input::Joint(vec![
                    Input::Blob {
                        owner: s_blob_owner.clone(),
                        hash: blob_hash,
                        range: ByteRange { from: 0, len: 8 },
                    },
                    Input::Nested {
                        call: 2,
                        range: ByteRange { from: 0, len: 4 },
                    },
                ]),
                dependencies: Vec::new(),
            },
        ],
        marks: vec![mark_note.clone()],
        work: vec![s_work.clone()],
    };

    // Plan serialization round-trip (postcard + clone + eq).
    let encoded = postcard::to_allocvec(&plan).expect("plan encodes");
    let decoded: Plan = postcard::from_bytes(&encoded).expect("plan decodes");
    assert_eq!(decoded, plan.clone());

    let shown = vec![
        (k_note.clone(), r_note.clone()),
        (k_dep.clone(), r_dep.clone()),
        (k_blob_owner.clone(), r_blob_owner.clone()),
        (k_work.clone(), r_work.clone()),
    ];
    let committed = vec![mark_note.clone()];

    assert!(plan.present(&shown, &committed));

    // Uncommitted plain mark must fail even if row is shown with matching kind and body hash.
    assert!(!plan.present(&shown, &[]));

    // Forged body hash on a plain mark fails even if placed in committed.
    let mut bad_body_mark = mark_note.clone();
    bad_body_mark.body = ContentHash::of(b"different bytes");
    let mut bad_mark_plan = plan.clone();
    bad_mark_plan.marks = vec![bad_body_mark.clone()];
    assert!(!bad_mark_plan.present(&shown, &[bad_body_mark]));

    // Forged kind on a plain mark fails even if placed in committed.
    let mut bad_kind_mark = mark_note.clone();
    bad_kind_mark.kind = Name::new("notes.other_kind");
    let mut bad_kind_plan = plan.clone();
    bad_kind_plan.marks = vec![bad_kind_mark.clone()];
    assert!(!bad_kind_plan.present(&shown, &[bad_kind_mark]));

    // Mark whose row was not shown fails even if committed.
    let mark_only_plan = Plan {
        recipe: Name::new("model.recipe.mark_only"),
        groups: Vec::new(),
        marks: vec![mark_note.clone()],
        work: Vec::new(),
    };
    assert!(!mark_only_plan.present(&shown[1..], &committed));

    // Stale revision for a group root fails (newer row cannot stand in for older revision).
    let mut stale_shown = shown.clone();
    stale_shown[0] = (k_note.clone(), r_note_v2);
    assert!(!plan.present(&stale_shown, &committed));

    // Missing per-part dependency fails.
    let no_dep_shown = vec![
        (k_note.clone(), r_note.clone()),
        (k_blob_owner.clone(), r_blob_owner.clone()),
        (k_work.clone(), r_work.clone()),
    ];
    assert!(!plan.present(&no_dep_shown, &committed));

    // Missing blob owner inside Joint fails.
    let no_blob_shown = vec![
        (k_note.clone(), r_note.clone()),
        (k_dep.clone(), r_dep.clone()),
        (k_work.clone(), r_work.clone()),
    ];
    assert!(!plan.present(&no_blob_shown, &committed));

    // Missing work dependency fails.
    let no_work_shown = vec![
        (k_note.clone(), r_note.clone()),
        (k_dep.clone(), r_dep.clone()),
        (k_blob_owner.clone(), r_blob_owner.clone()),
    ];
    assert!(!plan.present(&no_work_shown, &committed));
}

fn check_report_selection_and_window() {
    let k_a = RowKey::new(Name::new("notes.item"), b"a".to_vec());
    let r_a_v1 = test_row("notes.item", b"a-v1", "a1");
    let r_a_v2 = test_row("notes.item", b"a-v2", "a2");
    let k_b = RowKey::new(Name::new("notes.item"), b"b".to_vec());
    let r_b = test_row("notes.item", b"b-v1", "b1");
    let k_anc = RowKey::new(Name::new("notes.anc"), b"anc".to_vec());
    let r_anc = test_row("notes.anc", b"anc-body", "anc");
    let k_blob = RowKey::new(Name::new("files.blob"), b"f".to_vec());
    let r_blob = test_row("files.blob", b"blob-meta", "blob");

    let s_a1 = source_of(&k_a, &r_a_v1);
    let s_a2 = source_of(&k_a, &r_a_v2);
    let s_b = source_of(&k_b, &r_b);
    let s_anc = source_of(&k_anc, &r_anc);
    let s_blob = source_of(&k_blob, &r_blob);
    let h_blob = BlobHash::of(b"blob-data");

    // Producer part display order: "frame", "zeta", "alpha", "blobs" (non-alphabetical).
    let plan = Plan {
        recipe: Name::new("model.recipe.report"),
        groups: vec![
            Group {
                part: Name::new("frame"),
                occurrence: 0,
                root: Input::Fixed(0),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("zeta"),
                occurrence: 0,
                root: Input::Row(s_a1.clone()),
                dependencies: vec![Input::Row(s_anc.clone())],
            },
            Group {
                part: Name::new("zeta"),
                occurrence: 1,
                root: Input::Row(s_a1.clone()),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("alpha"),
                occurrence: 0,
                root: Input::Row(s_a1.clone()),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("zeta"),
                occurrence: 2,
                root: Input::Row(s_a2.clone()),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("zeta"),
                occurrence: 3,
                root: Input::Row(s_b.clone()),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("blobs"),
                occurrence: 0,
                root: Input::Blob {
                    owner: s_blob.clone(),
                    hash: h_blob,
                    range: ByteRange { from: 0, len: 4 },
                },
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("blobs"),
                occurrence: 1,
                root: Input::Blob {
                    owner: s_blob.clone(),
                    hash: h_blob,
                    range: ByteRange { from: 4, len: 5 },
                },
                dependencies: Vec::new(),
            },
        ],
        marks: Vec::new(),
        work: Vec::new(),
    };

    let mut report = Report::default();
    assert!(report.rungs.is_empty());

    // Out-of-range index returns None and appends nothing.
    assert!(report.record(&plan, &[(99, Reason::Outside)]).is_none());
    assert!(report.rungs.is_empty());

    // Rung 0: reject fixed(0), duplicate occurrences 1(Level) + 2(Outside) so Outside wins,
    // alpha(3, Level), zeta distinct rev 4(Level), and both blob chunks 6(Level) + 7(Outside).
    let first_choice = report
        .record(
            &plan,
            &[
                (7, Reason::Outside),
                (6, Reason::Level),
                (3, Reason::Level),
                (4, Reason::Level),
                (1, Reason::Level),
                (2, Reason::Outside),
                (0, Reason::Outside),
            ],
        )
        .expect("valid indices");
    assert_eq!(first_choice.plan(), &plan);
    assert_eq!(first_choice.indices(), &[5]);

    assert_eq!(
        report.rungs[0],
        vec![
            Total {
                part: Name::new("zeta"),
                reason: Reason::Outside,
                count: 1,
            },
            Total {
                part: Name::new("zeta"),
                reason: Reason::Level,
                count: 1,
            },
            Total {
                part: Name::new("alpha"),
                reason: Reason::Level,
                count: 1,
            },
            Total {
                part: Name::new("blobs"),
                reason: Reason::Outside,
                count: 1,
            },
        ]
    );

    // Out-of-range after rung 0 still leaves rungs unchanged.
    assert!(
        report
            .record(&plan, &[(1, Reason::Level), (8, Reason::Outside)])
            .is_none()
    );
    assert_eq!(report.rungs.len(), 1);

    // Rung 1: clean pass appends empty rung; surviving indices exclude fixed group 0.
    let second_choice = report.record(&plan, &[]).expect("empty rejection valid");
    assert_eq!(second_choice.indices(), &[1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(report.rungs.len(), 2);
    assert!(report.rungs[1].is_empty());

    // Check Report JSON object shape and round-trip.
    let json_val = serde_json::to_value(&report).expect("report serializes to json");
    let expected_json = serde_json::json!({
        "rungs": [
            [
                { "part": Name::new("zeta"), "reason": Reason::Outside, "count": 1u64 },
                { "part": Name::new("zeta"), "reason": Reason::Level, "count": 1u64 },
                { "part": Name::new("alpha"), "reason": Reason::Level, "count": 1u64 },
                { "part": Name::new("blobs"), "reason": Reason::Outside, "count": 1u64 },
            ],
            [],
        ]
    });
    assert_eq!(json_val, expected_json);
    let report_bytes = postcard::to_allocvec(&report).expect("report postcard encodes");
    let report_back: Report = postcard::from_bytes(&report_bytes).expect("report postcard decodes");
    assert_eq!(report_back, report);

    // Selection::finish runs attempt when payload survives and retains selection handle.
    let ran = Cell::new(false);
    let outcome = first_choice.finish(report.clone(), |picked| {
        ran.set(true);
        picked.indices().to_vec()
    });
    assert!(ran.get());
    match outcome {
        Window::Outcome {
            answer,
            report: out_report,
            selection,
        } => {
            assert_eq!(answer, vec![5]);
            assert_eq!(out_report, report);
            assert_eq!(selection.expect("local selection").indices(), &[5]);
        }
        other => panic!("expected Outcome, got {other:?}"),
    }

    // All payload rejected (leaving only Fixed group 0) -> NoSend without calling attempt.
    let mut all_out = Report::default();
    let empty_choice = all_out
        .record(
            &plan,
            &[
                (1, Reason::Outside),
                (2, Reason::Outside),
                (3, Reason::Outside),
                (4, Reason::Outside),
                (5, Reason::Outside),
                (6, Reason::Outside),
                (7, Reason::Outside),
            ],
        )
        .expect("all payload rejected");
    assert!(empty_choice.indices().is_empty());
    let attempt_ran = Cell::new(false);
    let no_send = empty_choice.finish(all_out.clone(), |_| {
        attempt_ran.set(true);
        42u32
    });
    assert!(!attempt_ran.get(), "attempt must never run on no-send");
    assert_eq!(no_send, Window::NoSend(all_out));

    // Fixed-only plan alone cannot make a request even with zero rejections.
    let fixed_only = Plan {
        recipe: Name::new("model.recipe.fixed_only"),
        groups: vec![
            Group {
                part: Name::new("frame"),
                occurrence: 0,
                root: Input::Fixed(0),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("frame"),
                occurrence: 1,
                root: Input::Joint(vec![Input::Fixed(1), Input::Fixed(2)]),
                dependencies: Vec::new(),
            },
        ],
        marks: Vec::new(),
        work: Vec::new(),
    };
    let mut fixed_report = Report::default();
    let fixed_choice = fixed_report.record(&fixed_only, &[]).expect("valid");
    assert!(fixed_choice.indices().is_empty());
    assert_eq!(
        fixed_choice.finish(fixed_report.clone(), |_| panic!("fixed alone cannot send")),
        Window::NoSend(fixed_report)
    );
}

fn check_traits_defaults_and_codec() {
    for mode in [WaitMode::Ordinary, WaitMode::Immediate] {
        match mode {
            WaitMode::Ordinary | WaitMode::Immediate => {}
        }
    }

    let k_note = RowKey::new(Name::new("notes.entry"), b"n1".to_vec());
    let r_note = test_row("notes.entry", b"hello", "n1");
    let s_note = source_of(&k_note, &r_note);

    let plan = Plan {
        recipe: Name::new("model.recipe.codec"),
        groups: vec![
            Group {
                part: Name::new("frame"),
                occurrence: 0,
                root: Input::Fixed(0),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("notes"),
                occurrence: 0,
                root: Input::Row(s_note.clone()),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("prompt"),
                occurrence: 0,
                root: Input::Ingress(0),
                dependencies: Vec::new(),
            },
        ],
        marks: Vec::new(),
        work: Vec::new(),
    };

    // Default absent capability fails closed via &dyn CoreCalls and &dyn CompiledBody.
    let fail_core = FailClosedCore::new();
    let core_dyn: &dyn CoreCalls = &fail_core;
    let verb = Name::new("model.generate");
    let port_call = PortCall::new(Name::new("model.slot"), Name::new("serve"));
    let env = BoundEnvelope::of_row(k_note.clone(), r_note.version(), test_id("acct"));

    assert_eq!(
        core_dyn.call_window(&verb, b"req", &plan, WaitMode::Ordinary),
        Window::Unavailable
    );
    assert_eq!(
        core_dyn.call_window(&verb, b"req", &plan, WaitMode::Immediate),
        Window::Unavailable
    );
    assert_eq!(
        core_dyn.fill_window(&port_call, b"req", Some(&env), &plan, WaitMode::Ordinary),
        Window::Unavailable
    );
    assert_eq!(
        core_dyn.fill_window(&port_call, b"req", Some(&env), &plan, WaitMode::Immediate),
        Window::Unavailable
    );
    assert_eq!(core_dyn.preview_window(&verb, b"req", &plan), None);
    assert_eq!(fail_core.verb_calls.get(), 0);
    assert_eq!(fail_core.port_calls.get(), 0);

    // Shorter local Plan borrow against outer &dyn CoreCalls compiles and fails closed.
    let check_local_plan = |core: &dyn CoreCalls| {
        let local_plan = plan.clone();
        assert_eq!(
            core.call_window(&verb, b"req", &local_plan, WaitMode::Ordinary),
            Window::Unavailable
        );
    };
    check_local_plan(core_dyn);

    let default_body = DefaultBody;
    let default_body_dyn: &dyn CompiledBody = &default_body;
    assert!(default_body_dyn.window_codec().is_none());

    // Scripted stand-in CoreCalls via &dyn CoreCalls covers Outcome, Held, NoSend,
    // ImmediateUnavailable, and preview.
    let live_core = ScriptedWindowCore {
        memory: StubMemory,
        rejected: vec![(1, Reason::Level)],
        immediate_blocks: true,
        held_call: false,
        preview_effects: Cell::new(0),
    };
    let live_dyn: &dyn CoreCalls = &live_core;
    assert_eq!(
        live_dyn.call_window(&verb, b"in", &plan, WaitMode::Immediate),
        Window::ImmediateUnavailable
    );
    assert_eq!(
        live_dyn.fill_window(&port_call, b"in", Some(&env), &plan, WaitMode::Immediate),
        Window::ImmediateUnavailable
    );
    match live_dyn.call_window(&verb, b"in", &plan, WaitMode::Ordinary) {
        Window::Outcome {
            answer: InnerCall::Done(bytes),
            report,
            selection,
        } => {
            assert_eq!(bytes, b"in\x01");
            assert_eq!(report.rungs.len(), 1);
            assert_eq!(selection.expect("selection").indices(), &[2]);
        }
        other => panic!("expected Done outcome, got {other:?}"),
    }
    match live_dyn.fill_window(&port_call, b"req", Some(&env), &plan, WaitMode::Ordinary) {
        Window::Outcome {
            answer: PortAnswer::Answered(bytes),
            report,
            selection,
        } => {
            assert_eq!(bytes, b"req\x01");
            assert_eq!(report.rungs.len(), 1);
            assert_eq!(selection.expect("selection").indices(), &[2]);
        }
        other => panic!("expected Answered outcome, got {other:?}"),
    }
    let preview = live_dyn
        .preview_window(&verb, b"in", &plan)
        .expect("preview report");
    assert_eq!(preview.rungs.len(), 1);
    assert_eq!(live_core.preview_effects.get(), 0);

    let held_core = ScriptedWindowCore {
        memory: StubMemory,
        rejected: Vec::new(),
        immediate_blocks: false,
        held_call: true,
        preview_effects: Cell::new(0),
    };
    let held_dyn: &dyn CoreCalls = &held_core;
    match held_dyn.call_window(&verb, b"in", &plan, WaitMode::Ordinary) {
        Window::Outcome {
            answer: InnerCall::Held(held),
            ..
        } => assert_eq!(held, HeldAct(test_id("held.inner"))),
        other => panic!("expected Held outcome, got {other:?}"),
    }

    // CompiledBody::window_codec and WindowCodec via &dyn WindowCodec.
    let codec_body = CodecBody {
        codec: PureCodec {
            recipe: Name::new("model.recipe.codec"),
        },
    };
    let body_dyn: &dyn CompiledBody = &codec_body;
    let codec: &dyn WindowCodec = body_dyn.window_codec().expect("codec provided");

    let place = Place::whole_world(test_id("world.primary"));
    let k_offer = RowKey::new(Name::new("model.offer"), b"offer-1".to_vec());
    let r_offer = test_row("model.offer", b"offer-row", "offer");
    let k_provider = RowKey::new(Name::new("model.provider"), b"prov-1".to_vec());
    let r_provider = test_row("model.provider", b"prov-row", "prov");
    let k_model = RowKey::new(Name::new("model.entry"), b"mod-1".to_vec());
    let r_model = test_row("model.entry", b"model-row", "mod");
    let k_report = RowKey::new(Name::new("model.report"), b"partial_report-1".to_vec());
    let r_report = test_row("model.report", b"partial_report-row", "partial_report");
    let k_turn = RowKey::new(Name::new("model.turn"), b"turn-1".to_vec());
    let r_turn = test_row("model.turn", b"turn-row", "turn");

    let catalogue = vec![
        (k_offer.clone(), r_offer.clone()),
        (k_provider.clone(), r_provider.clone()),
        (k_model.clone(), r_model.clone()),
        (k_report.clone(), r_report.clone()),
        (k_turn.clone(), r_turn.clone()),
    ];
    let facts = codec
        .resolve(&place, b"ask", &catalogue)
        .expect("facts resolve");
    assert_eq!(
        facts,
        Facts {
            offer: source_of(&k_offer, &r_offer),
            provider: source_of(&k_provider, &r_provider),
            model: source_of(&k_model, &r_model),
            report: Some(source_of(&k_report, &r_report)),
            turn: Some(source_of(&k_turn, &r_turn)),
        }
    );
    assert!(codec.resolve(&place, b"", &catalogue).is_none());

    let values = vec![
        (Input::Fixed(0), b"SYS".to_vec()),
        (Input::Row(s_note.clone()), b"note-text".to_vec()),
        (Input::Ingress(0), b"user-ask".to_vec()),
    ];
    assert!(codec.validate(&plan, &values, b"SYS|note-text|user-ask"));
    assert!(!codec.validate(&plan, &values, b"SYS|note-text|user-ask|extra"));
    assert!(!codec.validate(&plan, &values[..2], b"SYS|note-text|user-ask"));

    let mut conflicting = values.clone();
    conflicting.push((Input::Ingress(0), b"tampered".to_vec()));
    assert!(!codec.validate(&plan, &conflicting, b"SYS|note-text|user-ask"));

    let fixed_only = Plan {
        recipe: Name::new("model.recipe.codec"),
        groups: vec![Group {
            part: Name::new("frame"),
            occurrence: 0,
            root: Input::Fixed(0),
            dependencies: Vec::new(),
        }],
        marks: Vec::new(),
        work: Vec::new(),
    };
    assert!(!codec.validate(&fixed_only, &values, b"SYS"));

    let mut partial_report = Report::default();
    let picked = partial_report
        .record(&plan, &[(1, Reason::Outside)])
        .expect("record");
    assert_eq!(
        codec.project(&picked, &values).as_deref(),
        Some(b"SYS|user-ask".as_slice())
    );
}

fn check_existing_frames_round_trip() {
    let place = Place::whole_world(test_id("world.frame"));
    let person = test_id("person.frame");
    let payer = test_id("payer.frame");
    let bind_key = RowKey::new(Name::new("notes.entry"), b"bound-1".to_vec());

    // ActInput exact positional postcard layout:
    // (place, audience, payer, amount, args, recipients, binds).
    let act_input = ActInput {
        place: Some(place),
        audience: vec![Audience::Person(person)],
        payer: Some(payer),
        amount: Some(250),
        args: b"payload-bytes".to_vec(),
        recipients: vec![Recipient {
            role: RecipientRole::To,
            address: "user@example.invalid".to_string(),
        }],
        binds: vec![bind_key.clone()],
    };
    let act_bytes = act_input.encode();
    let positional_act = postcard::to_allocvec(&(
        act_input.place,
        &act_input.audience,
        act_input.payer,
        act_input.amount,
        &act_input.args,
        &act_input.recipients,
        &act_input.binds,
    ))
    .expect("positional tuple encodes");
    assert_eq!(act_bytes, positional_act);
    let act_decoded: ActInput = postcard::from_bytes(&act_bytes).expect("ActInput decodes");
    assert_eq!(act_decoded, act_input);

    let default_act = ActInput::default();
    let default_bytes = default_act.encode();
    assert_eq!(
        postcard::from_bytes::<ActInput>(&default_bytes).expect("default ActInput decodes"),
        default_act
    );

    // PortCall exact positional postcard layout:
    // (port, operation, filler, at, until).
    let port_call = PortCall::new(Name::new("model.slot"), Name::new("serve"))
        .filled_by(Name::new("pack.wire"))
        .at(place)
        .until(Moment(1_700_000_005_000));
    let port_bytes = postcard::to_allocvec(&port_call).expect("PortCall encodes");
    let positional_port = postcard::to_allocvec(&(
        &port_call.port,
        &port_call.operation,
        &port_call.filler,
        port_call.at,
        port_call.until,
    ))
    .expect("positional PortCall tuple encodes");
    assert_eq!(port_bytes, positional_port);
    let port_decoded: PortCall = postcard::from_bytes(&port_bytes).expect("PortCall decodes");
    assert_eq!(port_decoded, port_call);
}

#[test]
fn model_window_source_contract() {
    check_plan_inputs_and_presentation();
    check_report_selection_and_window();
    check_traits_defaults_and_codec();
    check_existing_frames_round_trip();
}

#[test]
fn joint_root_strips_fixed_scaffolding() {
    let k_a = RowKey::new(Name::new("notes.item"), b"joint-a".to_vec());
    let r_a = test_row("notes.item", b"joint-a-body", "joint-a");
    let s_a = source_of(&k_a, &r_a);

    let k_b = RowKey::new(Name::new("notes.item"), b"joint-b".to_vec());
    let r_b = test_row("notes.item", b"joint-b-body", "joint-b");
    let s_b = source_of(&k_b, &r_b);

    let plan = Plan {
        recipe: Name::new("model.recipe.joint_root"),
        groups: vec![
            Group {
                part: Name::new("frame"),
                occurrence: 0,
                root: Input::Fixed(0),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("notes"),
                occurrence: 0,
                root: Input::Joint(vec![Input::Fixed(0), Input::Row(s_a.clone())]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("frame"),
                occurrence: 1,
                root: Input::Joint(vec![Input::Fixed(10), Input::Joint(vec![Input::Fixed(11)])]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("notes"),
                occurrence: 1,
                root: Input::Joint(vec![Input::Fixed(1), Input::Row(s_a.clone())]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("notes"),
                occurrence: 2,
                root: Input::Row(s_a.clone()),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("notes"),
                occurrence: 3,
                root: Input::Joint(vec![
                    Input::Fixed(2),
                    Input::Joint(vec![Input::Fixed(3), Input::Row(s_a.clone())]),
                ]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("frame"),
                occurrence: 2,
                root: Input::Joint(Vec::new()),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("notes"),
                occurrence: 4,
                root: Input::Row(s_b.clone()),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("notes"),
                occurrence: 5,
                root: Input::Joint(vec![Input::Fixed(4), Input::Row(s_b.clone())]),
                dependencies: Vec::new(),
            },
        ],
        marks: Vec::new(),
        work: Vec::new(),
    };

    // Joint([Fixed(0), Row(s)]) rejected Level + Joint([Fixed(1), Row(s)]) rejected Outside
    // in the same part -> ONLY Outside 1 (zero Level entry), original surviving indices kept.
    let mut mixed = Report::default();
    let mixed_sel = mixed
        .record(
            &plan,
            &[
                (0, Reason::Outside),
                (1, Reason::Level),
                (2, Reason::Outside),
                (3, Reason::Outside),
                (6, Reason::Level),
            ],
        )
        .expect("mixed record");
    assert_eq!(
        mixed.rungs,
        vec![vec![Total {
            part: Name::new("notes"),
            reason: Reason::Outside,
            count: 1,
        }]]
    );
    assert_eq!(mixed_sel.indices(), &[4, 5, 7, 8]);

    // Joint([Fixed(0), Row(s)]) rejected Level + Joint([Fixed(1), Row(s)]) rejected Level
    // -> ONLY Level 1, original surviving indices kept.
    let mut both_level = Report::default();
    let both_level_sel = both_level
        .record(&plan, &[(1, Reason::Level), (3, Reason::Level)])
        .expect("both level record");
    assert_eq!(
        both_level.rungs,
        vec![vec![Total {
            part: Name::new("notes"),
            reason: Reason::Level,
            count: 1,
        }]]
    );
    assert_eq!(both_level_sel.indices(), &[4, 5, 7, 8]);

    // Combined with bare Row(s) and nested Joint([Fixed, Joint([Fixed, Row(s)])]):
    // all Level -> ONLY Level 1; bare Row(s) Outside -> ONLY Outside 1.
    let mut with_bare = Report::default();
    let sel_level = with_bare
        .record(
            &plan,
            &[
                (1, Reason::Level),
                (3, Reason::Level),
                (4, Reason::Level),
                (5, Reason::Level),
            ],
        )
        .expect("combined level record");
    assert_eq!(sel_level.indices(), &[7, 8]);
    let sel_outside = with_bare
        .record(
            &plan,
            &[
                (1, Reason::Level),
                (3, Reason::Level),
                (4, Reason::Outside),
                (5, Reason::Level),
            ],
        )
        .expect("combined outside record");
    assert_eq!(sel_outside.indices(), &[7, 8]);
    assert_eq!(
        with_bare.rungs,
        vec![
            vec![Total {
                part: Name::new("notes"),
                reason: Reason::Level,
                count: 1,
            }],
            vec![Total {
                part: Name::new("notes"),
                reason: Reason::Outside,
                count: 1,
            }],
        ]
    );

    // Multi-source Joint ignores Fixed scaffolding and nested Joint boundaries, while staying
    // distinct from a single-source root.
    let combo_plan = Plan {
        recipe: Name::new("model.recipe.joint_combo"),
        groups: vec![
            Group {
                part: Name::new("combo"),
                occurrence: 0,
                root: Input::Joint(vec![
                    Input::Fixed(0),
                    Input::Row(s_a.clone()),
                    Input::Row(s_b.clone()),
                ]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("combo"),
                occurrence: 1,
                root: Input::Joint(vec![
                    Input::Row(s_a.clone()),
                    Input::Fixed(1),
                    Input::Joint(vec![Input::Fixed(2), Input::Row(s_b.clone())]),
                ]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("combo"),
                occurrence: 2,
                root: Input::Joint(vec![Input::Fixed(3), Input::Row(s_a.clone())]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("combo"),
                occurrence: 3,
                root: Input::Row(s_b),
                dependencies: Vec::new(),
            },
        ],
        marks: Vec::new(),
        work: Vec::new(),
    };
    let mut combo_report = Report::default();
    let combo_sel = combo_report
        .record(
            &combo_plan,
            &[(0, Reason::Level), (1, Reason::Outside), (2, Reason::Level)],
        )
        .expect("combo record");
    assert_eq!(combo_sel.indices(), &[3]);
    assert_eq!(
        combo_report.rungs,
        vec![vec![
            Total {
                part: Name::new("combo"),
                reason: Reason::Outside,
                count: 1,
            },
            Total {
                part: Name::new("combo"),
                reason: Reason::Level,
                count: 1,
            },
        ]]
    );
}

#[test]
fn joint_root_keeps_order_and_repetitions() {
    let k_a = RowKey::new(Name::new("notes.item"), b"order-a".to_vec());
    let r_a = test_row("notes.item", b"order-a-body", "order-a");
    let s_a = source_of(&k_a, &r_a);

    let k_b = RowKey::new(Name::new("notes.item"), b"order-b".to_vec());
    let r_b = test_row("notes.item", b"order-b-body", "order-b");
    let s_b = source_of(&k_b, &r_b);

    // Distinct orderings Joint([Row(A), Row(B)]) and Joint([Row(B), Row(A)]) in one part stay
    // distinct roots in rung totals.
    let order_plan = Plan {
        recipe: Name::new("model.recipe.joint_order"),
        groups: vec![
            Group {
                part: Name::new("ordered"),
                occurrence: 0,
                root: Input::Joint(vec![Input::Row(s_a.clone()), Input::Row(s_b.clone())]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("ordered"),
                occurrence: 1,
                root: Input::Joint(vec![Input::Row(s_b.clone()), Input::Row(s_a.clone())]),
                dependencies: Vec::new(),
            },
        ],
        marks: Vec::new(),
        work: Vec::new(),
    };

    let mut order_report = Report::default();
    let order_mixed = order_report
        .record(&order_plan, &[(0, Reason::Level), (1, Reason::Outside)])
        .expect("order mixed record");
    assert!(order_mixed.indices().is_empty());
    let order_both_level = order_report
        .record(&order_plan, &[(0, Reason::Level), (1, Reason::Level)])
        .expect("order level record");
    assert!(order_both_level.indices().is_empty());
    assert_eq!(
        order_report.rungs,
        vec![
            vec![
                Total {
                    part: Name::new("ordered"),
                    reason: Reason::Outside,
                    count: 1,
                },
                Total {
                    part: Name::new("ordered"),
                    reason: Reason::Level,
                    count: 1,
                },
            ],
            vec![Total {
                part: Name::new("ordered"),
                reason: Reason::Level,
                count: 2,
            }],
        ]
    );

    // Repetitions stay distinct from bare singletons and shorter sequences, while Fixed stripping
    // and nested Joint flattening still merge identical normalized sequences.
    let repeat_plan = Plan {
        recipe: Name::new("model.recipe.joint_repeat"),
        groups: vec![
            Group {
                part: Name::new("repeated"),
                occurrence: 0,
                root: Input::Joint(vec![Input::Row(s_a.clone()), Input::Row(s_a.clone())]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("repeated"),
                occurrence: 1,
                root: Input::Row(s_a.clone()),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("repeated"),
                occurrence: 2,
                root: Input::Joint(vec![
                    Input::Row(s_a.clone()),
                    Input::Fixed(0),
                    Input::Joint(vec![Input::Row(s_a.clone())]),
                ]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("repeated"),
                occurrence: 3,
                root: Input::Joint(vec![
                    Input::Row(s_a.clone()),
                    Input::Row(s_b.clone()),
                    Input::Row(s_a.clone()),
                ]),
                dependencies: Vec::new(),
            },
            Group {
                part: Name::new("repeated"),
                occurrence: 4,
                root: Input::Joint(vec![Input::Row(s_a), Input::Row(s_b)]),
                dependencies: Vec::new(),
            },
        ],
        marks: Vec::new(),
        work: Vec::new(),
    };

    let mut repeat_report = Report::default();
    let rep_mixed = repeat_report
        .record(&repeat_plan, &[(0, Reason::Level), (1, Reason::Outside)])
        .expect("repeat mixed record");
    assert_eq!(rep_mixed.indices(), &[2, 3, 4]);
    let rep_both_level = repeat_report
        .record(&repeat_plan, &[(0, Reason::Level), (1, Reason::Level)])
        .expect("repeat level record");
    assert_eq!(rep_both_level.indices(), &[2, 3, 4]);
    let rep_same_normalized = repeat_report
        .record(&repeat_plan, &[(0, Reason::Level), (2, Reason::Outside)])
        .expect("repeat normalized merge record");
    assert_eq!(rep_same_normalized.indices(), &[1, 3, 4]);
    let rep_extra_occurrence = repeat_report
        .record(&repeat_plan, &[(3, Reason::Level), (4, Reason::Outside)])
        .expect("repeat extra occurrence record");
    assert_eq!(rep_extra_occurrence.indices(), &[0, 1, 2]);
    assert_eq!(
        repeat_report.rungs,
        vec![
            vec![
                Total {
                    part: Name::new("repeated"),
                    reason: Reason::Outside,
                    count: 1,
                },
                Total {
                    part: Name::new("repeated"),
                    reason: Reason::Level,
                    count: 1,
                },
            ],
            vec![Total {
                part: Name::new("repeated"),
                reason: Reason::Level,
                count: 2,
            }],
            vec![Total {
                part: Name::new("repeated"),
                reason: Reason::Outside,
                count: 1,
            }],
            vec![
                Total {
                    part: Name::new("repeated"),
                    reason: Reason::Outside,
                    count: 1,
                },
                Total {
                    part: Name::new("repeated"),
                    reason: Reason::Level,
                    count: 1,
                },
            ],
        ]
    );
}
