//! Owner-key opening matrix and boundary invariants for `git.origin.move`.

use std::collections::BTreeMap;

use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::{grant, machine::NAME_AGENT};
use core_gate::host::CallAnswer;
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::{Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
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
    assert_eq!(denial.word, words::NOT_THE_OWNER);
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
    assert_eq!(closed_words, vec![words::NOT_THE_OWNER]);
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
            vec![words::NOT_THE_OWNER]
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
