//! Owner-key opening matrix and boundary invariants for `git.origin.move`.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use core_gate::call::opening_key;
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::{grant, machine::NAME_AGENT};
use core_gate::host::CallAnswer;
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::words::OPENING_REQUIRED;
use core_gate::{Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::words as grant_words;
use core_grant::{GrantId, GrantKind, GrantState, Holder, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::checkin::effects::PROTECTED_REF_MOVE_OR_DELETE;
use core_pack_api::decls::grant::{
    OwnerAccess, owner_open_key, owner_open_setting_basis, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Draft, Expectation, Expected, KindDecl, Row, RowKey, View,
};
use core_pack_api::{
    Access, ActContext, ActInput, Answer, BodyForm, BoundEnvelope, CompiledBody, CoreCalls,
    Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, PortAnswer,
    PortCall, SettingsInForce, Undo, VerbDecl, Version,
};
use core_secret::KeyHandle;
use core_vault::log::log_place;
use pack_code_history::forms::{Kept, RegisterArgs, RepositoryNamed};
use pack_git_bridge::forms::{
    OriginMoveArgs, OriginMoved, OriginRow, PushArgs, RefUpdate, RefsArgs, RefsSeen,
};
use pack_git_bridge::{body, declaration, kinds, verbs, words};
use proofs_host::{
    Build, LetIn, Vault, decode, done, refused, refused_with_receipt, setting_key_power,
};
use serde::{Deserialize, Serialize};

const KEY: Name = Name::new("git.owner_open.origin.move");
const TEST: Purpose = Purpose::new("git.owner_key_origin.test");

const PROXY_PACK: Name = Name::new("origin_proxy");
const PROXY_MOVE: Name = Name::new("origin_proxy.move");
const PROXY_EFFECT: Name = Name::new("origin_proxy.rows");

fn id(label: &str) -> Id {
    Id::of(TEST, &[label.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home-world"))
}

fn elsewhere() -> Place {
    Place::whole_world(id("elsewhere-world"))
}

fn oid(n: u8) -> String {
    format!("{:040x}", u128::from(n) + 0xabc0)
}

fn update(name: &str, old: Option<u8>, new: Option<u8>) -> RefUpdate {
    RefUpdate {
        name: name.to_owned(),
        old_oid: old.map(oid),
        new_oid: new.map(oid),
    }
}

fn frame<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).expect("plain data"),
        ..ActInput::default()
    }
}

fn call_framed<T: Serialize>(
    v: &mut Vault,
    who: Option<&KeyHandle>,
    verb: Name,
    args: &T,
    place: Place,
) -> CallAnswer {
    match who {
        None => v.owner_frame(verb, frame(args, place), place),
        Some(key) => v.call(Some(key.clone()), verb, frame(args, place), place),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ProxyResult {
    done: Option<Vec<u8>>,
    refused: Option<String>,
}

struct ProxyBody(Declaration);

fn proxy_pack() -> (Declaration, ProxyBody) {
    let mut d = Declaration::new(PROXY_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: PROXY_EFFECT,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        PROXY_MOVE,
        Name::new("origin_proxy.args"),
        Name::new("origin_proxy.result"),
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[PROXY_EFFECT],
    )];
    d.grant_asked = GrantAsked {
        powers: [PROXY_MOVE, verbs::ORIGIN_MOVE, powers::READ]
            .into_iter()
            .collect(),
    };
    (d.clone(), ProxyBody(d))
}

impl CompiledBody for ProxyBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        _name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input)
            .map(|f| f.args)
            .unwrap_or_default();
        let inner = ActInput {
            place: Some(cx.place),
            args,
            ..ActInput::default()
        }
        .encode();
        let result = match core.call_verb(&verbs::ORIGIN_MOVE, &inner) {
            InnerCall::Done(bytes) => ProxyResult {
                done: Some(bytes),
                refused: None,
            },
            InnerCall::Refused(refusal) => ProxyResult {
                done: None,
                refused: Some(refusal.word.as_str().to_owned()),
            },
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => ProxyResult {
                done: Some(Vec::new()),
                refused: None,
            },
        };
        Ok(Answer {
            output: postcard::to_allocvec(&result).expect("plain data"),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct MapView(BTreeMap<RowKey, Row>);

impl View for MapView {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0
            .iter()
            .filter(|(k, _)| &k.table == table && k.key.starts_with(prefix))
            .map(|(k, r)| (k.key.clone(), r.clone()))
            .collect()
    }

    fn seq(&self) -> u64 {
        0
    }
}

struct BatchMemory;

impl MemoryCalls for BatchMemory {
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        unreachable!("not called by origin_move")
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        unreachable!("not called by origin_move")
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
    fn put_table_row(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        row: Draft,
        _: &[RowKey],
    ) -> Result<Batch, Refusal> {
        Ok(Batch::new().put(row))
    }
}

struct OpenedCore {
    memory: BatchMemory,
    access: OwnerAccess,
}

impl CoreCalls for OpenedCore {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!("not called by origin_move")
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!("not called by origin_move")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("not called by origin_move")
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("not called by origin_move")
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &self.memory
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn owner_access(&self) -> OwnerAccess {
        self.access
    }
}

fn check_declaration() {
    let d = declaration();
    core_pack::validate(&d).expect("git declaration validates");
    assert_eq!(owner_open_key(verbs::ORIGIN_MOVE.as_str()), Some(KEY));
    assert_eq!(d.keys.len(), 1);
    let expected = KeyDecl::new(
        KEY,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky();
    assert_eq!(d.keys[0], expected);
    let power = setting_key_power(&KEY).expect("setting key power");
    assert!(!d.grant_asked.powers.contains(&power));
    assert!(!d.grant_asked.powers.contains(&verbs::ORIGIN_MOVE));
    assert!(d.words.role_presets.is_empty());
    for verb in [verbs::PUSH, verbs::PUSH_FORCE, verbs::WORKTREE] {
        let forbidden = owner_open_key(verb.as_str()).expect("key shape");
        assert!(d.keys.iter().all(|k| k.name != forbidden));
    }
    let push = d.verbs.iter().find(|v| v.name == verbs::PUSH).unwrap();
    let force = d
        .verbs
        .iter()
        .find(|v| v.name == verbs::PUSH_FORCE)
        .unwrap();
    let origin = d
        .verbs
        .iter()
        .find(|v| v.name == verbs::ORIGIN_MOVE)
        .unwrap();
    assert!(!push.effects.contains(&PROTECTED_REF_MOVE_OR_DELETE));
    assert!(force.effects.contains(&PROTECTED_REF_MOVE_OR_DELETE));
    assert!(matches!(
        origin.access,
        Access::Write {
            undo: Undo::Unstated,
            ..
        }
    ));
}

fn open_vault(never_ask: bool) -> Vault {
    let (proxy_decl, proxy_body) = proxy_pack();
    let git_decl = declaration();
    let mut v = Vault::open(
        Build::default()
            .with_pack(pack_code_history::declaration(), pack_code_history::body())
            .with_pack(git_decl.clone(), body())
            .with_pack(proxy_decl.clone(), proxy_body),
    );
    v.install(&pack_code_history::declaration());
    v.install(&git_decl);
    v.install(&proxy_decl);
    v.give(
        pack_holder(&PROXY_PACK),
        None,
        &[verbs::ORIGIN_MOVE, powers::READ],
        Reach::Vault,
    );
    if never_ask {
        v.never_ask_for_reversible_work();
    }
    v
}

fn snapshot_view(v: &mut Vault) -> MapView {
    let rows = v.stored_rows().into_iter().collect();
    v.reopen();
    MapView(rows)
}

fn register_repo(v: &mut Vault, name: &str) -> Id {
    let (out, _) = done(
        call_framed(
            v,
            None,
            pack_code_history::verbs::REPO_REGISTER,
            &RegisterArgs {
                name: name.into(),
                kept: Kept::InVault,
                came_from: String::new(),
            },
            home(),
        ),
        &pack_code_history::verbs::REPO_REGISTER,
    );
    decode::<RepositoryNamed>(&out).repository
}

fn seen_origin(v: &mut Vault, who: Option<&KeyHandle>, repository: Id) -> Option<OriginRow> {
    let (out, _) = done(
        call_framed(v, who, verbs::REFS, &RefsArgs { repository }, home()),
        &verbs::REFS,
    );
    decode::<RefsSeen>(&out).origin
}

fn give(v: &mut Vault, who: LetIn, role: Option<Name>, powers: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(who.person),
        role,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn owner_root_grant(v: &mut Vault) -> GrantId {
    let owner = Holder::person(v.owner_person());
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    let owners: Vec<_> = shown
        .grants
        .iter()
        .filter(|(g, state)| g.role == Some(roles::OWNER) && *state == GrantState::Standing)
        .collect();
    assert_eq!(owners.len(), 1);
    assert_eq!(owners[0].0.holder, owner);
    owners[0].0.id
}

fn set_key(v: &mut Vault, key: Name, open: bool) {
    let answer = v.set(None, key, Value::Bool(open));
    v.done_or_confirmed(answer, &setting::SET);
}

fn move_closed(
    v: &mut Vault,
    who: LetIn,
    ordinary: Id,
    repository: Id,
    machine: Id,
    expected_origin: Option<OriginRow>,
) {
    let (denial, receipt) = refused_with_receipt(call_framed(
        v,
        Some(&who.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository,
            machine,
        },
        home(),
    ));
    assert_eq!(denial.word, OPENING_REQUIRED);
    let receipt = receipt.expect("refused receipt");
    assert_eq!(receipt.end, ReceiptEnd::Refused);
    assert_eq!(receipt.actor, Holder::person(who.person));
    assert_eq!(receipt.under, [ordinary]);
    assert_eq!(seen_origin(v, None, repository), expected_origin);
}

fn move_applied(
    v: &mut Vault,
    who: Option<LetIn>,
    repository: Id,
    machine: Id,
    expected_number: u64,
    expected_under: &[Id],
) -> OriginRow {
    let actor_id = match who {
        Some(person) => person.person.0,
        None => v.owner_person().0,
    };
    let answer = call_framed(
        v,
        who.as_ref().map(|p| &p.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository,
            machine,
        },
        home(),
    );
    let (out, receipt) = done(answer, &verbs::ORIGIN_MOVE);
    let moved: OriginMoved = decode(&out);
    assert_eq!(
        moved,
        OriginMoved {
            number: expected_number
        }
    );

    let expected_row = OriginRow {
        repository,
        machine,
        number: expected_number,
    };
    let key = RowKey::by_id(kinds::ORIGIN, repository);
    assert!(receipt.changed.contains(&key));
    let rows: BTreeMap<_, _> = v.stored_rows().into_iter().collect();
    v.reopen();
    let row = &rows[&key];
    assert_eq!(row.place, home());
    assert_eq!(row.stamp.who, actor_id);
    assert_eq!(row.stamp.basis, receipt.id.0);
    assert_eq!(row.read_in_form::<OriginRow>().unwrap(), expected_row);

    let head = RowKey::by_id(TABLE_RECEIPT, receipt.id.0);
    let stored: Receipt = rows[&head].read_in_form().unwrap();
    assert_eq!(
        stored,
        Receipt {
            changed: Vec::new(),
            ..receipt
        }
    );
    assert_eq!(stored.actor, Holder::person(actor_id));
    assert_eq!(stored.for_whom, stored.actor);
    assert_eq!(stored.verb, verbs::ORIGIN_MOVE);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.word, Some(words::ORIGIN_MOVED));
    assert_eq!(stored.outer, None);
    assert!(stored.proved.is_some());
    assert_eq!(stored.under, expected_under);

    assert_eq!(seen_origin(v, None, repository), Some(expected_row.clone()));
    if let Some(person) = who {
        assert_eq!(
            seen_origin(v, Some(&person.key), repository),
            Some(expected_row.clone())
        );
    }
    expected_row
}

fn check_nested_closed(
    v: &mut Vault,
    who: Option<LetIn>,
    repository: Id,
    expected_origin: Option<OriginRow>,
) {
    let args = OriginMoveArgs {
        repository,
        machine: id("nested-machine"),
    };
    let answer = v.call(
        who.map(|p| p.key),
        PROXY_MOVE,
        ActInput {
            args: postcard::to_allocvec(&args).expect("plain data"),
            ..ActInput::default()
        },
        home(),
    );
    let (out, outer) = done(answer, &PROXY_MOVE);
    assert_eq!(outer.under.len(), 1);
    let res: ProxyResult = decode(&out);
    assert_eq!(res.done, None);
    assert_eq!(res.refused.as_deref(), Some(words::NOT_THE_OWNER.as_str()));
    assert_eq!(seen_origin(v, None, repository), expected_origin);
}

fn check_force_and_visibility_boundaries(
    v: &mut Vault,
    caller: LetIn,
    repository: Id,
    current: &OriginRow,
) {
    // Visibility: wrong place and missing repository both refuse with git.not_there.
    let elsewhere_ans = call_framed(
        v,
        Some(&caller.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository,
            machine: id("elsewhere-machine"),
        },
        elsewhere(),
    );
    assert_eq!(refused(elsewhere_ans).word, words::NOT_THERE);

    let missing_ans = call_framed(
        v,
        Some(&caller.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: id("no-such-repository"),
            machine: id("missing-machine"),
        },
        home(),
    );
    assert_eq!(refused(missing_ans).word, words::NOT_THERE);
    assert_eq!(seen_origin(v, None, repository), Some(current.clone()));

    // Force guard unchanged: plain move and delete on git.push still answer git.needs_push_force.
    for moves in [
        vec![update("refs/heads/main", Some(1), Some(2))],
        vec![update("refs/heads/main", Some(1), None)],
    ] {
        let plain = call_framed(
            v,
            Some(&caller.key),
            verbs::PUSH,
            &PushArgs {
                repository,
                expect_origin: current.number,
                moves,
            },
            home(),
        );
        let denial = refused(plain);
        assert_eq!(denial.word, words::NEEDS_PUSH_FORCE);
        assert!(denial.why.contains("git.push.force"));
    }
    assert_eq!(seen_origin(v, None, repository), Some(current.clone()));
}

fn check_competing_and_held_moves() {
    let mut v = open_vault(false);
    let owner_root = owner_root_grant(&mut v);
    let key_power = setting_key_power(&KEY).expect("setting key power");
    let repo = register_repo(&mut v, "race-repo");
    let initial = move_applied(&mut v, None, repo, id("race-m1"), 1, &[owner_root.0]);

    // Closed non-Owner under default Check-in: held, confirmed by Owner, then refused git.not_the_owner.
    let closed_caller = v.let_in("Observer", None);
    give(
        &mut v,
        closed_caller,
        Some(roles::MEMBER),
        &[verbs::ORIGIN_MOVE, verbs::REFS, powers::READ],
    );
    let closed_held = call_framed(
        &mut v,
        Some(&closed_caller.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: repo,
            machine: id("closed-held-machine"),
        },
        home(),
    );
    let closed_words: Vec<Name> = match closed_held {
        CallAnswer::Held { held, .. } => {
            v.answer_the_ask_of(held);
            v.ticks_and_refusals(8)
                .1
                .into_iter()
                .map(|r| r.word)
                .collect()
        }
        other => vec![refused(other).word],
    };
    assert_eq!(closed_words, vec![OPENING_REQUIRED]);
    assert_eq!(seen_origin(&mut v, None, repo), Some(initial));

    // Two opened non-Owner callers submit competing moves (confirming any Held asks):
    // both land with distinct monotonic numbers and never share a number.
    let mover_a = v.let_in("OperatorA", None);
    let mover_b = v.let_in("OperatorB", None);
    for who in [mover_a, mover_b] {
        give(
            &mut v,
            who,
            Some(roles::MEMBER),
            &[verbs::ORIGIN_MOVE, verbs::REFS, powers::READ],
        );
        give(&mut v, who, None, std::slice::from_ref(&key_power));
    }
    let mut held_calls = Vec::new();
    let mut direct_numbers = Vec::new();
    for (who, label) in [(mover_a, "race-m2"), (mover_b, "race-m3")] {
        match call_framed(
            &mut v,
            Some(&who.key),
            verbs::ORIGIN_MOVE,
            &OriginMoveArgs {
                repository: repo,
                machine: id(label),
            },
            home(),
        ) {
            CallAnswer::Done { output, receipt } => {
                assert_eq!(receipt.end, ReceiptEnd::Applied);
                direct_numbers.push(decode::<OriginMoved>(&output).number);
            }
            CallAnswer::Held { held, receipt } => {
                held_calls.push((held, receipt.call));
            }
            other => panic!("opened competing move must apply or hold: {other:?}"),
        }
    }
    if !held_calls.is_empty() {
        for (held, _) in &held_calls {
            v.answer_the_ask_of(*held);
        }
        let (receipts, refusals) = v.ticks_and_refusals(8);
        assert!(refusals.is_empty(), "unexpected refusals: {refusals:?}");
        for (_, call_id) in &held_calls {
            assert_eq!(
                receipts
                    .iter()
                    .filter(|r| r.call == *call_id && r.end == ReceiptEnd::Applied)
                    .count(),
                1
            );
        }
    }
    if direct_numbers.len() == 2 {
        assert_eq!(direct_numbers, vec![2, 3]);
    }
    let after_human = seen_origin(&mut v, None, repo).expect("origin stands");
    assert_eq!(
        after_human.number, 3,
        "competing moves cannot share a number"
    );

    // Two opened agents under default Check-in (no never_ask): held moves confirm and land sequentially,
    // and revoking an opening Grant while a move is Held refuses it when resumed.
    let this_machine = v.host().gate().machine();
    let agent_a = v.let_in_agent("WorkerA", None);
    let agent_b = v.let_in_agent("WorkerB", None);
    let agent_c = v.let_in_agent("WorkerC", None);
    let mut agent_c_grant = None;
    for who in [agent_a, agent_b, agent_c] {
        let name_ans = v.owner_answer(
            NAME_AGENT,
            &(who.person.0, this_machine, None::<Id>),
            log_place(),
        );
        v.done_or_confirmed(name_ans, &NAME_AGENT);
        give(
            &mut v,
            who,
            Some(roles::MEMBER),
            &[verbs::ORIGIN_MOVE, verbs::REFS, powers::READ],
        );
        let g = give(&mut v, who, None, std::slice::from_ref(&key_power));
        if who.person == agent_c.person {
            agent_c_grant = Some(g);
        }
    }
    let mut agent_held = Vec::new();
    for (who, label) in [(agent_a, "race-m4"), (agent_b, "race-m5")] {
        match call_framed(
            &mut v,
            Some(&who.key),
            verbs::ORIGIN_MOVE,
            &OriginMoveArgs {
                repository: repo,
                machine: id(label),
            },
            home(),
        ) {
            CallAnswer::Done { receipt, .. } => assert_eq!(receipt.end, ReceiptEnd::Applied),
            CallAnswer::Held { held, receipt } => agent_held.push((held, receipt.call)),
            other => panic!("opened agent move must apply or hold: {other:?}"),
        }
    }
    if !agent_held.is_empty() {
        for (held, _) in &agent_held {
            v.answer_the_ask_of(*held);
        }
        let (receipts, refusals) = v.ticks_and_refusals(8);
        assert!(refusals.is_empty(), "unexpected refusals: {refusals:?}");
        for (_, call_id) in &agent_held {
            assert_eq!(
                receipts
                    .iter()
                    .filter(|r| r.call == *call_id && r.end == ReceiptEnd::Applied)
                    .count(),
                1
            );
        }
    }
    let after_agents = seen_origin(&mut v, None, repo).expect("origin stands");
    assert_eq!(
        after_agents.number, 5,
        "competing agent moves cannot share a number"
    );

    if let CallAnswer::Held { held: held_c, .. } = call_framed(
        &mut v,
        Some(&agent_c.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: repo,
            machine: id("revoked-while-held"),
        },
        home(),
    ) {
        let taken = v.owner_answer(
            grant::TAKE_BACK,
            &TakeBack {
                grant: agent_c_grant.expect("agent_c grant"),
            },
            log_place(),
        );
        v.done_or_confirmed(taken, &grant::TAKE_BACK);
        v.answer_the_ask_of(held_c);
        let (_, refusals) = v.ticks_and_refusals(8);
        assert_eq!(
            refusals.iter().map(|r| r.word.clone()).collect::<Vec<_>>(),
            vec![OPENING_REQUIRED]
        );
        assert_eq!(seen_origin(&mut v, None, repo), Some(after_agents.clone()));
    }
    let before_cas_number = seen_origin(&mut v, None, repo)
        .expect("origin stands")
        .number;

    // Same-version batch conflict check on the real GitBody against one snapshot:
    // two moves reading the same version (or both seeing Absent) expect that exact version/Absent
    // so the store cannot accept both same-version moves.
    let git_body = body();
    let origin_key = RowKey::by_id(kinds::ORIGIN, repo);
    let owner_id = v.owner_person();
    let cx = ActContext {
        actor: Holder::person(mover_a.person),
        for_whom: Holder::person(mover_a.person),
        place: home(),
        settings: SettingsInForce::default(),
        at: Moment(1_000),
        act: id("cas-call"),
        scope: ScopeValue::nothing(mover_a.person.0, Moment(1_000)),
    };
    let core = OpenedCore {
        memory: BatchMemory,
        access: OwnerAccess::Named {
            grant: GrantId(id("opened-grant")),
            giver: owner_id,
        },
    };
    let snapshot = snapshot_view(&mut v);
    let expected_version = snapshot
        .get(&origin_key)
        .expect("origin row exists at number 3")
        .version();
    let batch_a = git_body
        .call(
            &verbs::ORIGIN_MOVE,
            &cx,
            &snapshot,
            &frame(
                &OriginMoveArgs {
                    repository: repo,
                    machine: id("cas-a"),
                },
                home(),
            )
            .encode(),
            &core,
        )
        .expect("first same-version move builds batch");
    let batch_b = git_body
        .call(
            &verbs::ORIGIN_MOVE,
            &cx,
            &snapshot,
            &frame(
                &OriginMoveArgs {
                    repository: repo,
                    machine: id("cas-b"),
                },
                home(),
            )
            .encode(),
            &core,
        )
        .expect("second same-version move builds batch");
    let next_num = before_cas_number + 1;
    assert_eq!(
        decode::<OriginMoved>(&batch_a.output),
        OriginMoved { number: next_num }
    );
    assert_eq!(
        decode::<OriginMoved>(&batch_b.output),
        OriginMoved { number: next_num }
    );
    let want_version = Expectation {
        key: origin_key.clone(),
        is: Expected::Version(expected_version),
    };
    assert!(batch_a.batch.expects.contains(&want_version));
    assert!(batch_b.batch.expects.contains(&want_version));

    // Committing one move advances the stored row version, invalidating the stale same-version expectation.
    move_applied(
        &mut v,
        None,
        repo,
        id("cas-winner"),
        next_num,
        &[owner_root.0],
    );
    let after_version = snapshot_view(&mut v)
        .get(&origin_key)
        .expect("origin row exists at number 4")
        .version();
    assert_ne!(after_version, expected_version);

    // Same check for two competing initial moves when no origin row exists yet (Expected::Absent).
    let fresh_repo = register_repo(&mut v, "fresh-cas-repo");
    let fresh_key = RowKey::by_id(kinds::ORIGIN, fresh_repo);
    let snap_absent = snapshot_view(&mut v);
    assert!(snap_absent.get(&fresh_key).is_none());
    for label in ["init-a", "init-b"] {
        let ans = git_body
            .call(
                &verbs::ORIGIN_MOVE,
                &cx,
                &snap_absent,
                &frame(
                    &OriginMoveArgs {
                        repository: fresh_repo,
                        machine: id(label),
                    },
                    home(),
                )
                .encode(),
                &core,
            )
            .expect("initial move builds batch");
        assert_eq!(
            decode::<OriginMoved>(&ans.output),
            OriginMoved { number: 1 }
        );
        assert!(ans.batch.expects.contains(&Expectation {
            key: fresh_key.clone(),
            is: Expected::Absent,
        }));
    }
    move_applied(
        &mut v,
        None,
        fresh_repo,
        id("init-winner"),
        1,
        &[owner_root.0],
    );
    assert!(snapshot_view(&mut v).get(&fresh_key).is_some());
}

#[test]
fn owner_key_origin() {
    check_declaration();

    let mut v = open_vault(true);
    let owner_root = owner_root_grant(&mut v);
    let repo = register_repo(&mut v, "primary-repo");
    let key_power = setting_key_power(&KEY).expect("setting key power");

    // 1. Owner direct: initial move sets number 1 with only Owner's root Grant (no opening slot).
    let m1 = move_applied(&mut v, None, repo, id("machine-1"), 1, &[owner_root.0]);
    assert_eq!(
        refused(call_framed(
            &mut v,
            None,
            verbs::PUSH,
            &PushArgs {
                repository: repo,
                expect_origin: 0,
                moves: vec![update("refs/heads/main", None, Some(1))],
            },
            home(),
        ))
        .word,
        words::NOT_ORIGIN_HERE
    );

    // 2. Eligible non-Owner with ordinary verb power explicitly from Owner, no K -> closed.
    let mover = v.let_in("Engineer", None);
    let ordinary = give(
        &mut v,
        mover,
        Some(roles::MEMBER),
        &[
            verbs::ORIGIN_MOVE,
            verbs::REFS,
            verbs::PUSH,
            verbs::PUSH_FORCE,
            PROXY_MOVE,
            powers::READ,
        ],
    );
    move_closed(
        &mut v,
        mover,
        ordinary.0,
        repo,
        id("denied-1"),
        Some(m1.clone()),
    );

    // 3. Distinct non-Owner attempting to grant setting.key.<K> -> still closed.
    let giver = v.let_in("Reviewer", None);
    give(
        &mut v,
        giver,
        Some(roles::MEMBER),
        &[powers::GIVE, key_power.clone()],
    );
    let pass = Give::new(
        Holder::person(mover.person),
        None,
        [key_power.clone()].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, passed) = done(
        v.call_signed(&giver.key, grant::GIVE, &pass, log_place()),
        &grant::GIVE,
    );
    assert_eq!(passed.actor, Holder::person(giver.person));
    move_closed(
        &mut v,
        mover,
        ordinary.0,
        repo,
        id("denied-2"),
        Some(m1.clone()),
    );

    // 4. Sibling key separation (both Grant and Setting = true on a sibling owner_open key stay closed).
    let sibling = owner_open_key("vault.receipts").expect("sibling key");
    let sibling_power = setting_key_power(&sibling).expect("sibling power");
    give(&mut v, mover, None, &[sibling_power]);
    move_closed(
        &mut v,
        mover,
        ordinary.0,
        repo,
        id("denied-3"),
        Some(m1.clone()),
    );
    set_key(&mut v, sibling.clone(), true);
    move_closed(
        &mut v,
        mover,
        ordinary.0,
        repo,
        id("denied-4"),
        Some(m1.clone()),
    );
    set_key(&mut v, sibling, false);

    // 5. Separate direct Owner Grant naming setting.key.<K> -> opens only direct git.origin.move.
    let opening = give(&mut v, mover, None, std::slice::from_ref(&key_power));
    check_nested_closed(&mut v, None, repo, Some(m1.clone()));
    check_nested_closed(&mut v, Some(mover), repo, Some(m1.clone()));
    check_force_and_visibility_boundaries(&mut v, mover, repo, &m1);

    // Owner's own plain delete passes the force guard; mover's git.push.force still holds for ask.
    let delete_args = PushArgs {
        repository: repo,
        expect_origin: m1.number,
        moves: vec![update("refs/heads/main", Some(1), None)],
    };
    assert_eq!(
        refused(call_framed(&mut v, None, verbs::PUSH, &delete_args, home())).word,
        words::REF_MOVED
    );
    let forced = call_framed(
        &mut v,
        Some(&mover.key),
        verbs::PUSH_FORCE,
        &delete_args,
        home(),
    );
    let CallAnswer::Held { held, .. } = forced else {
        panic!("git.push.force must remain held by PROTECTED_REF_MOVE_OR_DELETE: {forced:?}");
    };
    v.answer_the_ask_of(held);
    let (_, force_refusals) = v.ticks_and_refusals(8);
    assert_eq!(
        force_refusals
            .iter()
            .filter(|r| r.word == words::REF_MOVED)
            .count(),
        1
    );

    let m2 = move_applied(
        &mut v,
        Some(mover),
        repo,
        id("machine-2"),
        2,
        &[ordinary.0, opening.0],
    );
    // Stale push expecting origin 1 is refused with git.not_origin_here and reveals no number; origin 2 passes origin check.
    let stale_denial = refused(call_framed(
        &mut v,
        Some(&mover.key),
        verbs::PUSH,
        &PushArgs {
            repository: repo,
            expect_origin: 1,
            moves: vec![update("refs/heads/next", None, Some(1))],
        },
        home(),
    ));
    assert_eq!(stale_denial.word, words::NOT_ORIGIN_HERE);
    assert!(!stale_denial.why.chars().any(|c| c.is_ascii_digit()));
    assert_eq!(
        refused(call_framed(
            &mut v,
            Some(&mover.key),
            verbs::PUSH,
            &PushArgs {
                repository: repo,
                expect_origin: 2,
                moves: vec![update("refs/heads/next", None, Some(1))],
            },
            home(),
        ))
        .word,
        words::REF_REFUSED
    );
    // Opening confers authority, not Owner identity.
    assert_eq!(owner_root_grant(&mut v), owner_root);

    // Agent eligibility: an agent named on this machine is an eligible person for a named opening,
    // while its plain push delete still needs git.push.force.
    let agent = v.let_in_agent("Automaton", None);
    let this_machine = v.host().gate().machine();
    let name_agent = v.owner_answer(
        NAME_AGENT,
        &(agent.person.0, this_machine, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(name_agent, &NAME_AGENT);
    let agent_ordinary = give(
        &mut v,
        agent,
        Some(roles::MEMBER),
        &[verbs::ORIGIN_MOVE, verbs::REFS, verbs::PUSH, powers::READ],
    );
    move_closed(
        &mut v,
        agent,
        agent_ordinary.0,
        repo,
        id("agent-denied"),
        Some(m2.clone()),
    );
    let agent_opening = give(&mut v, agent, None, std::slice::from_ref(&key_power));
    let m3 = move_applied(
        &mut v,
        Some(agent),
        repo,
        id("machine-3"),
        3,
        &[agent_ordinary.0, agent_opening.0],
    );
    assert_eq!(
        refused(call_framed(
            &mut v,
            Some(&agent.key),
            verbs::PUSH,
            &PushArgs {
                repository: repo,
                expect_origin: m3.number,
                moves: vec![update("refs/heads/main", Some(1), None)],
            },
            home(),
        ))
        .word,
        words::NEEDS_PUSH_FORCE
    );

    // 6. Owner takes back the Grant once -> fresh call closes while ordinary power stands.
    let take_back = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant: opening }, log_place());
    v.done_or_confirmed(take_back, &grant::TAKE_BACK);
    move_closed(
        &mut v,
        mover,
        ordinary.0,
        repo,
        id("after-revoke"),
        Some(m3.clone()),
    );
    assert_eq!(
        seen_origin(&mut v, Some(&mover.key), repo),
        Some(m3.clone())
    );
    assert_eq!(
        refused(call_framed(
            &mut v,
            Some(&mover.key),
            verbs::PUSH,
            &PushArgs {
                repository: repo,
                expect_origin: m3.number,
                moves: vec![update("refs/heads/after-revoke", None, Some(1))],
            },
            home(),
        ))
        .word,
        words::REF_REFUSED
    );

    // 7. Setting K = true (Change One) opens with Setting basis; K = false closes again.
    set_key(&mut v, KEY, true);
    check_nested_closed(&mut v, Some(mover), repo, Some(m3.clone()));
    check_force_and_visibility_boundaries(&mut v, mover, repo, &m3);
    let m4 = move_applied(
        &mut v,
        Some(mover),
        repo,
        id("machine-4"),
        4,
        &[ordinary.0, owner_open_setting_basis(&KEY)],
    );
    // Owner direct still uses only Owner's root Grant even while K = true.
    let m5 = move_applied(&mut v, None, repo, id("machine-5"), 5, &[owner_root.0]);
    assert_eq!(m4.number + 1, m5.number);
    set_key(&mut v, KEY, false);
    move_closed(&mut v, mover, ordinary.0, repo, id("after-close"), Some(m5));

    // 8. Competing held moves and same-version CAS checks.
    check_competing_and_held_moves();
}

const EXPECTED_OPENING_WHY: &str = "An Owner opening is required for git.owner_open.origin.move.";

struct BenchCore {
    memory: BatchMemory,
    called_by_body: bool,
    access: OwnerAccess,
    owner_access_calls: Cell<usize>,
    deny_calls: RefCell<Vec<Refusal>>,
}

impl BenchCore {
    fn new(called_by_body: bool, access: OwnerAccess) -> Self {
        Self {
            memory: BatchMemory,
            called_by_body,
            access,
            owner_access_calls: Cell::new(0),
            deny_calls: RefCell::new(Vec::new()),
        }
    }
}

impl CoreCalls for BenchCore {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!("not called by origin_move")
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!("not called by origin_move")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("not called by origin_move")
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("not called by origin_move")
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &self.memory
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn called_by_a_body(&self) -> bool {
        self.called_by_body
    }
    fn owner_access(&self) -> OwnerAccess {
        self.owner_access_calls
            .set(self.owner_access_calls.get() + 1);
        self.access
    }
    fn deny_opening(&self, family: Refusal) -> Refusal {
        self.deny_calls.borrow_mut().push(family.clone());
        family
    }
}

fn assert_opening_required_refusal(denial: &Refusal) {
    assert_eq!(denial.word, OPENING_REQUIRED);
    assert_eq!(denial.why, EXPECTED_OPENING_WHY);
    assert_eq!(opening_key(denial, &verbs::ORIGIN_MOVE), Some(KEY));
}

fn assert_refused_receipt_recorded(v: &mut Vault, receipt: &Receipt, expected_actor: Holder) {
    assert_eq!(receipt.end, ReceiptEnd::Refused);
    assert_eq!(receipt.word, Some(OPENING_REQUIRED));
    assert_eq!(receipt.actor, expected_actor);
    assert_eq!(receipt.verb, verbs::ORIGIN_MOVE);
    assert!(
        receipt
            .changed
            .iter()
            .all(|k| !k.table.as_str().starts_with("git."))
    );

    let rows = snapshot_view(v);
    let head = RowKey::by_id(TABLE_RECEIPT, receipt.id.0);
    let stored: Receipt = rows
        .get(&head)
        .expect("refused receipt row stored")
        .read_in_form()
        .expect("refused receipt decodes");
    assert_eq!(stored.end, ReceiptEnd::Refused);
    assert_eq!(stored.word, Some(OPENING_REQUIRED));
    assert_eq!(stored.verb, verbs::ORIGIN_MOVE);
    assert_eq!(stored.actor, expected_actor);
    assert!(stored.changed.is_empty());
}

#[test]
fn opening_signal_origin() {
    // 1. Late form with no wait in the way: direct closed caller with ordinary power.
    let mut v = open_vault(true);
    let owner_root = owner_root_grant(&mut v);
    let repo = register_repo(&mut v, "signal-repo");
    let no_origin_repo = register_repo(&mut v, "signal-no-origin-repo");
    let initial = move_applied(&mut v, None, repo, id("signal-m1"), 1, &[owner_root.0]);
    let origin_key = RowKey::by_id(kinds::ORIGIN, repo);
    let before_version = snapshot_view(&mut v)
        .get(&origin_key)
        .expect("standing origin row")
        .version();

    let caller = v.let_in("DirectCaller", None);
    let ordinary = give(
        &mut v,
        caller,
        Some(roles::MEMBER),
        &[
            verbs::ORIGIN_MOVE,
            verbs::REFS,
            verbs::PUSH,
            verbs::PUSH_FORCE,
            PROXY_MOVE,
            powers::READ,
        ],
    );

    // 1a. Present repository at home(): gate.opening_required + exact why + opening_key + receipt + zero write.
    let (denial_present, receipt_present) = refused_with_receipt(call_framed(
        &mut v,
        Some(&caller.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: repo,
            machine: id("signal-closed-present"),
        },
        home(),
    ));
    assert_opening_required_refusal(&denial_present);
    let receipt_present = receipt_present.expect("refused receipt for present repo");
    assert_eq!(receipt_present.under, [ordinary.0]);
    assert_refused_receipt_recorded(&mut v, &receipt_present, Holder::person(caller.person));
    assert_eq!(seen_origin(&mut v, None, repo), Some(initial.clone()));
    assert_eq!(
        snapshot_view(&mut v)
            .get(&origin_key)
            .expect("standing origin row unchanged")
            .version(),
        before_version
    );

    // 1b. Absent repository: byte-for-byte identical refusal (no existence oracle) and zero write.
    let absent_repo = id("signal-absent-repo");
    let (denial_absent, receipt_absent) = refused_with_receipt(call_framed(
        &mut v,
        Some(&caller.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: absent_repo,
            machine: id("signal-closed-absent"),
        },
        home(),
    ));
    assert_eq!(denial_absent, denial_present);
    assert_opening_required_refusal(&denial_absent);
    let receipt_absent = receipt_absent.expect("refused receipt for absent repo");
    assert_eq!(receipt_absent.under, [ordinary.0]);
    assert_refused_receipt_recorded(&mut v, &receipt_absent, Holder::person(caller.person));
    assert!(
        snapshot_view(&mut v)
            .get(&RowKey::by_id(kinds::ORIGIN, absent_repo))
            .is_none()
    );

    // 1c. Out-of-place repository and repository with no origin yet: identical refusal, no leak.
    let (denial_elsewhere, receipt_elsewhere) = refused_with_receipt(call_framed(
        &mut v,
        Some(&caller.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: repo,
            machine: id("signal-closed-elsewhere"),
        },
        elsewhere(),
    ));
    assert_eq!(denial_elsewhere, denial_present);
    assert_refused_receipt_recorded(
        &mut v,
        &receipt_elsewhere.expect("refused receipt at elsewhere"),
        Holder::person(caller.person),
    );

    let (denial_no_origin, receipt_no_origin) = refused_with_receipt(call_framed(
        &mut v,
        Some(&caller.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: no_origin_repo,
            machine: id("signal-closed-no-origin"),
        },
        home(),
    ));
    assert_eq!(denial_no_origin, denial_present);
    assert_refused_receipt_recorded(
        &mut v,
        &receipt_no_origin.expect("refused receipt for no-origin repo"),
        Holder::person(caller.person),
    );
    assert_eq!(seen_origin(&mut v, None, no_origin_repo), None);
    assert_eq!(seen_origin(&mut v, None, repo), Some(initial.clone()));
    assert_eq!(
        snapshot_view(&mut v)
            .get(&origin_key)
            .expect("standing origin row unchanged")
            .version(),
        before_version
    );

    // 2. Independent refusal controls while K is closed.
    // 2a. Nested call (called_by_a_body()) keeps git.not_the_owner (NOT gate.opening_required).
    check_nested_closed(&mut v, Some(caller), repo, Some(initial.clone()));
    check_nested_closed(&mut v, None, repo, Some(initial.clone()));
    assert_eq!(
        opening_key(
            &Refusal::new(words::NOT_THE_OWNER, "nested control"),
            &verbs::ORIGIN_MOVE
        ),
        None
    );

    // 2b. Unrelated push refusals keep their own words while K is closed.
    let stale = refused(call_framed(
        &mut v,
        Some(&caller.key),
        verbs::PUSH,
        &PushArgs {
            repository: repo,
            expect_origin: 0,
            moves: vec![update("refs/heads/next", None, Some(1))],
        },
        home(),
    ));
    assert_eq!(stale.word, words::NOT_ORIGIN_HERE);
    assert_eq!(opening_key(&stale, &verbs::PUSH), None);

    let needs_force = refused(call_framed(
        &mut v,
        Some(&caller.key),
        verbs::PUSH,
        &PushArgs {
            repository: repo,
            expect_origin: initial.number,
            moves: vec![update("refs/heads/main", Some(1), None)],
        },
        home(),
    ));
    assert_eq!(needs_force.word, words::NEEDS_PUSH_FORCE);
    assert_eq!(opening_key(&needs_force, &verbs::PUSH), None);

    let missing_objs = refused(call_framed(
        &mut v,
        Some(&caller.key),
        verbs::PUSH,
        &PushArgs {
            repository: repo,
            expect_origin: initial.number,
            moves: vec![update("refs/heads/next", None, Some(1))],
        },
        home(),
    ));
    assert_eq!(missing_objs.word, words::REF_REFUSED);
    assert_eq!(opening_key(&missing_objs, &verbs::PUSH), None);

    // 2c. Ordinary / framing refusals on git.origin.move keep their own words while K is closed.
    let bad_args = refused(v.call(
        Some(caller.key.clone()),
        verbs::ORIGIN_MOVE,
        ActInput {
            place: Some(home()),
            args: vec![0xff, 0xff],
            ..ActInput::default()
        },
        home(),
    ));
    assert_eq!(bad_args.word, words::INVALID);
    assert_eq!(opening_key(&bad_args, &verbs::ORIGIN_MOVE), None);

    let unpowered = v.let_in("UnpoweredCaller", None);
    give(
        &mut v,
        unpowered,
        Some(roles::MEMBER),
        &[verbs::REFS, powers::READ],
    );
    let missing_power = refused(call_framed(
        &mut v,
        Some(&unpowered.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: repo,
            machine: id("unpowered-move"),
        },
        home(),
    ));
    assert_eq!(missing_power.word, grant_words::MISSING_POWER);
    assert_eq!(opening_key(&missing_power, &verbs::ORIGIN_MOVE), None);

    // 3. Late form under a policy that asks: stays held first, then ends in gate.opening_required + K
    // after the ask's go with nothing written; and an opened caller still waits under the ask policy.
    let mut v_ask = open_vault(false);
    let ask_owner_root = owner_root_grant(&mut v_ask);
    let ask_repo = register_repo(&mut v_ask, "signal-ask-repo");
    let ask_initial = move_applied(
        &mut v_ask,
        None,
        ask_repo,
        id("signal-ask-m1"),
        1,
        &[ask_owner_root.0],
    );
    let ask_origin_key = RowKey::by_id(kinds::ORIGIN, ask_repo);
    let ask_before_version = snapshot_view(&mut v_ask)
        .get(&ask_origin_key)
        .expect("ask standing origin row")
        .version();

    // The Owner's row -> Check-in asks before this caller's REVERSIBLE_WORK.
    let ask_caller = v_ask.let_in("AskCaller", None);
    give(
        &mut v_ask,
        ask_caller,
        None,
        &[verbs::ORIGIN_MOVE, verbs::REFS, powers::READ],
    );
    v_ask.always_ask_for_reversible_work_of(ask_caller.person);

    // 3a. Closed caller on present repository under ask policy.
    let held_present = call_framed(
        &mut v_ask,
        Some(&ask_caller.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: ask_repo,
            machine: id("signal-ask-closed-present"),
        },
        home(),
    );
    let CallAnswer::Held {
        held,
        receipt: held_rec,
    } = held_present
    else {
        panic!("closed caller under ask policy must stay held on first answer: {held_present:?}");
    };
    assert_eq!(
        seen_origin(&mut v_ask, None, ask_repo),
        Some(ask_initial.clone())
    );
    v_ask.answer_the_ask_of(held);
    let (resumed_receipts, resumed_refusals) = v_ask.ticks_and_refusals(8);
    assert_eq!(resumed_refusals.len(), 1);
    assert_opening_required_refusal(&resumed_refusals[0]);
    let matching_present: Vec<_> = resumed_receipts
        .iter()
        .filter(|r| r.call == held_rec.call && r.end == ReceiptEnd::Refused)
        .collect();
    assert_eq!(matching_present.len(), 1);
    assert_refused_receipt_recorded(
        &mut v_ask,
        matching_present[0],
        Holder::person(ask_caller.person),
    );
    assert_eq!(
        seen_origin(&mut v_ask, None, ask_repo),
        Some(ask_initial.clone())
    );
    assert_eq!(
        snapshot_view(&mut v_ask)
            .get(&ask_origin_key)
            .expect("ask origin row unchanged")
            .version(),
        ask_before_version
    );

    // 3b. Closed caller on absent repository under ask policy: identical post-go refusal, nothing written.
    let ask_absent_repo = id("signal-ask-absent-repo");
    let held_absent = call_framed(
        &mut v_ask,
        Some(&ask_caller.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: ask_absent_repo,
            machine: id("signal-ask-closed-absent"),
        },
        home(),
    );
    let CallAnswer::Held {
        held: held_absent_id,
        receipt: held_absent_rec,
    } = held_absent
    else {
        panic!("closed caller on absent repo under ask policy must stay held: {held_absent:?}");
    };
    v_ask.answer_the_ask_of(held_absent_id);
    let (absent_receipts, absent_refusals) = v_ask.ticks_and_refusals(8);
    assert_eq!(absent_refusals.len(), 1);
    assert_eq!(absent_refusals[0], resumed_refusals[0]);
    assert_opening_required_refusal(&absent_refusals[0]);
    let matching_absent: Vec<_> = absent_receipts
        .iter()
        .filter(|r| r.call == held_absent_rec.call && r.end == ReceiptEnd::Refused)
        .collect();
    assert_eq!(matching_absent.len(), 1);
    assert_refused_receipt_recorded(
        &mut v_ask,
        matching_absent[0],
        Holder::person(ask_caller.person),
    );
    assert!(
        snapshot_view(&mut v_ask)
            .get(&RowKey::by_id(kinds::ORIGIN, ask_absent_repo))
            .is_none()
    );

    // 3c. Opened caller still waits under the ask policy, then applies after the ask's go.
    let key_power = setting_key_power(&KEY).expect("setting key power");
    give(
        &mut v_ask,
        ask_caller,
        None,
        std::slice::from_ref(&key_power),
    );
    let opened_held = call_framed(
        &mut v_ask,
        Some(&ask_caller.key),
        verbs::ORIGIN_MOVE,
        &OriginMoveArgs {
            repository: ask_repo,
            machine: id("signal-ask-opened-m2"),
        },
        home(),
    );
    let CallAnswer::Held {
        held: opened_held_id,
        receipt: opened_held_rec,
    } = opened_held
    else {
        panic!("opened caller must still wait under an ask policy: {opened_held:?}");
    };
    assert_eq!(seen_origin(&mut v_ask, None, ask_repo), Some(ask_initial));
    v_ask.answer_the_ask_of(opened_held_id);
    let (opened_receipts, opened_refusals) = v_ask.ticks_and_refusals(8);
    assert!(
        opened_refusals.is_empty(),
        "unexpected refusals: {opened_refusals:?}"
    );
    assert_eq!(
        opened_receipts
            .iter()
            .filter(|r| r.call == opened_held_rec.call && r.end == ReceiptEnd::Applied)
            .count(),
        1
    );
    assert_eq!(
        seen_origin(&mut v_ask, None, ask_repo),
        Some(OriginRow {
            repository: ask_repo,
            machine: id("signal-ask-opened-m2"),
            number: 2,
        })
    );

    // 4. No-Gate bench returns the family's old word (git.not_the_owner) and nested bench never calls deny_opening.
    let git_body = body();
    let snap = snapshot_view(&mut v);
    let cx = ActContext {
        actor: Holder::person(caller.person),
        for_whom: Holder::person(caller.person),
        place: home(),
        settings: SettingsInForce::default(),
        at: Moment(1_000),
        act: id("no-gate-call"),
        scope: ScopeValue::nothing(caller.person.0, Moment(1_000)),
    };
    let present_input = frame(
        &OriginMoveArgs {
            repository: repo,
            machine: id("no-gate-present"),
        },
        home(),
    )
    .encode();
    let absent_input = frame(
        &OriginMoveArgs {
            repository: absent_repo,
            machine: id("no-gate-absent"),
        },
        home(),
    )
    .encode();

    // 4a. Default CoreCalls::deny_opening (no Gate) returns git.not_the_owner identically for present and absent repos.
    let closed_core = OpenedCore {
        memory: BatchMemory,
        access: OwnerAccess::Closed,
    };
    let raw_present = git_body
        .call(
            &verbs::ORIGIN_MOVE,
            &cx,
            &snap,
            &present_input,
            &closed_core,
        )
        .expect_err("closed no-Gate bench refuses");
    let raw_absent = git_body
        .call(&verbs::ORIGIN_MOVE, &cx, &snap, &absent_input, &closed_core)
        .expect_err("closed no-Gate bench refuses on absent repo");
    assert_eq!(raw_present.word, words::NOT_THE_OWNER);
    assert_eq!(raw_absent, raw_present);
    assert_eq!(opening_key(&raw_present, &verbs::ORIGIN_MOVE), None);

    // 4b. Direct closed calls deny_opening once with the exact family refusal; nested calls never call deny_opening.
    let direct_bench = BenchCore::new(false, OwnerAccess::Closed);
    let direct_err = git_body
        .call(
            &verbs::ORIGIN_MOVE,
            &cx,
            &snap,
            &present_input,
            &direct_bench,
        )
        .expect_err("direct closed bench refuses");
    assert_eq!(direct_err, raw_present);
    assert_eq!(direct_bench.owner_access_calls.get(), 1);
    assert_eq!(direct_bench.deny_calls.borrow().as_slice(), &[direct_err]);

    for nested_access in [OwnerAccess::Closed, OwnerAccess::Direct] {
        let nested_bench = BenchCore::new(true, nested_access);
        let nested_err = git_body
            .call(
                &verbs::ORIGIN_MOVE,
                &cx,
                &snap,
                &present_input,
                &nested_bench,
            )
            .expect_err("nested bench refuses");
        assert_eq!(nested_err.word, words::NOT_THE_OWNER);
        assert_eq!(nested_bench.owner_access_calls.get(), 0);
        assert!(nested_bench.deny_calls.borrow().is_empty());
    }
}
