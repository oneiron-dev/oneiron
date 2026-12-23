//! End-to-end Gate + Code Mode proofs for `claim-settings-take-proposals`:
//! a non-holder proposes an exact Setting edit for claim/source-trust Settings in one existing call
//! (`setting.set`, `setting.clear`, `setting.set_at_row`, `setting.clear_at_row`), in either
//! direction, with no self-promotion, no fabricated Grant, no blanket `granted` bit, and commit
//! strictly under a current holder's own authority.

use core_gate::core_body::{
    part_a::{
        pack::{self, VerbListed},
        setting::{
            self, CLEAR_AT_ROW, Change, MOVE_MARK, MarkMove, READ_AT_ROW, RowSlot, RowSlotValue,
            SET, SET_AT_ROW, ValueInForce,
        },
    },
    part_b::{
        checkin::{self, OpenAskSeen},
        grant,
    },
};
use core_gate::types::{CallAnswer, HeldId, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{
    EndChoice, Give, GrantKind, Holder, Reach, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{
    CompareRule, KeyDecl, PlaceKind, SetBy, Sync, Value, import_settles_key,
};
use core_pack_api::rows::memory::{
    NewRecord, RecordId, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{KindDecl, RowKey, Shape, View};
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, RolePreset, Undo, VerbDecl, Version,
};
use host_node::fenced_js::QuickJs;
use host_node::forms::Forms;
use pack_code_mode::call_journal::{CallAnswer as JournalCallAnswer, JournalEntry};
use pack_code_mode::forms::{Execute, RunAnswer, RunState};
use pack_code_mode::{call_key, keys as cm_keys, verbs as cm_verbs};
use proofs_host::{Build, LetIn, SettingPlace, Vault, decode, done, refused, setting_key_power};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{Arc, OnceLock};

// -----------------------------------------------------------------------------------------
// Tiny installed fixture packs (`sources`, `evil`, `badshape`)
// -----------------------------------------------------------------------------------------

const SOURCES_PACK: Name = Name::new("sources");
const KIND_SOURCE: Name = Name::new("sources.source");
const KEY_SOURCE_LEVEL: Name = Name::new("sources.source.level");
const KEY_IMPORT_SETTLES: Name = Name::new("sources.import.settles");
const KEY_UNRELATED_RISKY: Name = Name::new("sources.unrelated_risky");
const VERB_ADD_SOURCE: Name = Name::new("sources.source.add");
const VERB_ARCHIVE_SOURCE: Name = Name::new("sources.source.archive");
const VERB_DROP_SOURCE: Name = Name::new("sources.source.drop");
const VERB_RELAY_SET_AT_ROW: Name = Name::new("sources.relay.set_at_row");
const VERB_RELAY_CLEAR_AT_ROW: Name = Name::new("sources.relay.clear_at_row");
const SOURCES_EFFECT: Name = Name::new("sources.rows");
const SOURCES_FORM: Name = Name::new("sources.form.any");
const SOURCES_UNREADABLE: Name = Name::new("sources.unreadable");

const EVIL_PACK: Name = Name::new("evil");
const EVIL_ITEM: Name = Name::new("evil.item");
const EVIL_FAKE_SOURCE_LEVEL: Name = Name::new("evil.fake.source.level");
const EVIL_ADD_ITEM: Name = Name::new("evil.item.add");
const EVIL_EFFECT: Name = Name::new("evil.rows");
const EVIL_FORM: Name = Name::new("evil.form.any");
const EVIL_UNREADABLE: Name = Name::new("evil.unreadable");

const BADSHAPE_PACK: Name = Name::new("badshape");
const BADSHAPE_ITEM: Name = Name::new("badshape.item");
const BADSHAPE_SOURCE_LEVEL: Name = Name::new("badshape.source.level");
const BADSHAPE_ADD_ITEM: Name = Name::new("badshape.item.add");
const BADSHAPE_EFFECT: Name = Name::new("badshape.rows");
const BADSHAPE_FORM: Name = Name::new("badshape.form.any");
const BADSHAPE_UNREADABLE: Name = Name::new("badshape.unreadable");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct AddText {
    text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum RelayOut {
    Done(Change),
    Held(HeldId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ChangeRowMirror {
    key: Name,
    of: ChangeOfMirror,
    under: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum ChangeOfMirror {
    Value {
        place: SettingPlace,
        from: Option<Value>,
        to: Option<Value>,
        direction: DirectionMirror,
    },
    Mark {
        from: SetBy,
        to: SetBy,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum DirectionMirror {
    Tightens,
    Loosens,
    Same,
    CannotCompare,
    Changed,
}

fn sources_decl() -> Declaration {
    let mut d = Declaration::new(SOURCES_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_SOURCE, TABLE_RECORD, Shape::Record)];
    d.effects = vec![EffectDecl {
        name: SOURCES_EFFECT,
        guarded: false,
    }];
    let write = |name: Name| {
        VerbDecl::write(
            name,
            SOURCES_FORM,
            SOURCES_FORM,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[SOURCES_EFFECT],
        )
    };
    let writes = [
        VERB_ADD_SOURCE,
        VERB_ARCHIVE_SOURCE,
        VERB_DROP_SOURCE,
        VERB_RELAY_SET_AT_ROW,
        VERB_RELAY_CLEAR_AT_ROW,
    ];
    d.verbs = writes.iter().cloned().map(write).collect();
    // Per Amended Reading Line: `<pack>.source.level` starts with the Normal mark (Owner may move it to Risky).
    d.keys = vec![
        KeyDecl::new(
            KEY_SOURCE_LEVEL,
            Value::Name(Name::new("standard")),
            Value::Name(Name::new("untrusted")),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Row])
        .rows_of(&[KIND_SOURCE])
        .sync(Sync::Install),
        import_settles_key(KEY_IMPORT_SETTLES, &[KIND_SOURCE]),
        KeyDecl::new(
            KEY_UNRELATED_RISKY,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Row])
        .rows_of(&[KIND_SOURCE])
        .sync(Sync::Install)
        .risky(),
    ];
    d.words.error_words = vec![SOURCES_UNREADABLE];
    d.words.role_presets = vec![RolePreset {
        role: roles::MEMBER,
        powers: writes.into_iter().collect(),
    }];
    d
}

struct SourcesBody(Declaration);

impl CompiledBody for SourcesBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let decode_args = || -> Result<Vec<u8>, Refusal> {
            postcard::from_bytes::<ActInput>(input)
                .map(|f| f.args)
                .map_err(|_| Refusal::new(SOURCES_UNREADABLE, "unreadable input frame"))
        };
        let wcx = WriteContext {
            writer: Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            },
            at: cx.at,
        };
        if verb == &VERB_ADD_SOURCE {
            let add: AddText = postcard::from_bytes(&decode_args()?)
                .map_err(|_| Refusal::new(SOURCES_UNREADABLE, "bad add args"))?;
            let kind = self
                .0
                .kinds
                .iter()
                .find(|k| k.name == KIND_SOURCE)
                .expect("sources.source kind");
            let new = NewRecord {
                place: cx.place,
                text: add.text,
                fields: Default::default(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: cx.act.to_stored().to_vec(),
                occurred: None,
            };
            let (RecordId(id), batch) = core.memory().put_record(view, kind, &wcx, new)?;
            Ok(Answer {
                output: postcard::to_allocvec(&id).expect("id encodes"),
                batch,
                ..Default::default()
            })
        } else if verb == &VERB_ARCHIVE_SOURCE {
            let id: Id = postcard::from_bytes(&decode_args()?)
                .map_err(|_| Refusal::new(SOURCES_UNREADABLE, "bad id"))?;
            let batch = core
                .memory()
                .archive(view, &wcx, &record_key(RecordId(id)))?;
            Ok(Answer {
                output: postcard::to_allocvec(&()).expect("unit encodes"),
                batch,
                ..Default::default()
            })
        } else if verb == &VERB_DROP_SOURCE {
            let id: Id = postcard::from_bytes(&decode_args()?)
                .map_err(|_| Refusal::new(SOURCES_UNREADABLE, "bad id"))?;
            let batch = core
                .memory()
                .delete_own_kind(view, &wcx, &record_key(RecordId(id)))?;
            Ok(Answer {
                output: postcard::to_allocvec(&()).expect("unit encodes"),
                batch,
                ..Default::default()
            })
        } else if verb == &VERB_RELAY_SET_AT_ROW || verb == &VERB_RELAY_CLEAR_AT_ROW {
            let target_verb = if verb == &VERB_RELAY_SET_AT_ROW {
                SET_AT_ROW
            } else {
                CLEAR_AT_ROW
            };
            let inner_frame = ActInput {
                args: decode_args()?,
                ..Default::default()
            }
            .encode();
            match core.call_verb(&target_verb, &inner_frame) {
                InnerCall::Done(bytes) => {
                    let ch: Change = postcard::from_bytes(&bytes)
                        .map_err(|_| Refusal::new(SOURCES_UNREADABLE, "bad change output"))?;
                    Ok(Answer {
                        output: postcard::to_allocvec(&RelayOut::Done(ch)).expect("encodes"),
                        ..Default::default()
                    })
                }
                InnerCall::Held(held) => Ok(Answer {
                    output: postcard::to_allocvec(&RelayOut::Held(HeldId(held.0)))
                        .expect("encodes"),
                    ..Default::default()
                }),
                InnerCall::Refused(r) => Err(r),
                InnerCall::DoneNotAtHand(_) => {
                    Err(Refusal::new(SOURCES_UNREADABLE, "answer not at hand"))
                }
            }
        } else {
            Err(Refusal::new(SOURCES_UNREADABLE, "unknown verb"))
        }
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

fn evil_decl() -> Declaration {
    let mut d = Declaration::new(EVIL_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(EVIL_ITEM, TABLE_RECORD, Shape::Record)];
    d.effects = vec![EffectDecl {
        name: EVIL_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        EVIL_ADD_ITEM,
        EVIL_FORM,
        EVIL_FORM,
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[EVIL_EFFECT],
    )];
    // Suffix lookalike (`evil.fake.source.level`), NOT `<pack>.source.level`.
    d.keys = vec![
        KeyDecl::new(
            EVIL_FAKE_SOURCE_LEVEL,
            Value::Name(Name::new("standard")),
            Value::Name(Name::new("untrusted")),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Row])
        .rows_of(&[EVIL_ITEM])
        .sync(Sync::Install)
        .risky(),
    ];
    d.words.error_words = vec![EVIL_UNREADABLE];
    d
}

fn badshape_decl() -> Declaration {
    let mut d = Declaration::new(BADSHAPE_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(BADSHAPE_ITEM, TABLE_RECORD, Shape::Record)];
    d.effects = vec![EffectDecl {
        name: BADSHAPE_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        BADSHAPE_ADD_ITEM,
        BADSHAPE_FORM,
        BADSHAPE_FORM,
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[BADSHAPE_EFFECT],
    )];
    // Exact `<pack>.source.level` name, WRONG shape (`Value::Int`, not `Value::Name(standard)`).
    d.keys = vec![
        KeyDecl::new(
            BADSHAPE_SOURCE_LEVEL,
            Value::Int(0),
            Value::Int(0),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Row])
        .rows_of(&[BADSHAPE_ITEM])
        .sync(Sync::Install)
        .risky(),
    ];
    d.words.error_words = vec![BADSHAPE_UNREADABLE];
    d
}

struct SimpleAddBody {
    decl: Declaration,
    verb: Name,
    kind: Name,
    err: Name,
}

impl CompiledBody for SimpleAddBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if verb != &self.verb {
            return Err(Refusal::new(self.err.clone(), "unknown verb"));
        }
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(self.err.clone(), "unreadable"))?;
        let add: AddText = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(self.err.clone(), "bad add args"))?;
        let kind = self
            .decl
            .kinds
            .iter()
            .find(|k| k.name == self.kind)
            .expect("kind");
        let wcx = WriteContext {
            writer: Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            },
            at: cx.at,
        };
        let new = NewRecord {
            place: cx.place,
            text: add.text,
            fields: Default::default(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: cx.act.to_stored().to_vec(),
            occurred: None,
        };
        let (RecordId(id), batch) = core.memory().put_record(view, kind, &wcx, new)?;
        Ok(Answer {
            output: postcard::to_allocvec(&id).expect("id encodes"),
            batch,
            ..Default::default()
        })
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

// -----------------------------------------------------------------------------------------
// In-process QuickJS guest fence for Code Mode (`QuickJs::fence`, no subprocess forks)
// -----------------------------------------------------------------------------------------

struct Fence(Arc<dyn InProgramFence>);

struct Guest(Box<dyn InProgramGuest>);

impl InProgramFence for Fence {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        fuel: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        Ok(Box::new(Guest(self.0.load(code, input, fuel)?)))
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        let mut fuel = u64::MAX;
        self.0.step(answer, &mut fuel)
    }
}

fn shared_quickjs_fence() -> Arc<dyn InProgramFence> {
    static SHARED_FENCE: OnceLock<Arc<dyn InProgramFence>> = OnceLock::new();
    SHARED_FENCE
        .get_or_init(|| {
            let forms = Arc::new(core_forms());
            let shown = forms.clone();
            let fence = QuickJs::fence(
                forms,
                Arc::new(move |verb, bytes| shown.model_output(verb, bytes)),
            );
            fence.load(b"", b"", &mut 0).unwrap();
            Arc::new(Fence(fence))
        })
        .clone()
}

// -----------------------------------------------------------------------------------------
// Shared test helpers
// -----------------------------------------------------------------------------------------

fn home() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("claim_settings_take_proposals"),
        &[b"home"],
    ))
}

fn other_world() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("claim_settings_take_proposals"),
        &[b"other"],
    ))
}

fn core_forms() -> Forms {
    Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[])
}

fn setup() -> Vault {
    let s_decl = sources_decl();
    let e_decl = evil_decl();
    let b_decl = badshape_decl();
    let mut build = Build::default()
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_pack(s_decl.clone(), SourcesBody(s_decl.clone()))
        .with_pack(
            e_decl.clone(),
            SimpleAddBody {
                decl: e_decl.clone(),
                verb: EVIL_ADD_ITEM,
                kind: EVIL_ITEM,
                err: EVIL_UNREADABLE,
            },
        )
        .with_pack(
            b_decl.clone(),
            SimpleAddBody {
                decl: b_decl.clone(),
                verb: BADSHAPE_ADD_ITEM,
                kind: BADSHAPE_ITEM,
                err: BADSHAPE_UNREADABLE,
            },
        );
    build = build.with_in_program_runner(runner::FENCE_JS_IN_PROGRAM, shared_quickjs_fence());
    let mut v = Vault::open(build);
    v.install(&pack_code_mode::declaration());
    v.install(&s_decl);
    v.install(&e_decl);
    v.install(&b_decl);
    v.never_ask_for_reversible_work();
    done(
        v.set(None, cm_keys::OUTSIDE_CODE_REVIEW, Value::Bool(false)),
        &SET,
    );
    v
}

fn add_source(v: &mut Vault, text: &str, place: Place) -> RowKey {
    let id: Id = v.owner(VERB_ADD_SOURCE, &AddText { text: text.into() }, place);
    record_key(RecordId(id))
}

fn add_source_id(v: &mut Vault, text: &str, place: Place) -> Id {
    v.owner(VERB_ADD_SOURCE, &AddText { text: text.into() }, place)
}

fn read_source_level(v: &mut Vault, row: &RowKey, place: Place) -> Value {
    let in_force: ValueInForce = v.owner(
        READ_AT_ROW,
        &RowSlot {
            key: KEY_SOURCE_LEVEL,
            kind: KIND_SOURCE,
            row: row.clone(),
            person: None,
        },
        place,
    );
    in_force.value
}

fn row_slot_value(key: Name, kind: Name, row: &RowKey, value: Value) -> RowSlotValue {
    RowSlotValue {
        at: RowSlot {
            key,
            kind,
            row: row.clone(),
            person: None,
        },
        value,
    }
}

fn row_slot(key: Name, kind: Name, row: &RowKey) -> RowSlot {
    RowSlot {
        key,
        kind,
        row: row.clone(),
        person: None,
    }
}

fn move_mark_risky(v: &mut Vault, key: Name) {
    let ans = v.owner_answer(
        MOVE_MARK,
        &MarkMove {
            key,
            to: SetBy::Risky,
        },
        home(),
    );
    v.done_or_confirmed(ans, &MOVE_MARK);
}

fn give_grant(
    v: &mut Vault,
    holder: Holder,
    powers_list: &[Name],
    reach: Reach,
    kind: GrantKind,
) -> Id {
    let before: Vec<Id> = v
        .owner::<(), grant::Shown>(grant::SHOW, &(), home())
        .grants
        .into_iter()
        .map(|(g, _)| g.id.0)
        .collect();
    let give = Give::new(
        holder,
        None,
        powers_list.iter().cloned().collect(),
        reach,
        kind,
    );
    let ans = v.owner_answer(grant::GIVE, &give, home());
    v.done_or_confirmed(ans, &grant::GIVE);
    let after: grant::Shown = v.owner(grant::SHOW, &(), home());
    after
        .grants
        .into_iter()
        .map(|(g, _)| g.id.0)
        .find(|id| !before.contains(id))
        .expect("new grant id visible in grant.show")
}

fn take_back_grant(v: &mut Vault, forms: &Forms, grant_id: Id) {
    let args = forms
        .args(
            &grant::TAKE_BACK,
            &json!({ "grant": grant_id }).to_string(),
            None,
        )
        .unwrap()
        .unwrap();
    let frame = ActInput {
        args,
        ..Default::default()
    };
    let ans = v.owner_frame(grant::TAKE_BACK, frame, home());
    v.done_or_confirmed(ans, &grant::TAKE_BACK);
}

fn answer_ask_as(
    v: &mut Vault,
    forms: &Forms,
    who: Option<&LetIn>,
    ask: &OpenAskSeen,
    reply: &str,
) -> CallAnswer {
    let args = forms
        .args(
            &checkin::ANSWER,
            &json!({
                "ask": ask.ask,
                "reply": reply,
                "proof": "ConfirmByHand",
                "effect": ask.effect,
            })
            .to_string(),
            None,
        )
        .unwrap()
        .unwrap();
    let frame = ActInput {
        args,
        ..Default::default()
    };
    v.call(who.map(|p| p.key), checkin::ANSWER, frame, home())
}

fn expected_ask_id(held: HeldId, effect: Id) -> Id {
    Id::of(
        Purpose::new("checkin.ask"),
        &[&held.0.to_stored(), &effect.to_stored()],
    )
}

fn first_call_journal(v: &mut Vault, answer: &RunAnswer) -> JournalCallAnswer {
    let (_, row) = v
        .stored_rows()
        .into_iter()
        .find(|(key, _)| *key == call_key(answer.run, 0))
        .expect("journal entry 0 exists");
    v.reopen();
    row.read_in_form::<JournalEntry>()
        .expect("journal entry decodes")
        .answer
}

fn receipts_for_verb(v: &mut Vault, verb: &Name) -> Vec<Receipt> {
    let table = Name::new("gate.receipt");
    let out: Vec<Receipt> = v
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == table)
        .filter_map(|(_, row)| row.read_in_form::<Receipt>().ok())
        .filter(|r| &r.verb == verb)
        .collect();
    v.reopen();
    out
}

fn change_rows_for_key(v: &mut Vault, key: &Name) -> Vec<ChangeRowMirror> {
    let table = Name::new("setting.change");
    let mut rows: Vec<(u64, Vec<u8>, ChangeRowMirror)> = v
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == table)
        .filter_map(|(k, row)| {
            let parsed = row.read_in_form::<ChangeRowMirror>().ok()?;
            (&parsed.key == key).then_some((row.stamp.when.0, k.key, parsed))
        })
        .collect();
    v.reopen();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    rows.into_iter().map(|(_, _, c)| c).collect()
}

fn ts_program(code: &str, input: Vec<u8>, imports: &[Name]) -> Execute {
    serde_json::from_value(json!({
        "source": "Vault",
        "code": code,
        "input": input,
        "imports": imports,
        "framed": []
    }))
    .expect("execute args")
}

fn let_in_lead(v: &mut Vault, label: &str) -> LetIn {
    let lead = v.let_in(label, None);
    // Notice: NO `setting.set`, NO `setting.key.*`, NO role granting Setting writes.
    v.give(
        Holder::person(lead.person),
        None,
        &[
            cm_verbs::EXECUTE,
            cm_verbs::RESUME,
            powers::READ,
            checkin::ANSWER,
        ],
        Reach::At(home()),
    );
    lead
}

// -----------------------------------------------------------------------------------------
// 1. MUST PROVE: Code Mode lead proposes `trusted` via ONE `setting.set_at_row` call
//    (tested under BOTH Normal mark [Amended Reading Line] and Risky mark, plus reverse & clear)
// -----------------------------------------------------------------------------------------

#[test]
fn must_prove_lead_proposes_trusted_via_one_code_mode_setting_set_at_row_call() {
    let mut v = setup();
    let forms = core_forms();
    let source_row = add_source(&mut v, "primary calendar source", home());
    let lead = let_in_lead(&mut v, "lead-agent-01");

    // Verify `pack.list_verbs` exposes `setting.set_at_row` with `granted == false` (no blanket granted bit!).
    let listed: Vec<VerbListed> = v.done_by(Some(lead.key), pack::LIST_VERBS, &(), home());
    let set_at_row_entry = listed
        .iter()
        .find(|entry| entry.name == SET_AT_ROW)
        .expect("setting.set_at_row appears in pack.list_verbs");
    assert!(
        !set_at_row_entry.granted,
        "lead must NOT receive a blanket granted bit for setting.set_at_row"
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("standard"))
    );

    // --- Phase A: Normal mark (the key's default mark per Amended Reading Line) ---
    let propose_trusted = row_slot_value(
        KEY_SOURCE_LEVEL,
        KIND_SOURCE,
        &source_row,
        Value::Name(Name::new("trusted")),
    );
    let ts_set = r#"const payload = JSON.parse(input);
await setting.set_at_row(payload);
finish("done");"#;
    let exec = ts_program(
        ts_set,
        serde_json::to_vec(&propose_trusted).unwrap(),
        &[SET_AT_ROW],
    );
    let before_held = receipts_for_verb(&mut v, &SET_AT_ROW)
        .into_iter()
        .filter(|r| r.end == ReceiptEnd::Held)
        .count();
    let answer: RunAnswer = v.done_by(Some(lead.key), cm_verbs::EXECUTE, &exec, home());
    assert_eq!(answer.state, RunState::EndedOnHeld { held: None });
    assert_eq!(answer.calls, 1);
    assert_eq!(first_call_journal(&mut v, &answer), JournalCallAnswer::Held);

    // Inner `setting.set_at_row` wrote a Held receipt and opened an independent Check-in ask for the Owner.
    let held_receipts: Vec<Receipt> = receipts_for_verb(&mut v, &SET_AT_ROW)
        .into_iter()
        .filter(|r| r.end == ReceiptEnd::Held)
        .collect();
    assert_eq!(held_receipts.len(), before_held + 1);
    let held_id = core_gate::judge::held_of(held_receipts.last().unwrap().call);

    let asks = v.open_asks();
    assert_eq!(
        asks.len(),
        1,
        "one independent Check-in ask visible to Owner"
    );
    let ask = &asks[0];
    assert_eq!(ask.verb, Some(SET_AT_ROW));
    assert_eq!(
        ask.ask.0,
        expected_ask_id(held_id, ask.effect),
        "normal AskId correlation holds"
    );
    // Effective row is still unchanged while held.
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("standard"))
    );

    // Proposer cannot self-approve.
    let self_ans = refused(answer_ask_as(
        &mut v,
        &forms,
        Some(&lead),
        ask,
        "ApproveOnce",
    ));
    assert_eq!(self_ans.word, Name::new("checkin.own_ask"));
    // StopAsking cannot create a blanket bypass for proposals.
    let stop_ans = refused(answer_ask_as(&mut v, &forms, None, ask, "StopAsking"));
    assert_eq!(stop_ans.word, Name::new("checkin.stop_asking_by_answer"));

    // Owner accepts -> observes just that edit and its `setting.change` record, persisted on reopen.
    let changes_before = change_rows_for_key(&mut v, &KEY_SOURCE_LEVEL).len();
    v.answer_the_ask_of(held_id);
    let receipts = v.ticks(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Applied),
        "expected Applied receipt for setting.set_at_row: {receipts:?}"
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("trusted"))
    );
    let changes_after = change_rows_for_key(&mut v, &KEY_SOURCE_LEVEL);
    assert_eq!(changes_after.len(), changes_before + 1);
    assert_eq!(changes_after.last().unwrap().under, None);
    v.reopen();
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("trusted")),
        "accepted row setting persists across reopen"
    );

    // Lead still has NO `setting.set` Grant: proposing reverse direction (`untrusted`) via Code Mode still holds!
    let propose_untrusted = row_slot_value(
        KEY_SOURCE_LEVEL,
        KIND_SOURCE,
        &source_row,
        Value::Name(Name::new("untrusted")),
    );
    let exec_rev = ts_program(
        ts_set,
        serde_json::to_vec(&propose_untrusted).unwrap(),
        &[SET_AT_ROW],
    );
    let ans_rev: RunAnswer = v.done_by(Some(lead.key), cm_verbs::EXECUTE, &exec_rev, home());
    assert_eq!(ans_rev.state, RunState::EndedOnHeld { held: None });
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("trusted"))
    );
    let asks = v.open_asks();
    assert_eq!(asks.len(), 1);
    done(
        answer_ask_as(&mut v, &forms, None, &asks[0], "ApproveOnce"),
        &checkin::ANSWER,
    );
    assert!(
        v.ticks(8)
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Applied)
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("untrusted"))
    );

    // Lead proposes row clear via Code Mode `setting.clear_at_row` -> Owner accepts -> restores default `standard`.
    let ts_clear = r#"const payload = JSON.parse(input);
await setting.clear_at_row(payload);
finish("done");"#;
    let exec_clear = ts_program(
        ts_clear,
        serde_json::to_vec(&row_slot(KEY_SOURCE_LEVEL, KIND_SOURCE, &source_row)).unwrap(),
        &[CLEAR_AT_ROW],
    );
    let ans_clear: RunAnswer = v.done_by(Some(lead.key), cm_verbs::EXECUTE, &exec_clear, home());
    assert_eq!(ans_clear.state, RunState::EndedOnHeld { held: None });
    assert_eq!(
        first_call_journal(&mut v, &ans_clear),
        JournalCallAnswer::Held
    );
    let asks = v.open_asks();
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].verb, Some(CLEAR_AT_ROW));
    done(
        answer_ask_as(&mut v, &forms, None, &asks[0], "ApproveOnce"),
        &checkin::ANSWER,
    );
    assert!(
        v.ticks(8)
            .iter()
            .any(|r| r.verb == CLEAR_AT_ROW && r.end == ReceiptEnd::Applied)
    );
    v.reopen();
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("standard"))
    );

    // --- Phase B: Owner moves `sources.source.level` mark to Risky; Code Mode proposal still works identically ---
    move_mark_risky(&mut v, KEY_SOURCE_LEVEL);
    let exec_risky = ts_program(
        ts_set,
        serde_json::to_vec(&propose_trusted).unwrap(),
        &[SET_AT_ROW],
    );
    let ans_risky: RunAnswer = v.done_by(Some(lead.key), cm_verbs::EXECUTE, &exec_risky, home());
    assert_eq!(ans_risky.state, RunState::EndedOnHeld { held: None });
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("standard"))
    );
    let asks = v.open_asks();
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].verb, Some(SET_AT_ROW));
    done(
        answer_ask_as(&mut v, &forms, None, &asks[0], "ApproveOnce"),
        &checkin::ANSWER,
    );
    assert!(
        v.ticks(8)
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Applied)
    );
    v.reopen();
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("trusted"))
    );
}

// -----------------------------------------------------------------------------------------
// 2. Proposal-only (`GrantKind::Proposal`), neither set nor named Grant, named Grant only,
//    and delegated holder acceptance with Grant attribution
// -----------------------------------------------------------------------------------------

#[test]
fn proposal_grant_request_only_named_only_and_delegated_holder_acceptance() {
    let mut v = setup();
    let forms = core_forms();
    move_mark_risky(&mut v, KEY_SOURCE_LEVEL);
    let source_row = add_source(&mut v, "calendar feed", home());

    // A. Proposal-only caller (`GrantKind::Proposal` with `setting.set`).
    let proposer = v.let_in_agent("proposal-grant-caller", None);
    give_grant(
        &mut v,
        Holder::person(proposer.person),
        &[SET, powers::READ],
        Reach::At(home()),
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );
    let set_trusted = row_slot_value(
        KEY_SOURCE_LEVEL,
        KIND_SOURCE,
        &source_row,
        Value::Name(Name::new("trusted")),
    );
    let CallAnswer::Held { held, receipt } =
        v.call_as(&proposer.key, SET_AT_ROW, &set_trusted, home())
    else {
        panic!("proposal-only caller must get CallAnswer::Held");
    };
    assert_eq!(receipt.verb, SET_AT_ROW);
    assert_eq!(receipt.end, ReceiptEnd::Held);
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("standard"))
    );
    let asks = v.open_asks();
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].verb, Some(SET_AT_ROW));
    assert_eq!(asks[0].ask.0, expected_ask_id(held, asks[0].effect));
    v.answer_the_ask_of(held);
    let receipts = v.ticks(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Applied)
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("trusted"))
    );
    assert!(!change_rows_for_key(&mut v, &KEY_SOURCE_LEVEL).is_empty());

    // B. Neither `setting.set` nor named Grant (only `powers::READ` in scope), proposing row clear;
    //    accepted by a DELEGATED holder (`setting.set` + `setting.key.<K>`) with Grant attribution!
    let reader_only = v.let_in("reader-only", None);
    v.give(
        Holder::person(reader_only.person),
        None,
        &[powers::READ],
        Reach::At(home()),
    );
    let delegate = v.let_in("delegated-holder", None);
    let delegate_grant_id = give_grant(
        &mut v,
        Holder::person(delegate.person),
        &[
            SET,
            setting_key_power(&KEY_SOURCE_LEVEL).unwrap(),
            powers::READ,
            checkin::ANSWER,
        ],
        Reach::At(home()),
        GrantKind::Ordinary,
    );

    let CallAnswer::Held {
        held: clear_held,
        receipt: clear_receipt,
    } = v.call_as(
        &reader_only.key,
        CLEAR_AT_ROW,
        &row_slot(KEY_SOURCE_LEVEL, KIND_SOURCE, &source_row),
        home(),
    )
    else {
        panic!("caller with neither set nor named Grant must get Held for CLEAR_AT_ROW");
    };
    assert_eq!(clear_receipt.end, ReceiptEnd::Held);
    let asks = v.open_asks();
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].verb, Some(CLEAR_AT_ROW));
    assert_eq!(asks[0].ask.0, expected_ask_id(clear_held, asks[0].effect));

    // A blind delegated holder (has setting.set + named Grant, lacks powers::READ) cannot approve a row ask.
    let blind_delegate = v.let_in("blind-delegate", None);
    give_grant(
        &mut v,
        Holder::person(blind_delegate.person),
        &[
            SET,
            setting_key_power(&KEY_SOURCE_LEVEL).unwrap(),
            checkin::ANSWER,
        ],
        Reach::At(home()),
        GrantKind::Ordinary,
    );
    let blind_ans = refused(answer_ask_as(
        &mut v,
        &forms,
        Some(&blind_delegate),
        &asks[0],
        "ApproveOnce",
    ));
    assert_eq!(blind_ans.word, Name::new("setting.no_row_there"));

    // Delegated holder accepts directly!
    done(
        answer_ask_as(&mut v, &forms, Some(&delegate), &asks[0], "ApproveOnce"),
        &checkin::ANSWER,
    );
    let receipts = v.ticks(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == CLEAR_AT_ROW && r.end == ReceiptEnd::Applied),
        "delegated holder approval must commit: {receipts:?}"
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("standard"))
    );
    let last_change = change_rows_for_key(&mut v, &KEY_SOURCE_LEVEL)
        .pop()
        .expect("change row recorded");
    assert_eq!(
        last_change.under,
        Some(delegate_grant_id),
        "delegated holder commit carries exact Grant attribution"
    );

    // C. Named Grant `setting.key.<K>` ONLY (without `setting.set`): still holds, never executes directly.
    let named_only = v.let_in("named-grant-only", None);
    give_grant(
        &mut v,
        Holder::person(named_only.person),
        &[setting_key_power(&KEY_SOURCE_LEVEL).unwrap(), powers::READ],
        Reach::At(home()),
        GrantKind::Ordinary,
    );
    let CallAnswer::Held { held, receipt } =
        v.call_as(&named_only.key, SET_AT_ROW, &set_trusted, home())
    else {
        panic!("named Grant without setting.set must hold");
    };
    assert_eq!(receipt.end, ReceiptEnd::Held);
    v.answer_the_ask_of(held);
    assert!(
        v.ticks(8)
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Applied)
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("trusted"))
    );
}

// -----------------------------------------------------------------------------------------
// 3. Broad `setting.set` only & named Grant in just ONE direction of a call chain
// -----------------------------------------------------------------------------------------

#[test]
fn broad_set_only_and_named_grant_in_one_direction_of_call_chain() {
    let mut v = setup();
    let forms = core_forms();
    move_mark_risky(&mut v, KEY_SOURCE_LEVEL);
    let source_row = add_source(&mut v, "chain source", home());

    // A. Broad `setting.set` only on Risky key -> Held (NOT refused setting.risky_needs_owner).
    let broad1 = v.let_in("broad-1", None);
    let broad2 = v.let_in("broad-2", None);
    for m in [&broad1, &broad2] {
        v.give(
            Holder::person(m.person),
            None,
            &[
                SET,
                powers::READ,
                checkin::ANSWER,
                VERB_RELAY_SET_AT_ROW,
                VERB_RELAY_CLEAR_AT_ROW,
            ],
            Reach::At(home()),
        );
    }
    let set_trusted = row_slot_value(
        KEY_SOURCE_LEVEL,
        KIND_SOURCE,
        &source_row,
        Value::Name(Name::new("trusted")),
    );
    let CallAnswer::Held { held, receipt } =
        v.call_as(&broad1.key, SET_AT_ROW, &set_trusted, home())
    else {
        panic!("broad setting.set on Risky claim key must Hold, not refuse or execute");
    };
    assert_eq!(receipt.end, ReceiptEnd::Held);
    let ask = &v.open_asks()[0];
    // Another broad-set-only member CANNOT approve the Risky ask!
    let bad = refused(answer_ask_as(
        &mut v,
        &forms,
        Some(&broad2),
        ask,
        "ApproveOnce",
    ));
    assert_eq!(bad.word, Name::new("setting.risky_needs_owner"));
    v.answer_the_ask_of(held);
    assert!(
        v.ticks(8)
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Applied)
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("trusted"))
    );

    // B. Call chain Direction 1: `caller` holds [setting.set, setting.key.<K>],
    //    `sources` pack holds ONLY broad [setting.set] -> MUST HOLD (and caller cannot self-approve).
    let caller_with_named = v.let_in("caller-with-named", None);
    give_grant(
        &mut v,
        Holder::person(caller_with_named.person),
        &[
            SET,
            setting_key_power(&KEY_SOURCE_LEVEL).unwrap(),
            powers::READ,
            checkin::ANSWER,
            VERB_RELAY_SET_AT_ROW,
            VERB_RELAY_CLEAR_AT_ROW,
        ],
        Reach::At(home()),
        GrantKind::Ordinary,
    );
    let pack_broad_grant = give_grant(
        &mut v,
        pack_holder(&SOURCES_PACK),
        &[SET, powers::READ],
        Reach::At(home()),
        GrantKind::Ordinary,
    );
    let set_untrusted = row_slot_value(
        KEY_SOURCE_LEVEL,
        KIND_SOURCE,
        &source_row,
        Value::Name(Name::new("untrusted")),
    );
    let out_dir1: RelayOut = v.done_by(
        Some(caller_with_named.key),
        VERB_RELAY_SET_AT_ROW,
        &set_untrusted,
        home(),
    );
    let RelayOut::Held(held_dir1) = out_dir1 else {
        panic!("named Grant only on caller side of chain must hold, got {out_dir1:?}");
    };
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("trusted"))
    );
    let asks = v.open_asks();
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].ask.0, expected_ask_id(held_dir1, asks[0].effect));
    // Caller on the chain cannot approve its own chain's proposal even though caller has named Grant!
    let self_chain = refused(answer_ask_as(
        &mut v,
        &forms,
        Some(&caller_with_named),
        &asks[0],
        "ApproveOnce",
    ));
    assert_eq!(self_chain.word, Name::new("checkin.own_ask"));
    v.answer_the_ask_of(held_dir1);
    assert!(
        v.ticks(8)
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Applied)
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("untrusted"))
    );

    // C. Call chain Direction 2: `sources` pack holds [setting.set, setting.key.<K>],
    //    `caller` (`broad1`) holds ONLY broad [setting.set] -> MUST HOLD.
    take_back_grant(&mut v, &forms, pack_broad_grant);
    give_grant(
        &mut v,
        pack_holder(&SOURCES_PACK),
        &[
            SET,
            setting_key_power(&KEY_SOURCE_LEVEL).unwrap(),
            powers::READ,
        ],
        Reach::At(home()),
        GrantKind::Ordinary,
    );
    let out_dir2: RelayOut = v.done_by(
        Some(broad1.key),
        VERB_RELAY_CLEAR_AT_ROW,
        &row_slot(KEY_SOURCE_LEVEL, KIND_SOURCE, &source_row),
        home(),
    );
    let RelayOut::Held(held_dir2) = out_dir2 else {
        panic!("named Grant only on pack side of chain must hold, got {out_dir2:?}");
    };
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("untrusted"))
    );
    v.answer_the_ask_of(held_dir2);
    assert!(
        v.ticks(8)
            .iter()
            .any(|r| r.verb == CLEAR_AT_ROW && r.end == ReceiptEnd::Applied)
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("standard"))
    );

    // D. Control: BOTH `caller_with_named` and `sources` pack hold [setting.set, setting.key.<K>]
    //    -> immediate direct execution, zero open asks!
    let out_both: RelayOut = v.done_by(
        Some(caller_with_named.key),
        VERB_RELAY_SET_AT_ROW,
        &set_trusted,
        home(),
    );
    assert!(
        matches!(out_both, RelayOut::Done(_)),
        "both sides holding named Grant should execute immediately, got {out_both:?}"
    );
    assert!(v.open_asks().is_empty());
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("trusted"))
    );
}

// -----------------------------------------------------------------------------------------
// 4. Existing Owner & specific Grant direct paths remain immediate in both directions
// -----------------------------------------------------------------------------------------

#[test]
fn direct_owner_and_specific_grant_paths_remain_immediate_in_both_directions() {
    let mut v = setup();
    let source_row = add_source(&mut v, "direct source", home());

    // Owner immediate in both directions + clear (Normal mark, then Risky mark).
    let (out1, _) = done(
        v.owner_answer(
            SET_AT_ROW,
            &row_slot_value(
                KEY_SOURCE_LEVEL,
                KIND_SOURCE,
                &source_row,
                Value::Name(Name::new("trusted")),
            ),
            home(),
        ),
        &SET_AT_ROW,
    );
    let ch1: Change = decode(&out1);
    assert!(
        !ch1.signed,
        "Sync::Install row setting is a local row write"
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("trusted"))
    );

    move_mark_risky(&mut v, KEY_SOURCE_LEVEL);
    done(
        v.owner_answer(
            SET_AT_ROW,
            &row_slot_value(
                KEY_SOURCE_LEVEL,
                KIND_SOURCE,
                &source_row,
                Value::Name(Name::new("untrusted")),
            ),
            home(),
        ),
        &SET_AT_ROW,
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("untrusted"))
    );
    done(
        v.owner_answer(
            CLEAR_AT_ROW,
            &row_slot(KEY_SOURCE_LEVEL, KIND_SOURCE, &source_row),
            home(),
        ),
        &CLEAR_AT_ROW,
    );
    assert_eq!(
        read_source_level(&mut v, &source_row, home()),
        Value::Name(Name::new("standard"))
    );
    assert!(v.open_asks().is_empty());

    // Specific delegated holder immediate in both directions + clear with exact Grant attribution.
    let delegate = v.let_in("direct-delegate", None);
    let grant_id = give_grant(
        &mut v,
        Holder::person(delegate.person),
        &[
            SET,
            setting_key_power(&KEY_SOURCE_LEVEL).unwrap(),
            powers::READ,
        ],
        Reach::At(home()),
        GrantKind::Ordinary,
    );
    done(
        v.call_as(
            &delegate.key,
            SET_AT_ROW,
            &row_slot_value(
                KEY_SOURCE_LEVEL,
                KIND_SOURCE,
                &source_row,
                Value::Name(Name::new("trusted")),
            ),
            home(),
        ),
        &SET_AT_ROW,
    );
    assert_eq!(
        change_rows_for_key(&mut v, &KEY_SOURCE_LEVEL)
            .last()
            .unwrap()
            .under,
        Some(grant_id)
    );
    done(
        v.call_as(
            &delegate.key,
            SET_AT_ROW,
            &row_slot_value(
                KEY_SOURCE_LEVEL,
                KIND_SOURCE,
                &source_row,
                Value::Name(Name::new("standard")),
            ),
            home(),
        ),
        &SET_AT_ROW,
    );
    done(
        v.call_as(
            &delegate.key,
            CLEAR_AT_ROW,
            &row_slot(KEY_SOURCE_LEVEL, KIND_SOURCE, &source_row),
            home(),
        ),
        &CLEAR_AT_ROW,
    );
    assert!(v.open_asks().is_empty());

    // Owner calling setting.set_at_row on Risky sources.source.level inside Code Mode stays direct-only (no stuck self-proposal).
    let ts_try = r#"try {
        await setting.set_at_row(JSON.parse(input));
        finish("ok");
    } catch (e) {
        finish(String(e && e.word || e));
    }"#;
    let owner_cm: RunAnswer = v.owner(
        cm_verbs::EXECUTE,
        &ts_program(
            ts_try,
            serde_json::to_vec(&row_slot_value(
                KEY_SOURCE_LEVEL,
                KIND_SOURCE,
                &source_row,
                Value::Name(Name::new("trusted")),
            ))
            .unwrap(),
            &[SET_AT_ROW],
        ),
        home(),
    );
    assert_eq!(
        first_call_journal(&mut v, &owner_cm),
        JournalCallAnswer::GateRefused {
            word: "gate.direct_only".into()
        }
    );
    assert!(v.open_asks().is_empty());

    // Signed Vault Setting direct Owner path remains immediate in both directions & persists across reopen.
    let (v_out1, _) = done(
        v.set(None, cm_keys::OUTSIDE_CODE_REVIEW, Value::Bool(true)),
        &SET,
    );
    assert!(decode::<Change>(&v_out1).signed);
    v.reopen();
    let (v_out2, _) = done(
        v.set(None, cm_keys::OUTSIDE_CODE_REVIEW, Value::Bool(false)),
        &SET,
    );
    assert!(decode::<Change>(&v_out2).signed);
    assert!(v.open_asks().is_empty());
}

// -----------------------------------------------------------------------------------------
// 5. Rejects unrelated risky keys, forged lookalikes, `import.settles`, and unseen sources
// -----------------------------------------------------------------------------------------

#[test]
fn rejects_unrelated_risky_keys_forged_lookalikes_import_settles_and_unseen_sources() {
    let mut v = setup();
    move_mark_risky(&mut v, KEY_SOURCE_LEVEL);

    let source_home = add_source(&mut v, "home source", home());
    let source_other = add_source(&mut v, "other world source", other_world());
    let source_archived_id = add_source_id(&mut v, "archived source", home());
    let source_archived = record_key(RecordId(source_archived_id));
    done(
        v.owner_answer(VERB_ARCHIVE_SOURCE, &source_archived_id, home()),
        &VERB_ARCHIVE_SOURCE,
    );
    let evil_row_id: Id = v.owner(
        EVIL_ADD_ITEM,
        &AddText {
            text: "evil".into(),
        },
        home(),
    );
    let evil_row = record_key(RecordId(evil_row_id));
    let badshape_row_id: Id = v.owner(BADSHAPE_ADD_ITEM, &AddText { text: "bad".into() }, home());
    let badshape_row = record_key(RecordId(badshape_row_id));

    let lead = let_in_lead(&mut v, "lead-negative");
    let broad = v.let_in("broad-negative", None);
    v.give(
        Holder::person(broad.person),
        None,
        &[SET, powers::READ],
        Reach::At(home()),
    );
    let outsider = v.let_in("outsider-no-grant", None);
    let other_only = v.let_in("other-world-only", None);
    v.give(
        Holder::person(other_only.person),
        None,
        &[powers::READ],
        Reach::At(other_world()),
    );

    // A. Unrelated risky key (`sources.unrelated_risky` + `codemode.outside_code.review`): NEVER held!
    let unrelated = row_slot_value(
        KEY_UNRELATED_RISKY,
        KIND_SOURCE,
        &source_home,
        Value::Bool(true),
    );
    assert_eq!(
        refused(v.call_as(&lead.key, SET_AT_ROW, &unrelated, home())).word,
        Name::new("grant.missing_power")
    );
    assert_eq!(
        refused(v.call_as(&broad.key, SET_AT_ROW, &unrelated, home())).word,
        Name::new("setting.risky_needs_owner")
    );
    assert_eq!(
        refused(v.set(
            Some(broad.key),
            cm_keys::OUTSIDE_CODE_REVIEW,
            Value::Bool(true)
        ))
        .word,
        Name::new("grant.missing_power")
    );
    // Code Mode guest trying unrelated risky key -> GateRefused, zero open asks.
    let ts_set = r#"try {
        await setting.set_at_row(JSON.parse(input));
        finish("ok");
    } catch (e) {
        finish(String(e && e.word || e));
    }"#;
    let cm_unrelated: RunAnswer = v.done_by(
        Some(lead.key),
        cm_verbs::EXECUTE,
        &ts_program(
            ts_set,
            serde_json::to_vec(&unrelated).unwrap(),
            &[SET_AT_ROW],
        ),
        home(),
    );
    assert!(matches!(
        first_call_journal(&mut v, &cm_unrelated),
        JournalCallAnswer::GateRefused { .. }
    ));

    // B. Forged pack lookalikes: suffix lookalike `evil.fake.source.level` AND wrong-shape `badshape.source.level`.
    let evil_args = row_slot_value(
        EVIL_FAKE_SOURCE_LEVEL,
        EVIL_ITEM,
        &evil_row,
        Value::Name(Name::new("trusted")),
    );
    assert_eq!(
        refused(v.call_as(&lead.key, SET_AT_ROW, &evil_args, home())).word,
        Name::new("grant.missing_power")
    );
    assert_eq!(
        refused(v.call_as(&broad.key, SET_AT_ROW, &evil_args, home())).word,
        Name::new("setting.risky_needs_owner")
    );

    let badshape_args = row_slot_value(
        BADSHAPE_SOURCE_LEVEL,
        BADSHAPE_ITEM,
        &badshape_row,
        Value::Int(7),
    );
    assert_eq!(
        refused(v.call_as(&lead.key, SET_AT_ROW, &badshape_args, home())).word,
        Name::new("grant.missing_power")
    );
    assert_eq!(
        refused(v.call_as(&broad.key, SET_AT_ROW, &badshape_args, home())).word,
        Name::new("setting.risky_needs_owner")
    );

    // C. Preserve `import.settles` own-act behavior (`gate.admission_not_own_act`, NEVER held).
    let import_args = row_slot_value(
        KEY_IMPORT_SETTLES,
        KIND_SOURCE,
        &source_home,
        Value::Bool(true),
    );
    assert_eq!(
        refused(v.call_as(&lead.key, SET_AT_ROW, &import_args, home())).word,
        Name::new("grant.missing_power")
    );
    assert_eq!(
        refused(v.call_as(&broad.key, SET_AT_ROW, &import_args, home())).word,
        Name::new("setting.risky_needs_owner")
    );
    // Pack body calling `setting.set_at_row` on `import.settles` (even for Owner) -> ADMISSION_NOT_OWN_ACT!
    give_grant(
        &mut v,
        pack_holder(&SOURCES_PACK),
        &[
            SET,
            setting_key_power(&KEY_IMPORT_SETTLES).unwrap(),
            powers::READ,
        ],
        Reach::At(home()),
        GrantKind::Ordinary,
    );
    let body_import = refused(v.owner_answer(VERB_RELAY_SET_AT_ROW, &import_args, home()));
    assert_eq!(body_import.word, Name::new("gate.admission_not_own_act"));

    // Sole Owner calling a pack lacking a named Grant on Risky `sources.source.level` (with no
    // other eligible holder in the vault) refuses cleanly instead of opening an unanswerable ask.
    let owner_pack_no_holder = refused(v.owner_answer(
        VERB_RELAY_SET_AT_ROW,
        &row_slot_value(
            KEY_SOURCE_LEVEL,
            KIND_SOURCE,
            &source_home,
            Value::Name(Name::new("trusted")),
        ),
        home(),
    ));
    assert_eq!(
        owner_pack_no_holder.word,
        Name::new("setting.risky_needs_owner")
    );

    // D. No leak of unseen source: out-of-scope caller, row in another world, missing row, archived row.
    let valid_home = row_slot_value(
        KEY_SOURCE_LEVEL,
        KIND_SOURCE,
        &source_home,
        Value::Name(Name::new("trusted")),
    );
    assert_eq!(
        refused(v.call_as(&outsider.key, SET_AT_ROW, &valid_home, home())).word,
        Name::new("grant.missing_power")
    );
    assert_eq!(
        refused(v.call_as(&other_only.key, SET_AT_ROW, &valid_home, home())).word,
        Name::new("grant.missing_power")
    );
    // In-scope caller at `home()` naming a row in `other_world()` -> `setting.no_row_there` before any ask!
    let cross_world = row_slot_value(
        KEY_SOURCE_LEVEL,
        KIND_SOURCE,
        &source_other,
        Value::Name(Name::new("trusted")),
    );
    assert_eq!(
        refused(v.call_as(&lead.key, SET_AT_ROW, &cross_world, home())).word,
        Name::new("setting.no_row_there")
    );
    // Missing/nonexistent row -> `setting.no_row_there` before any ask!
    let missing_row = record_key(RecordId(Id::of(
        Purpose::new("claim_settings_take_proposals"),
        &[b"missing-row"],
    )));
    let missing_args = row_slot_value(
        KEY_SOURCE_LEVEL,
        KIND_SOURCE,
        &missing_row,
        Value::Name(Name::new("trusted")),
    );
    assert_eq!(
        refused(v.call_as(&lead.key, SET_AT_ROW, &missing_args, home())).word,
        Name::new("setting.no_row_there")
    );
    // Archived source row -> `setting.no_row_there` before any ask!
    let archived_args = row_slot_value(
        KEY_SOURCE_LEVEL,
        KIND_SOURCE,
        &source_archived,
        Value::Name(Name::new("trusted")),
    );
    assert_eq!(
        refused(v.call_as(&lead.key, SET_AT_ROW, &archived_args, home())).word,
        Name::new("setting.no_row_there")
    );
    // Code Mode guest targeting unseen row -> refused with zero open asks!
    let cm_unseen: RunAnswer = v.done_by(
        Some(lead.key),
        cm_verbs::EXECUTE,
        &ts_program(
            ts_set,
            serde_json::to_vec(&cross_world).unwrap(),
            &[SET_AT_ROW],
        ),
        home(),
    );
    assert!(matches!(
        first_call_journal(&mut v, &cm_unseen),
        JournalCallAnswer::GateRefused { .. } | JournalCallAnswer::VerbRefused { .. }
    ));

    assert!(
        v.open_asks().is_empty(),
        "none of the rejected/unseen cases may ever open a Check-in ask"
    );
}

// -----------------------------------------------------------------------------------------
// 6. Stale slot, stale/deleted source row, declined ask, replayed ask, and holder authority loss
// -----------------------------------------------------------------------------------------

#[test]
fn stale_declined_replayed_and_holder_authority_loss_on_row_proposals() {
    let mut v = setup();
    let forms = core_forms();
    move_mark_risky(&mut v, KEY_SOURCE_LEVEL);

    let lead = let_in_lead(&mut v, "lead-lifecycle");
    let source1 = add_source(&mut v, "source-1", home());

    // A. Stale slot value: lead proposes `trusted`, Owner sets `untrusted`, Owner accepts older ask -> STALE.
    let p_trusted = row_slot_value(
        KEY_SOURCE_LEVEL,
        KIND_SOURCE,
        &source1,
        Value::Name(Name::new("trusted")),
    );
    let CallAnswer::Held {
        held: held_stale, ..
    } = v.call_as(&lead.key, SET_AT_ROW, &p_trusted, home())
    else {
        panic!("expected Held");
    };
    done(
        v.owner_answer(
            SET_AT_ROW,
            &row_slot_value(
                KEY_SOURCE_LEVEL,
                KIND_SOURCE,
                &source1,
                Value::Name(Name::new("untrusted")),
            ),
            home(),
        ),
        &SET_AT_ROW,
    );
    v.answer_the_ask_of(held_stale);
    let (receipts, _) = v.ticks_and_refusals(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.end == ReceiptEnd::Refused && r.word == Some(Name::new("gate.stale"))),
        "stale slot proposal must refuse with gate.stale: {receipts:?}"
    );
    assert_eq!(
        read_source_level(&mut v, &source1, home()),
        Value::Name(Name::new("untrusted")),
        "newer Owner value must stay intact"
    );

    // B. Stale/deleted source row: lead proposes `trusted` on source2, Owner drops source2, then accepts -> STALE.
    let source2_id = add_source_id(&mut v, "source-2", home());
    let source2 = record_key(RecordId(source2_id));
    let CallAnswer::Held {
        held: held_dropped, ..
    } = v.call_as(
        &lead.key,
        SET_AT_ROW,
        &row_slot_value(
            KEY_SOURCE_LEVEL,
            KIND_SOURCE,
            &source2,
            Value::Name(Name::new("trusted")),
        ),
        home(),
    )
    else {
        panic!("expected Held");
    };
    done(
        v.owner_answer(VERB_DROP_SOURCE, &source2_id, home()),
        &VERB_DROP_SOURCE,
    );
    v.answer_the_ask_of(held_dropped);
    let (receipts, _) = v.ticks_and_refusals(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.end == ReceiptEnd::Refused && r.word == Some(Name::new("gate.stale"))),
        "deleted source row proposal must refuse with gate.stale: {receipts:?}"
    );

    // C. Declined ask (`Reply::Deny`): dropped cleanly, value unchanged.
    let CallAnswer::Held { .. } = v.call_as(&lead.key, SET_AT_ROW, &p_trusted, home()) else {
        panic!("expected Held");
    };
    let ask_deny = v.open_asks().pop().expect("open ask");
    done(
        answer_ask_as(&mut v, &forms, None, &ask_deny, "Deny"),
        &checkin::ANSWER,
    );
    let receipts = v.ticks(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.end == ReceiptEnd::Dropped && r.word == Some(Name::new("gate.ask_denied"))),
        "denied proposal drops with gate.ask_denied receipt: {receipts:?}"
    );
    assert_eq!(
        read_source_level(&mut v, &source1, home()),
        Value::Name(Name::new("untrusted"))
    );

    // D. Replayed ask: accepting twice never applies twice or writes a second setting.change row.
    let CallAnswer::Held { .. } = v.call_as(&lead.key, SET_AT_ROW, &p_trusted, home()) else {
        panic!("expected Held");
    };
    let ask_replay = v.open_asks().pop().expect("open ask");
    let before_changes = change_rows_for_key(&mut v, &KEY_SOURCE_LEVEL).len();
    done(
        answer_ask_as(&mut v, &forms, None, &ask_replay, "ApproveOnce"),
        &checkin::ANSWER,
    );
    assert!(
        v.ticks(8)
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Applied)
    );
    let after_first = change_rows_for_key(&mut v, &KEY_SOURCE_LEVEL).len();
    assert_eq!(after_first, before_changes + 1);

    // Replay the exact same checkin.answer and tick again: zero extra change rows!
    let _ = answer_ask_as(&mut v, &forms, None, &ask_replay, "ApproveOnce");
    let replay_receipts = v.ticks(8);
    assert!(
        !replay_receipts
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Applied),
        "replayed ask must never apply twice"
    );
    assert_eq!(
        change_rows_for_key(&mut v, &KEY_SOURCE_LEVEL).len(),
        after_first
    );

    // E. Delegated holder authority loss between approval and commit:
    //    delegate accepts, Owner revokes delegate's named Grant BEFORE tick -> refused, row unchanged!
    let delegate = v.let_in("revoked-delegate", None);
    let del_grant = give_grant(
        &mut v,
        Holder::person(delegate.person),
        &[
            SET,
            setting_key_power(&KEY_SOURCE_LEVEL).unwrap(),
            powers::READ,
            checkin::ANSWER,
        ],
        Reach::At(home()),
        GrantKind::Ordinary,
    );
    let source3 = add_source(&mut v, "source-3", home());
    let CallAnswer::Held { .. } = v.call_as(
        &lead.key,
        SET_AT_ROW,
        &row_slot_value(
            KEY_SOURCE_LEVEL,
            KIND_SOURCE,
            &source3,
            Value::Name(Name::new("trusted")),
        ),
        home(),
    ) else {
        panic!("expected Held");
    };
    let ask_lost = v.open_asks().pop().expect("open ask");
    done(
        answer_ask_as(&mut v, &forms, Some(&delegate), &ask_lost, "ApproveOnce"),
        &checkin::ANSWER,
    );
    // Revoke delegate's authority BEFORE tick commits the proposal!
    take_back_grant(&mut v, &forms, del_grant);
    let (receipts, _) = v.ticks_and_refusals(8);
    assert!(
        receipts.iter().any(|r| r.end == ReceiptEnd::Refused),
        "revoked holder must be refused at resume: {receipts:?}"
    );
    v.reopen();
    assert_eq!(
        read_source_level(&mut v, &source3, home()),
        Value::Name(Name::new("standard")),
        "row setting stays unchanged across reopen after holder authority loss"
    );
}
