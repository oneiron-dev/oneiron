//! A proposal binds the exact edit and current approving holder. It grants no
//! authority to the caller, the guest, or any pack in the call chain.

use core_gate::core_body::{
    part_a::{
        pack::{self, VerbListed},
        setting::{
            CLEAR_AT_ROW, Change, MOVE_MARK, MarkMove, READ_AT_ROW, RowSlot, RowSlotValue, SET,
            SET_AT_ROW, ValueInForce,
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
    EndChoice, GrantKind, Holder, Reach, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{
    CompareRule, KeyDecl, PlaceKind, SetBy, Sync, Value, import_settles_key,
};
use core_pack_api::rows::memory::{
    NewRecord, RecordId, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{KindDecl, Shape, View};
use core_pack_api::runner::{FENCE_JS_IN_PROGRAM, InProgramFence};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, InnerCall, Pin, RolePreset, Undo, VerbDecl, Version,
};
use core_setting::{ChangeRow, TABLE_CHANGE};
use host_node::forms::Forms;
use pack_code_mode::call_journal::{CallAnswer as JournalCallAnswer, JournalEntry};
use pack_code_mode::forms::{Execute, RunAnswer, RunState};
use pack_code_mode::{call_key, keys as cm_keys, verbs as cm_verbs};
use proofs_host::{
    Build, GrantId, LetIn, ProofKind, Reply, Vault, decode, done, refused, setting_key_power,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{Arc, OnceLock};

const SOURCES: Name = Name::new("sources");
const SOURCE: Name = Name::new("sources.source");
const LEVEL: Name = Name::new("sources.source.level");
const IMPORT: Name = Name::new("sources.import.settles");
const UNRELATED: Name = Name::new("sources.unrelated_risky");
const ADD: Name = Name::new("sources.source.add");
const ARCHIVE: Name = Name::new("sources.source.archive");
const DROP: Name = Name::new("sources.source.drop");
const RELAY_SET: Name = Name::new("sources.relay.set_at_row");
const RELAY_CLEAR: Name = Name::new("sources.relay.clear_at_row");
const FAKE: Name = Name::new("evil.fake.source.level");
const WRONG: Name = Name::new("badshape.source.level");
const FAKE_ADD: Name = Name::new("evil.item.add");
const WRONG_ADD: Name = Name::new("badshape.item.add");
const FAKE_ITEM: Name = Name::new("evil.item");
const WRONG_ITEM: Name = Name::new("badshape.item");

fn level(name: &'static str) -> Value {
    Value::Name(Name::new(name))
}

fn fixture(pack: Name, kind: Name, verbs: &[Name], keys: Vec<KeyDecl>) -> Declaration {
    let part = |suffix: &str| Name::parse(&format!("{pack}.{suffix}")).unwrap();
    let (form, effect, unreadable) = (part("form.any"), part("rows"), part("unreadable"));
    let mut d = Declaration::new(pack, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(kind, TABLE_RECORD, Shape::Record));
    d.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    d.verbs = verbs
        .iter()
        .map(|verb| {
            VerbDecl::write(
                verb.clone(),
                form.clone(),
                form.clone(),
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                std::slice::from_ref(&effect),
            )
        })
        .collect();
    d.keys = keys;
    d.words.error_words = vec![unreadable];
    d
}

fn packs() -> [Declaration; 3] {
    let trust = |key, kind| {
        KeyDecl::new(
            key,
            level("standard"),
            level("untrusted"),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Row])
        .rows_of(&[kind])
        .sync(Sync::Install)
    };
    let unrelated = KeyDecl::new(
        UNRELATED,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Row])
    .rows_of(&[SOURCE])
    .sync(Sync::Install)
    .risky();
    let verbs = [ADD, ARCHIVE, DROP, RELAY_SET, RELAY_CLEAR];
    let keys = vec![
        trust(LEVEL, SOURCE),
        import_settles_key(IMPORT, &[SOURCE]),
        unrelated,
    ];
    let mut sources = fixture(SOURCES, SOURCE, &verbs, keys);
    sources.words.role_presets.push(RolePreset {
        role: roles::MEMBER,
        powers: verbs.into_iter().collect(),
    });

    // The name and the value domain must both match a real source-level setting.
    let wrong = KeyDecl::new(
        WRONG,
        Value::Int(0),
        Value::Int(0),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Row])
    .rows_of(&[WRONG_ITEM])
    .sync(Sync::Install)
    .risky();
    [
        sources,
        fixture(
            Name::new("evil"),
            FAKE_ITEM,
            &[FAKE_ADD],
            vec![trust(FAKE, FAKE_ITEM).risky()],
        ),
        fixture(Name::new("badshape"), WRONG_ITEM, &[WRONG_ADD], vec![wrong]),
    ]
}

#[derive(Debug, Serialize, Deserialize)]
enum RelayOut {
    Done(Change),
    Held(HeldId),
}

struct Body(Declaration);

impl CompiledBody for Body {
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
        let bad = |why| Refusal::new(self.0.words.error_words[0].clone(), why);
        let frame: ActInput =
            postcard::from_bytes(input).map_err(|_| bad("unreadable input frame"))?;
        let write = WriteContext {
            writer: Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            },
            at: cx.at,
        };
        let mut answer = Answer::default();
        if [ADD, FAKE_ADD, WRONG_ADD].contains(verb) {
            let record = NewRecord {
                place: cx.place,
                text: postcard::from_bytes(&frame.args).map_err(|_| bad("bad add args"))?,
                fields: Default::default(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: cx.act.to_stored().to_vec(),
                occurred: None,
            };
            let (RecordId(id), batch) =
                core.memory()
                    .put_record(view, &self.0.kinds[0], &write, record)?;
            answer.batch = batch;
            answer.output = postcard::to_allocvec(&id).unwrap();
        } else if [ARCHIVE, DROP].contains(verb) {
            let id = postcard::from_bytes(&frame.args).map_err(|_| bad("bad id"))?;
            let key = record_key(RecordId(id));
            answer.batch = if verb == &ARCHIVE {
                core.memory().archive(view, &write, &key)?
            } else {
                core.memory().delete_own_kind(view, &write, &key)?
            };
        } else if [RELAY_SET, RELAY_CLEAR].contains(verb) {
            let target = if verb == &RELAY_SET {
                SET_AT_ROW
            } else {
                CLEAR_AT_ROW
            };
            let inner = ActInput {
                args: frame.args,
                ..Default::default()
            };
            let result = match core.call_verb(&target, &inner.encode()) {
                InnerCall::Done(bytes) => RelayOut::Done(decode(&bytes)),
                InnerCall::Held(held) => RelayOut::Held(HeldId(held.0)),
                InnerCall::Refused(reason) => return Err(reason),
                InnerCall::DoneNotAtHand(_) => return Err(bad("answer not at hand")),
            };
            answer.output = postcard::to_allocvec(&result).unwrap();
        } else {
            return Err(bad("unknown verb"));
        }
        Ok(answer)
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!("no hook declared")
    }
}

const NAMESPACE: Purpose = Purpose::new("claim_settings_take_proposals");

fn home() -> Place {
    Place::whole_world(Id::of(NAMESPACE, &[b"home"]))
}

fn setup() -> Vault {
    static JS: OnceLock<Arc<dyn InProgramFence>> = OnceLock::new();
    let fence = JS.get_or_init(|| {
        crate::quickjs::fence(Forms::of(
            &core_gate::tables::core_decl().unwrap(),
            &[],
            &[],
        ))
    });
    let packs = packs();
    let mut build = Build::default()
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_in_program_runner(FENCE_JS_IN_PROGRAM, fence.clone());
    for pack in &packs {
        build = build.with_pack(pack.clone(), Body(pack.clone()));
    }
    let mut v = Vault::open(build);
    v.install(&pack_code_mode::declaration());
    for pack in &packs {
        v.install(pack);
    }
    v.never_ask_for_reversible_work();
    done(
        v.set(None, cm_keys::OUTSIDE_CODE_REVIEW, Value::Bool(false)),
        &SET,
    );
    v
}

fn mark_risky(v: &mut Vault) {
    let mark = MarkMove {
        key: LEVEL,
        to: SetBy::Risky,
    };
    let answer = v.owner_answer(MOVE_MARK, &mark, home());
    v.done_or_confirmed(answer, &MOVE_MARK);
}

fn slot(key: Name, kind: Name, id: Id) -> RowSlot {
    RowSlot {
        key,
        kind,
        row: record_key(RecordId(id)),
        person: None,
    }
}

struct Feed(Id);

impl Feed {
    fn new(v: &mut Vault, text: &str) -> Self {
        Self(v.owner(ADD, &text, home()))
    }

    fn slot(&self) -> RowSlot {
        slot(LEVEL, SOURCE, self.0)
    }

    fn set(&self, name: &'static str) -> RowSlotValue {
        RowSlotValue {
            at: self.slot(),
            value: level(name),
        }
    }

    fn expect(&self, v: &mut Vault, name: &'static str) {
        let actual: ValueInForce = v.owner(READ_AT_ROW, &self.slot(), home());
        assert_eq!(actual.value, level(name));
    }
}

fn grant(v: &mut Vault, holder: Holder, powers: &[Name], kind: GrantKind) -> GrantId {
    let granted = v.give_of_kind(holder, None, powers, Reach::At(home()), kind);
    let shown: grant::Shown = v.owner(grant::SHOW, &(), home());
    assert!(shown.grants.iter().any(|(g, _)| g.id == granted));
    granted
}

fn ordinary(v: &mut Vault, actor: &LetIn, powers: &[Name]) -> GrantId {
    grant(v, Holder::person(actor.person), powers, GrantKind::Ordinary)
}

fn revoke(v: &mut Vault, grant: GrantId) {
    let answer = v.owner_answer(grant::TAKE_BACK, &grant::TakeBack { grant }, home());
    v.done_or_confirmed(answer, &grant::TAKE_BACK);
}

fn named() -> Name {
    setting_key_power(&LEVEL).unwrap()
}

fn lead(v: &mut Vault) -> LetIn {
    let lead = v.let_in("lead", None);
    ordinary(
        v,
        &lead,
        &[
            cm_verbs::EXECUTE,
            cm_verbs::RESUME,
            powers::READ,
            checkin::ANSWER,
        ],
    );
    lead
}

fn answer(v: &mut Vault, who: Option<&LetIn>, ask: &OpenAskSeen, reply: Reply) -> CallAnswer {
    let args = checkin::AnswerArgs {
        ask: ask.ask,
        effect: ask.effect,
        proof: ProofKind::ConfirmByHand,
        reply,
    };
    match who {
        Some(person) => v.call_as(&person.key, checkin::ANSWER, &args, home()),
        None => v.owner_answer(checkin::ANSWER, &args, home()),
    }
}

fn held(answer: CallAnswer, verb: Name) -> HeldId {
    let CallAnswer::Held { held, receipt } = answer else {
        panic!("{verb} must wait for check-in")
    };
    assert_eq!(receipt.verb, verb);
    assert_eq!(receipt.end, ReceiptEnd::Held);
    held
}

fn sole_ask(v: &mut Vault, verb: Name, held: HeldId) -> OpenAskSeen {
    let mut asks = v.open_asks();
    assert_eq!(asks.len(), 1);
    let ask = asks.pop().unwrap();
    assert_eq!(ask.verb, Some(verb));
    let id = Id::of(
        Purpose::new("checkin.ask"),
        &[&held.0.to_stored(), &ask.effect.to_stored()],
    );
    assert_eq!(ask.ask.0, id);
    ask
}

fn applied(v: &mut Vault, verb: Name) {
    let receipts = v.ticks(8);
    assert_eq!(
        receipts
            .iter()
            .filter(|r| r.verb == verb && r.end == ReceiptEnd::Applied)
            .count(),
        1,
        "{receipts:?}"
    );
}

fn changes(v: &mut Vault) -> Vec<ChangeRow> {
    let mut rows: Vec<_> = v
        .rows_and_reopen()
        .into_iter()
        .filter(|(k, _)| k.table == TABLE_CHANGE)
        .filter_map(|(k, row)| {
            let change = row.read_in_form::<ChangeRow>().unwrap();
            (change.key == LEVEL).then_some(((row.stamp.when.0, k.key), change))
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows.into_iter().map(|(_, change)| change).collect()
}

fn journal(v: &mut Vault, run: &RunAnswer) -> JournalCallAnswer {
    let key = call_key(run.run, 0);
    let (_, row) = v
        .rows_and_reopen()
        .into_iter()
        .find(|(k, _)| k == &key)
        .unwrap();
    row.read_in_form::<JournalEntry>().unwrap().answer
}

fn program(verb: Name, code: &str, args: &impl Serialize) -> Execute {
    serde_json::from_value(json!({
        "source": "Vault", "code": code, "input": serde_json::to_vec(args).unwrap(),
        "imports": [verb], "framed": []
    }))
    .unwrap()
}

fn try_set(v: &mut Vault, caller: Option<&LetIn>, args: &RowSlotValue) -> JournalCallAnswer {
    let code = r#"try {
        await setting.set_at_row(JSON.parse(input));
        finish("ok");
    } catch (e) {
        finish(String(e && e.word || e));
    }"#;
    let input = program(SET_AT_ROW, code, args);
    let run: RunAnswer = v.done_by(caller.map(|c| c.key), cm_verbs::EXECUTE, &input, home());
    journal(v, &run)
}

#[test]
fn must_prove_lead_proposes_trusted_via_one_code_mode_setting_set_at_row_call() {
    let mut v = setup();
    let feed = Feed::new(&mut v, "primary calendar source");
    let lead = lead(&mut v);
    let listed: Vec<VerbListed> = v.done_by(Some(lead.key), pack::LIST_VERBS, &(), home());
    assert!(
        !listed
            .iter()
            .find(|e| e.name == SET_AT_ROW)
            .unwrap()
            .granted
    );

    let set = |name| {
        program(
            SET_AT_ROW,
            r#"await setting.set_at_row(JSON.parse(input)); finish("done");"#,
            &feed.set(name),
        )
    };
    let clear = program(
        CLEAR_AT_ROW,
        r#"await setting.clear_at_row(JSON.parse(input)); finish("done");"#,
        &feed.slot(),
    );
    let held_calls = |v: &mut Vault, verb: &Name| {
        v.rows_and_reopen()
            .into_iter()
            .filter(|(k, _)| k.table == Name::new("gate.receipt"))
            .map(|(_, row)| row.read_in_form::<Receipt>().unwrap())
            .filter(|r| &r.verb == verb && r.end == ReceiptEnd::Held)
            .map(|r| r.call)
            .collect::<Vec<_>>()
    };
    let mut current = "standard";
    for (verb, exec, expected, risky) in [
        (SET_AT_ROW, set("trusted"), "trusted", false),
        (SET_AT_ROW, set("untrusted"), "untrusted", false),
        (CLEAR_AT_ROW, clear, "standard", false),
        (SET_AT_ROW, set("trusted"), "trusted", true),
    ] {
        if risky {
            mark_risky(&mut v);
        }
        feed.expect(&mut v, current);
        let before = held_calls(&mut v, &verb);
        let run: RunAnswer = v.done_by(Some(lead.key), cm_verbs::EXECUTE, &exec, home());
        assert_eq!(run.state, RunState::EndedOnHeld { held: None });
        assert_eq!(run.calls, 1);
        assert_eq!(journal(&mut v, &run), JournalCallAnswer::Held);
        let after = held_calls(&mut v, &verb);
        assert_eq!(after.len(), before.len() + 1);
        let new = after.into_iter().find(|id| !before.contains(id)).unwrap();
        let held_id = core_gate::judge::held_of(new);
        let ask = sole_ask(&mut v, verb.clone(), held_id);
        feed.expect(&mut v, current);

        let ours = answer(&mut v, Some(&lead), &ask, Reply::ApproveOnce);
        assert_eq!(refused(ours).word, Name::new("checkin.own_ask"));
        let always = answer(&mut v, None, &ask, Reply::StopAsking);
        assert_eq!(
            refused(always).word,
            Name::new("checkin.stop_asking_by_answer")
        );

        let prior = changes(&mut v).len();
        done(
            answer(&mut v, None, &ask, Reply::ApproveOnce),
            &checkin::ANSWER,
        );
        applied(&mut v, verb);
        feed.expect(&mut v, expected);
        let accepted = changes(&mut v);
        assert_eq!(accepted.len(), prior + 1);
        assert_eq!(accepted.last().unwrap().under, None);
        v.reopen();
        feed.expect(&mut v, expected);
        current = expected;
    }
}

#[test]
fn proposal_grant_request_only_named_only_and_delegated_holder_acceptance() {
    let mut v = setup();
    mark_risky(&mut v);
    let feed = Feed::new(&mut v, "calendar feed");
    let trusted = feed.set("trusted");
    let proposer = v.let_in_agent("proposal-grant-caller", None);
    grant(
        &mut v,
        Holder::person(proposer.person),
        &[SET, powers::READ],
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );
    let id = held(
        v.call_as(&proposer.key, SET_AT_ROW, &trusted, home()),
        SET_AT_ROW,
    );
    feed.expect(&mut v, "standard");
    sole_ask(&mut v, SET_AT_ROW, id);
    v.answer_the_ask_of(id);
    applied(&mut v, SET_AT_ROW);
    feed.expect(&mut v, "trusted");
    assert!(!changes(&mut v).is_empty());

    let reader = v.let_in("reader-only", None);
    ordinary(&mut v, &reader, &[powers::READ]);
    let delegate = v.let_in("delegated-holder", None);
    let id = ordinary(
        &mut v,
        &delegate,
        &[SET, named(), powers::READ, checkin::ANSWER],
    );
    let clear = v.call_as(&reader.key, CLEAR_AT_ROW, &feed.slot(), home());
    let ask = sole_ask(&mut v, CLEAR_AT_ROW, held(clear, CLEAR_AT_ROW));
    let blind = v.let_in("blind-delegate", None);
    ordinary(&mut v, &blind, &[SET, named(), checkin::ANSWER]);
    let approve = |v: &mut Vault, who: &LetIn| answer(v, Some(who), &ask, Reply::ApproveOnce);
    assert_eq!(
        refused(approve(&mut v, &blind)).word,
        Name::new("setting.no_row_there")
    );
    done(approve(&mut v, &delegate), &checkin::ANSWER);
    applied(&mut v, CLEAR_AT_ROW);
    feed.expect(&mut v, "standard");
    assert_eq!(changes(&mut v).last().unwrap().under, Some(id.0));

    let named_only = v.let_in("named-grant-only", None);
    ordinary(&mut v, &named_only, &[named(), powers::READ]);
    let call = v.call_as(&named_only.key, SET_AT_ROW, &trusted, home());
    v.answer_the_ask_of(held(call, SET_AT_ROW));
    applied(&mut v, SET_AT_ROW);
    feed.expect(&mut v, "trusted");
}

#[test]
fn broad_set_only_and_named_grant_in_one_direction_of_call_chain() {
    let mut v = setup();
    mark_risky(&mut v);
    let feed = Feed::new(&mut v, "chain source");
    let trusted = feed.set("trusted");
    let broad = [SET, powers::READ, checkin::ANSWER, RELAY_SET, RELAY_CLEAR];
    let [a, b] = ["broad-1", "broad-2"].map(|label| {
        let actor = v.let_in(label, None);
        ordinary(&mut v, &actor, &broad);
        actor
    });
    let id = held(v.call_as(&a.key, SET_AT_ROW, &trusted, home()), SET_AT_ROW);
    let ask = sole_ask(&mut v, SET_AT_ROW, id);
    let attempt = answer(&mut v, Some(&b), &ask, Reply::ApproveOnce);
    assert_eq!(
        refused(attempt).word,
        Name::new("setting.risky_needs_owner")
    );
    v.answer_the_ask_of(id);
    applied(&mut v, SET_AT_ROW);
    feed.expect(&mut v, "trusted");

    let caller = v.let_in("caller-with-named", None);
    let mut full = broad.to_vec();
    full.push(named());
    ordinary(&mut v, &caller, &full);
    let pack = |v: &mut Vault, powers: &[Name]| {
        grant(v, pack_holder(&SOURCES), powers, GrantKind::Ordinary)
    };
    let broad_grant = pack(&mut v, &[SET, powers::READ]);
    let result = v.done_by(Some(caller.key), RELAY_SET, &feed.set("untrusted"), home());
    let RelayOut::Held(id) = result else {
        panic!("caller alone cannot authorize {result:?}")
    };
    feed.expect(&mut v, "trusted");
    let ask = sole_ask(&mut v, SET_AT_ROW, id);
    let ours = answer(&mut v, Some(&caller), &ask, Reply::ApproveOnce);
    assert_eq!(refused(ours).word, Name::new("checkin.own_ask"));
    v.answer_the_ask_of(id);
    applied(&mut v, SET_AT_ROW);
    feed.expect(&mut v, "untrusted");

    revoke(&mut v, broad_grant);
    pack(&mut v, &[SET, named(), powers::READ]);
    let result = v.done_by(Some(a.key), RELAY_CLEAR, &feed.slot(), home());
    let RelayOut::Held(id) = result else {
        panic!("pack alone cannot authorize {result:?}")
    };
    feed.expect(&mut v, "untrusted");
    v.answer_the_ask_of(id);
    applied(&mut v, CLEAR_AT_ROW);
    feed.expect(&mut v, "standard");

    let result: RelayOut = v.done_by(Some(caller.key), RELAY_SET, &trusted, home());
    assert!(matches!(result, RelayOut::Done(_)), "{result:?}");
    assert!(v.open_asks().is_empty());
    feed.expect(&mut v, "trusted");
}

#[test]
fn direct_owner_and_specific_grant_paths_remain_immediate_in_both_directions() {
    let mut v = setup();
    let feed = Feed::new(&mut v, "direct source");
    let trusted = feed.set("trusted");
    let local: Change = v.owner(SET_AT_ROW, &trusted, home());
    assert!(!local.signed);
    feed.expect(&mut v, "trusted");
    mark_risky(&mut v);
    done(
        v.owner_answer(SET_AT_ROW, &feed.set("untrusted"), home()),
        &SET_AT_ROW,
    );
    feed.expect(&mut v, "untrusted");
    done(
        v.owner_answer(CLEAR_AT_ROW, &feed.slot(), home()),
        &CLEAR_AT_ROW,
    );
    feed.expect(&mut v, "standard");
    assert!(v.open_asks().is_empty());

    let delegate = v.let_in("direct-delegate", None);
    let id = ordinary(&mut v, &delegate, &[SET, named(), powers::READ]);
    for value in ["trusted", "standard"] {
        done(
            v.call_as(&delegate.key, SET_AT_ROW, &feed.set(value), home()),
            &SET_AT_ROW,
        );
        feed.expect(&mut v, value);
        assert_eq!(changes(&mut v).last().unwrap().under, Some(id.0));
    }
    done(
        v.call_as(&delegate.key, CLEAR_AT_ROW, &feed.slot(), home()),
        &CLEAR_AT_ROW,
    );
    assert!(v.open_asks().is_empty());

    assert_eq!(
        try_set(&mut v, None, &trusted),
        JournalCallAnswer::GateRefused {
            word: "gate.direct_only".into()
        }
    );
    assert!(v.open_asks().is_empty());

    for enabled in [true, false] {
        let review = v.set(None, cm_keys::OUTSIDE_CODE_REVIEW, Value::Bool(enabled));
        assert!(decode::<Change>(&done(review, &SET).0).signed);
        v.reopen();
    }
    assert!(v.open_asks().is_empty());
}

#[test]
fn rejects_unrelated_risky_keys_forged_lookalikes_import_settles_and_unseen_sources() {
    let mut v = setup();
    mark_risky(&mut v);
    let other = Place::whole_world(Id::of(NAMESPACE, &[b"other"]));
    let feed = Feed::new(&mut v, "home source");
    let elsewhere = Feed(v.owner(ADD, &"other world source", other));
    let archived = Feed::new(&mut v, "archived source");
    done(v.owner_answer(ARCHIVE, &archived.0, home()), &ARCHIVE);
    let fake = v.owner(FAKE_ADD, &"evil", home());
    let wrong = v.owner(WRONG_ADD, &"bad", home());

    let lead = lead(&mut v);
    let broad = v.let_in("broad-negative", None);
    ordinary(&mut v, &broad, &[SET, powers::READ]);
    let outsider = v.let_in("outsider-no-grant", None);
    let other_only = v.let_in("other-world-only", None);
    v.give(
        Holder::person(other_only.person),
        None,
        &[powers::READ],
        Reach::At(other),
    );

    let missing_power = Name::new("grant.missing_power");
    let owner_only = Name::new("setting.risky_needs_owner");
    let boolean = |key| RowSlotValue {
        at: slot(key, SOURCE, feed.0),
        value: Value::Bool(true),
    };
    let unrelated = boolean(UNRELATED);
    let import = boolean(IMPORT);
    let fake = RowSlotValue {
        at: slot(FAKE, FAKE_ITEM, fake),
        value: level("trusted"),
    };
    let wrong = RowSlotValue {
        at: slot(WRONG, WRONG_ITEM, wrong),
        value: Value::Int(7),
    };
    for edit in [&unrelated, &fake, &wrong, &import] {
        for (actor, expected) in [(&lead, &missing_power), (&broad, &owner_only)] {
            let reason = refused(v.call_as(&actor.key, SET_AT_ROW, edit, home()));
            assert_eq!(&reason.word, expected, "{edit:?}");
        }
    }
    let review = v.set(
        Some(broad.key),
        cm_keys::OUTSIDE_CODE_REVIEW,
        Value::Bool(true),
    );
    assert_eq!(refused(review).word, missing_power);
    assert!(matches!(
        try_set(&mut v, Some(&lead), &unrelated),
        JournalCallAnswer::GateRefused { .. }
    ));

    grant(
        &mut v,
        pack_holder(&SOURCES),
        &[SET, setting_key_power(&IMPORT).unwrap(), powers::READ],
        GrantKind::Ordinary,
    );
    let relayed = refused(v.owner_answer(RELAY_SET, &import, home()));
    assert_eq!(relayed.word, Name::new("gate.admission_not_own_act"));
    let trusted = feed.set("trusted");
    assert_eq!(
        refused(v.owner_answer(RELAY_SET, &trusted, home())).word,
        owner_only
    );

    for actor in [outsider, other_only] {
        assert_eq!(
            refused(v.call_as(&actor.key, SET_AT_ROW, &trusted, home())).word,
            missing_power
        );
    }
    let missing = Feed(Id::of(NAMESPACE, &[b"missing-row"]));
    for row in [&elsewhere, &missing, &archived] {
        let call = v.call_as(&lead.key, SET_AT_ROW, &row.set("trusted"), home());
        assert_eq!(refused(call).word, Name::new("setting.no_row_there"));
    }
    let unseen = try_set(&mut v, Some(&lead), &elsewhere.set("trusted"));
    assert!(matches!(
        unseen,
        JournalCallAnswer::GateRefused { .. } | JournalCallAnswer::VerbRefused { .. }
    ));
    assert!(v.open_asks().is_empty());
}

#[test]
fn stale_declined_replayed_and_holder_authority_loss_on_row_proposals() {
    let mut v = setup();
    mark_risky(&mut v);
    let lead = lead(&mut v);
    let feed = Feed::new(&mut v, "source-1");
    let propose = |v: &mut Vault, source: &Feed| {
        let call = v.call_as(&lead.key, SET_AT_ROW, &source.set("trusted"), home());
        held(call, SET_AT_ROW)
    };
    let expect = |v: &mut Vault, end, word: &'static str| {
        let (receipts, _) = v.ticks_and_refusals(8);
        assert!(
            receipts
                .iter()
                .any(|r| r.verb == SET_AT_ROW && r.end == end && r.word == Some(Name::new(word))),
            "{receipts:?}"
        );
    };

    let stale = propose(&mut v, &feed);
    done(
        v.owner_answer(SET_AT_ROW, &feed.set("untrusted"), home()),
        &SET_AT_ROW,
    );
    v.answer_the_ask_of(stale);
    expect(&mut v, ReceiptEnd::Refused, "gate.stale");
    feed.expect(&mut v, "untrusted");

    let removed = Feed::new(&mut v, "source-2");
    let stale = propose(&mut v, &removed);
    done(v.owner_answer(DROP, &removed.0, home()), &DROP);
    v.answer_the_ask_of(stale);
    expect(&mut v, ReceiptEnd::Refused, "gate.stale");

    let ask = |v: &mut Vault, row: &Feed| {
        let id = propose(v, row);
        sole_ask(v, SET_AT_ROW, id)
    };
    let denied = ask(&mut v, &feed);
    done(answer(&mut v, None, &denied, Reply::Deny), &checkin::ANSWER);
    expect(&mut v, ReceiptEnd::Dropped, "gate.ask_denied");
    feed.expect(&mut v, "untrusted");

    let replay = ask(&mut v, &feed);
    let prior = changes(&mut v).len();
    let approve = |v: &mut Vault| answer(v, None, &replay, Reply::ApproveOnce);
    done(approve(&mut v), &checkin::ANSWER);
    applied(&mut v, SET_AT_ROW);
    assert_eq!(changes(&mut v).len(), prior + 1);
    let _ = approve(&mut v);
    assert!(
        !v.ticks(8)
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Applied)
    );
    assert_eq!(changes(&mut v).len(), prior + 1);
    feed.expect(&mut v, "trusted");

    // Revoke after approval but before the worker resumes the held edit.
    let delegate = v.let_in("revoked-delegate", None);
    let grant = ordinary(
        &mut v,
        &delegate,
        &[SET, named(), powers::READ, checkin::ANSWER],
    );
    let pending = Feed::new(&mut v, "source-3");
    let approval = ask(&mut v, &pending);
    done(
        answer(&mut v, Some(&delegate), &approval, Reply::ApproveOnce),
        &checkin::ANSWER,
    );
    revoke(&mut v, grant);
    let (receipts, _) = v.ticks_and_refusals(8);
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == SET_AT_ROW && r.end == ReceiptEnd::Refused),
        "{receipts:?}"
    );
    v.reopen();
    pending.expect(&mut v, "standard");
}
