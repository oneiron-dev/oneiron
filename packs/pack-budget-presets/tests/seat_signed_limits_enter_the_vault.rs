//! Owner-signed limits enter the vault: `budget.limits.change` keeps ONE direct, signed `policy::Change`
//! in the append-only table `budget.limits`, and `budget.limits.read` and `limits_snapshot` give back
//! what is kept.
//!
//! Through the real Gate (`proofs-host`): the Owner's Authority is kept and read back the same after a
//! reopen; a person who is no Owner tightens and cannot widen; a call another pack's body makes is
//! refused; each error of the policy is refused with its word and keeps nothing. On a bench (the body
//! over a real store, with a core that says what the test asks): an act for someone else, a nested
//! call and a caller who is no person are refused; the exact act again keeps nothing more; the order
//! kept is the order accepted, whatever the acts' ids; and, as a property, the table is the policy's
//! own history, added to and never taken from.

use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Change as StoreChange, Expected, RowKey, Stamp, View, Want,
};
use core_pack_api::words::OWNERS_NOT_TOLD;
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer,
    PortCall, SigningAct,
};
use core_store::{Store, WriteHandle};
use pack_budget_presets::forms::limits_key;
use pack_budget_presets::policy::{
    self, Acts, Change, Class, Entry, Error, Kind, Limit, LineKey, Scope, Snapshot, Tariff,
};
use pack_budget_presets::{
    BudgetBody, PACK, body, declaration, kinds, limits_snapshot, verbs, words,
};
use proofs_host::calling_pack::{self, Called};
use proofs_host::{Build, Vault, refused};
use proptest::prelude::*;
use serde::Serialize;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.signed_limits"), &[name.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn limit(kind: Kind, cap: u64) -> Limit {
    let line = LineKey {
        provider: "Acorn".into(),
        payer: id("house"),
        class: Class::Cash,
        unit: Name::new("usd.cent"),
    };
    Limit {
        scope: Scope {
            line,
            place: home(),
            account: None,
            person: None,
            tree: None,
            project: None,
            purpose: None,
        },
        aliases: vec!["ac".into()],
        owner: id("owner"),
        kind,
        from: Moment(10),
        until: Moment(500),
        zone: "Europe/London".into(),
        windows: vec![],
        cap,
        max_price: None,
        slots: None,
        permission: id("approval"),
    }
}

/// A Ceiling with no cap and a price that leaves no room to multiply.
fn priced() -> Limit {
    let mut rule = limit(Kind::Ceiling, u64::MAX);
    rule.max_price = Some(Tariff {
        units: 2,
        quantum_ms: 2,
    });
    rule
}

fn document(source: &str, limits: Vec<Limit>) -> Change {
    Change {
        source: source.into(),
        place: home(),
        revision: 1,
        replaces: None,
        words: "Keep the account inside the cap.".into(),
        spoken_at: Moment(9),
        limits,
    }
}

fn next(entry: &Entry) -> Change {
    Change {
        revision: entry.change.revision + 1,
        replaces: Some(entry.signed.act),
        ..entry.change.clone()
    }
}

/// Who signs a change: the Owner, or a lead who holds the power and is no Owner.
#[derive(Clone, Copy, Debug)]
enum Signer {
    Owner,
    Lead,
}

/// One change for each error of the policy after `first` (an Authority of 40 for "card") and
/// `power` (a [`priced`] Ceiling for "power"): who signs it, its bytes and the word it ends in.
/// `budget.limits_unauthenticated` is the direct-signature check's, proved apart.
fn refused_changes(first: &Entry, power: &Entry) -> Vec<(Signer, Vec<u8>, Name)> {
    let empty = document("", vec![limit(Kind::Authority, 1)]);
    let again = document("card", vec![limit(Kind::Authority, 30)]);
    let mut wider = next(first);
    wider.limits[0].cap += 1;
    let mut swapped = next(first);
    swapped.limits[0].scope.line.unit = Name::new("eur");
    let mut higher = next(power);
    higher.limits[0].max_price = Some(Tariff {
        units: u64::MAX,
        quantum_ms: 1,
    });
    higher.limits.push(limit(Kind::Authority, 1));
    vec![
        (Signer::Owner, encode(&empty), words::LIMITS_INVALID),
        (Signer::Owner, b"no change".to_vec(), words::LIMITS_INVALID),
        (Signer::Owner, encode(&again), words::LIMITS_CONFLICT),
        (Signer::Lead, encode(&wider), words::LIMITS_WIDENING),
        (Signer::Owner, encode(&swapped), words::LIMITS_WRONG_UNIT),
        (Signer::Lead, encode(&higher), words::LIMITS_OVERFLOW),
    ]
}

/// The word each error of the policy ends in, as the row names it.
fn word(error: &Error) -> Name {
    match error {
        Error::Unauthenticated => words::LIMITS_UNAUTHENTICATED,
        Error::Invalid => words::LIMITS_INVALID,
        Error::Conflict => words::LIMITS_CONFLICT,
        Error::Widening => words::LIMITS_WIDENING,
        Error::WrongUnit => words::LIMITS_WRONG_UNIT,
        Error::Overflow => words::LIMITS_OVERFLOW,
    }
}

// ------------------------------------------------------------------------------------------------
// Through the real Gate.
// ------------------------------------------------------------------------------------------------

/// A vault with the budget pack installed, where reversible work never asks: the act of a person
/// who is no Owner, and of a pack on the way, is decided at once.
fn installed(build: Build) -> Vault {
    let mut vault = Vault::open(build.with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

/// What the vault keeps, read from its closed store with the issuer's helper; then it opens again.
fn kept(vault: &mut Vault) -> Snapshot {
    vault.close();
    let snapshot = limits_snapshot(&vault.machine.closed_store().snapshot());
    vault.reopen();
    snapshot.expect("the kept entries read")
}

#[test]
fn the_owners_authority_is_kept_and_read_back_the_same_after_a_reopen() {
    let mut vault = installed(Build::default());
    let owner = vault.owner_person();
    let authority = document("card", vec![limit(Kind::Authority, 40)]);
    let entry: Entry = vault.owner(verbs::LIMITS_CHANGE, &authority, home());
    assert_eq!(entry.change, authority, "the change is kept word for word");
    assert_eq!(
        entry.signed.who,
        Holder::person(owner),
        "signed by the Owner who called"
    );
    vault.reopen();
    let read: Snapshot = vault.owner(verbs::LIMITS_READ, &(), home());
    assert_eq!(read.history, [entry]);
    assert_eq!(kept(&mut vault), read, "the issuer's read is the verb's");
}

#[test]
fn a_person_who_is_no_owner_tightens_and_cannot_widen() {
    let mut vault = installed(Build::default());
    let authority = document("card", vec![limit(Kind::Authority, 40)]);
    let first: Entry = vault.owner(verbs::LIMITS_CHANGE, &authority, home());
    let lead = vault.let_in("a lead", None);
    let powers = [verbs::LIMITS_CHANGE, verbs::LIMITS_READ];
    vault.give(
        Holder::person(lead.person),
        None,
        &powers,
        Reach::At(home()),
    );
    let mut wider = next(&first);
    wider.limits[0].cap = 41;
    let refusal = refused(vault.call_as(&lead.key, verbs::LIMITS_CHANGE, &wider, home()));
    assert_eq!(refusal.word, words::LIMITS_WIDENING, "{refusal:?}");
    assert_eq!(
        kept(&mut vault).history,
        [first.clone()],
        "the widening keeps nothing"
    );
    let mut tighter = next(&first);
    tighter.limits[0].cap = 30;
    let tight: Entry = vault.done_by(Some(lead.key), verbs::LIMITS_CHANGE, &tighter, home());
    assert_eq!(tight.signed.who, Holder::person(lead.person));
    let read: Snapshot = vault.done_by(Some(lead.key), verbs::LIMITS_READ, &(), home());
    assert_eq!(read.history, [first, tight]);
    assert_eq!(kept(&mut vault), read);
}

#[test]
fn a_call_another_packs_body_makes_is_refused_and_keeps_nothing() {
    let (caller, caller_body) = calling_pack::calling(verbs::LIMITS_CHANGE);
    let mut vault = installed(Build::default().with_pack(caller.clone(), caller_body));
    vault.install(&caller);
    let change = document("card", vec![limit(Kind::Authority, 40)]);
    // The Owner calls the other pack, whose body calls `budget.limits.change` with his bytes.
    let called: Called = vault.owner(calling_pack::CALL, &change, home());
    let unauthenticated = words::LIMITS_UNAUTHENTICATED;
    assert_eq!(
        called.refused.as_deref(),
        Some(unauthenticated.as_str()),
        "{called:?}"
    );
    assert!(
        kept(&mut vault).history.is_empty(),
        "the nested call keeps nothing"
    );
    let entry: Entry = vault.owner(verbs::LIMITS_CHANGE, &change, home());
    assert_eq!(
        kept(&mut vault).history,
        [entry],
        "his own direct call is kept"
    );
}

#[test]
fn each_error_of_the_policy_is_refused_through_the_gate_with_its_word_and_keeps_nothing() {
    let mut vault = installed(Build::default());
    let authority = document("card", vec![limit(Kind::Authority, 40)]);
    let first: Entry = vault.owner(verbs::LIMITS_CHANGE, &authority, home());
    let power: Entry = vault.owner(
        verbs::LIMITS_CHANGE,
        &document("power", vec![priced()]),
        home(),
    );
    let lead = vault.let_in("a lead", None);
    vault.give(
        Holder::person(lead.person),
        None,
        &[verbs::LIMITS_CHANGE],
        Reach::At(home()),
    );
    let before = kept(&mut vault);
    assert_eq!(before.history, [first.clone(), power.clone()]);
    for (signer, args, word) in refused_changes(&first, &power) {
        let who = match signer {
            Signer::Owner => None,
            Signer::Lead => Some(lead.key),
        };
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        let refusal = refused(vault.call(who, verbs::LIMITS_CHANGE, frame, home()));
        assert_eq!(refusal.word, word, "{signer:?}: {refusal:?}");
    }
    assert_eq!(kept(&mut vault), before, "no refused change keeps anything");
}

// ------------------------------------------------------------------------------------------------
// On a bench: the body over a real store, the batch applied as the Gate's commit applies it.
// ------------------------------------------------------------------------------------------------

/// A core that tells the Owners it is given and whether another body made the call; nothing else.
#[derive(Clone)]
struct Core {
    /// `None`: it tells of no Owners (`pack.owners_not_told`), as a core that keeps no roster.
    owners: Option<Vec<Id>>,
    nested: bool,
}

impl Core {
    fn direct() -> Core {
        Core {
            owners: Some(vec![id("owner")]),
            nested: false,
        }
    }
}

impl CoreCalls for Core {
    fn call_verb(&self, verb: &Name, _input: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(
            words::NO_SUCH_ENTRY,
            format!("no {verb} on the bench"),
        ))
    }
    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            "no bytes are staged on the bench",
        ))
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            "no bytes are read on the bench",
        ))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        let why = format!("no port {} on the bench", call.port);
        PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, why))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        unreachable!("the limits reach no Memory move")
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        let untold = || Refusal::new(OWNERS_NOT_TOLD, "this bench tells of no Owners");
        self.owners.clone().ok_or_else(untold)
    }
    fn called_by_a_body(&self) -> bool {
        self.nested
    }
}

fn owner() -> Holder {
    Holder::person(id("owner"))
}

fn lead() -> Holder {
    Holder::person(id("lead"))
}

impl Signer {
    fn holder(self) -> Holder {
        match self {
            Signer::Owner => owner(),
            Signer::Lead => lead(),
        }
    }
}

struct Bench {
    store: Store,
    write: WriteHandle,
    body: BudgetBody,
    acts: u64,
}

impl Bench {
    fn new() -> Bench {
        let (store, write) = Store::open_in_memory();
        Bench {
            store,
            write,
            body: body(),
            acts: 0,
        }
    }

    /// The next act of `actor`, made by them for themselves.
    fn act(&mut self, actor: Holder) -> ActContext {
        self.acts += 1;
        let at = Moment(1_000 + self.acts);
        let act = id(&format!("act {}", self.acts));
        let scope = ScopeValue::nothing(actor.id, at);
        let place = home();
        ActContext {
            actor,
            for_whom: actor,
            place,
            settings: Default::default(),
            at,
            act,
            scope,
        }
    }

    /// One call of `verb` in the act `cx` with these arguments, its batch applied as the Gate's
    /// commit applies it.
    fn call(
        &mut self,
        verb: &Name,
        cx: &ActContext,
        core: &Core,
        args: Vec<u8>,
    ) -> Result<Answer, Refusal> {
        let input = ActInput {
            args,
            ..ActInput::default()
        }
        .encode();
        let answer = self
            .body
            .call(verb, cx, &self.store.snapshot(), &input, core)?;
        if !answer.batch.is_empty() {
            let stamp = Stamp {
                who: cx.actor.id,
                when: cx.at,
                basis: cx.act,
                machine: id("machine"),
            };
            let change = StoreChange::from_batch(answer.batch.clone(), &stamp);
            self.write.apply(change).expect("the batch lands");
        }
        Ok(answer)
    }

    fn change(&mut self, cx: &ActContext, core: &Core, change: &Change) -> Result<Entry, Refusal> {
        let answer = self.call(&verbs::LIMITS_CHANGE, cx, core, encode(change))?;
        Ok(postcard::from_bytes(&answer.output).expect("the output is an entry"))
    }

    /// A change of `who`'s own direct act that is kept.
    fn accept(&mut self, who: Holder, change: &Change) -> Entry {
        let cx = self.act(who);
        self.change(&cx, &Core::direct(), change)
            .expect("the change is kept")
    }

    fn kept(&self) -> Snapshot {
        limits_snapshot(&self.store.snapshot()).expect("the kept entries read")
    }
}

#[test]
fn an_act_for_someone_else_a_nested_call_and_a_caller_who_is_no_person_are_refused() {
    let mut b = Bench::new();
    let change = document("card", vec![limit(Kind::Authority, 40)]);
    // The check asks for no evidence: this core tells of no Owners, and each act is still refused
    // as unauthenticated, before anything is read.
    let untold = Core {
        owners: None,
        ..Core::direct()
    };
    let agent = Holder::person(id("agent"));
    for (actor, for_whom) in [(owner(), lead()), (agent, owner())] {
        let cx = ActContext {
            for_whom,
            ..b.act(actor)
        };
        let refusal = b.change(&cx, &untold, &change).unwrap_err();
        assert_eq!(
            refusal.word,
            words::LIMITS_UNAUTHENTICATED,
            "for someone else: {refusal:?}"
        );
    }
    let nested = Core {
        nested: true,
        ..untold.clone()
    };
    let cx = b.act(owner());
    let refusal = b.change(&cx, &nested, &change).unwrap_err();
    assert_eq!(
        refusal.word,
        words::LIMITS_UNAUTHENTICATED,
        "nested: {refusal:?}"
    );
    for actor in [
        Holder::machine(id("owner")),
        Holder::pack(id("owner")),
        pack_holder(&PACK),
    ] {
        let cx = b.act(actor);
        let refusal = b.change(&cx, &untold, &change).unwrap_err();
        assert_eq!(
            refusal.word,
            words::LIMITS_UNAUTHENTICATED,
            "no person: {refusal:?}"
        );
    }
    // The Owner's own direct call asks for the Owners next: this core tells of none.
    let cx = b.act(owner());
    let refusal = b.change(&cx, &untold, &change).unwrap_err();
    assert_eq!(refusal.word, OWNERS_NOT_TOLD, "{refusal:?}");
    assert!(b.kept().history.is_empty(), "nothing is kept");
    let entry = b.accept(owner(), &change);
    assert_eq!(
        b.kept().history,
        [entry],
        "the Owner's own direct call is kept"
    );
}

#[test]
fn the_exact_act_again_answers_the_entry_kept_and_keeps_nothing_more() {
    let mut b = Bench::new();
    let change = document("card", vec![limit(Kind::Authority, 40)]);
    let cx = b.act(owner());
    let first = b
        .call(&verbs::LIMITS_CHANGE, &cx, &Core::direct(), encode(&change))
        .unwrap();
    assert_eq!(first.batch.wants.len(), 1);
    let again = b
        .call(&verbs::LIMITS_CHANGE, &cx, &Core::direct(), encode(&change))
        .unwrap();
    assert_eq!(again.batch, Batch::new(), "the repeat writes nothing");
    assert_eq!(
        again.output, first.output,
        "the repeat answers the entry kept"
    );
    assert_eq!(b.kept().history.len(), 1);
    // The same act with other bytes is no repeat: refused, and nothing is kept.
    let other = Change {
        words: "Other words.".into(),
        ..change
    };
    let refusal = b
        .call(&verbs::LIMITS_CHANGE, &cx, &Core::direct(), encode(&other))
        .unwrap_err();
    assert_eq!(refusal.word, words::LIMITS_UNAUTHENTICATED);
    assert_eq!(b.kept().history.len(), 1);
}

#[test]
fn the_order_kept_is_the_order_accepted_whatever_the_acts_ids() {
    let mut b = Bench::new();
    // Three acts whose ids fall: kept in the order of their ids, the history would run backwards.
    let mut ids: Vec<Id> = (0..3).map(|n| id(&format!("act id {n}"))).collect();
    ids.sort();
    ids.reverse();
    let mut accepted = Vec::new();
    for (n, act) in ids.into_iter().enumerate() {
        let cx = ActContext {
            act,
            ..b.act(owner())
        };
        let change = document(&format!("source {n}"), vec![limit(Kind::Pause, 10)]);
        accepted.push(b.change(&cx, &Core::direct(), &change).unwrap());
    }
    assert!(
        accepted
            .windows(2)
            .all(|w| w[0].signed.act > w[1].signed.act),
        "the ids fall"
    );
    assert_eq!(b.kept().history, accepted);
    let rows = b.store.snapshot().scan(&kinds::TABLE_LIMITS, &[]);
    let keys: Vec<Vec<u8>> = rows.into_iter().map(|(key, _)| key).collect();
    let expected: Vec<Vec<u8>> = (0..3).map(|n| limits_key(n).key).collect();
    assert_eq!(
        keys, expected,
        "each entry is kept under its place in the history"
    );
}

#[test]
fn each_error_of_the_policy_is_refused_on_the_bench_with_its_word_and_keeps_nothing() {
    let mut b = Bench::new();
    let first = b.accept(owner(), &document("card", vec![limit(Kind::Authority, 40)]));
    let power = b.accept(owner(), &document("power", vec![priced()]));
    let before = b.kept();
    for (signer, args, word) in refused_changes(&first, &power) {
        let cx = b.act(signer.holder());
        let refusal = b
            .call(&verbs::LIMITS_CHANGE, &cx, &Core::direct(), args)
            .unwrap_err();
        assert_eq!(refusal.word, word, "{signer:?}: {refusal:?}");
        assert_eq!(b.kept(), before, "a refused change keeps nothing");
    }
    // The policy's own Unauthenticated: the act that kept `first`, told again with other bytes.
    let cx = ActContext {
        act: first.signed.act,
        at: first.signed.at,
        ..b.act(owner())
    };
    let refusal = b.call(
        &verbs::LIMITS_CHANGE,
        &cx,
        &Core::direct(),
        encode(&next(&first)),
    );
    assert_eq!(refusal.unwrap_err().word, words::LIMITS_UNAUTHENTICATED);
    // Bytes that are not the core's frame never reach the policy.
    let cx = b.act(owner());
    let snapshot = b.store.snapshot();
    let refusal = b.body.call(
        &verbs::LIMITS_CHANGE,
        &cx,
        &snapshot,
        b"no frame",
        &Core::direct(),
    );
    assert_eq!(refusal.unwrap_err().word, words::LIMITS_INVALID);
    assert_eq!(b.kept(), before);
}

// ------------------------------------------------------------------------------------------------
// The property: the table is the policy's own history.
// ------------------------------------------------------------------------------------------------

/// The evidence of every act told so far: its signature and its exact bytes (the model's side).
#[derive(Default)]
struct Told(Vec<(SigningAct, Vec<u8>)>);

impl Acts for Told {
    fn authenticate(&self, act: Id, payload: &[u8]) -> Option<SigningAct> {
        let told = self
            .0
            .iter()
            .find(|(s, bytes)| s.act == act && bytes == payload);
        told.map(|(s, _)| *s)
    }
    fn owners_at(&self, act: Id) -> Vec<Id> {
        let told = self.0.iter().any(|(s, _)| s.act == act);
        if told { vec![id("owner")] } else { vec![] }
    }
}

/// The change one step asks for: the next revision of `source`'s document at `cap`, or its first.
fn step_change(model: &Snapshot, source: &str, cap: u64) -> Change {
    let head = model
        .history
        .iter()
        .rev()
        .find(|e| e.change.source == source);
    let mut change = match head {
        Some(entry) => next(entry),
        None => document(source, vec![limit(Kind::Authority, cap)]),
    };
    change.limits[0].cap = cap;
    change
}

/// The batch of an accepted change: nothing for a repeat, else ONE row after the `kept` rows, which
/// it expects absent; never a delete.
fn adds_one_row_or_none(batch: &Batch, kept: usize, grew: bool) -> bool {
    let key = limits_key(kept as u64);
    let no_delete = batch.wants.iter().all(|w| matches!(w, Want::Put(_)));
    let one = match batch.wants.as_slice() {
        [Want::Put(draft)] => draft.key == key && draft.kind == kinds::LIMITS,
        _ => false,
    };
    let absent = match batch.expects.as_slice() {
        [expects] => expects.key == key && expects.is == Expected::Absent,
        _ => false,
    };
    no_delete
        && if grew {
            one && absent
        } else {
            *batch == Batch::new()
        }
}

proptest! {
    /// Any run of changes, signed by the Owner or by a lead who is no Owner, some told again as the
    /// exact act: the body answers what `policy::import` answers with the same evidence, a refusal
    /// with the error's word; the table holds exactly the policy's history after every step; an
    /// accepted change adds ONE row after the rows kept, and none takes a row away.
    #[test]
    fn the_table_is_the_policys_own_history_added_to_and_never_taken_from(
        steps in prop::collection::vec((any::<bool>(), 0u64..60, any::<bool>(), 0usize..3), 1..12)
    ) {
        let mut b = Bench::new();
        let mut model = Snapshot::default();
        let mut told = Told::default();
        let mut last: Option<(ActContext, Vec<u8>)> = None;
        for (by_owner, cap, again, source) in steps {
            let (cx, bytes) = match last.take().filter(|_| again) {
                Some(repeat) => repeat,
                None => {
                    let cx = b.act(if by_owner { owner() } else { lead() });
                    let source = ["card", "seat", "tips"][source];
                    let bytes = encode(&step_change(&model, source, cap));
                    let signed = SigningAct { act: cx.act, at: cx.at, who: cx.actor };
                    told.0.push((signed, bytes.clone()));
                    (cx, bytes)
                }
            };
            let kept = model.history.len();
            let expected = policy::import(&mut model, &told, cx.act, &bytes);
            let answer = b.call(&verbs::LIMITS_CHANGE, &cx, &Core::direct(), bytes.clone());
            match (&expected, &answer) {
                (Ok(entry), Ok(answer)) => {
                    let answered = postcard::from_bytes::<Entry>(&answer.output).unwrap();
                    prop_assert_eq!(&answered, entry);
                    let grew = model.history.len() > kept;
                    let added = adds_one_row_or_none(&answer.batch, kept, grew);
                    prop_assert!(added, "{:?}", answer.batch);
                }
                (Err(error), Err(refusal)) => prop_assert_eq!(&refusal.word, &word(error)),
                _ => prop_assert!(false, "the policy said {:?}, the body {:?}", expected, answer),
            }
            prop_assert_eq!(b.kept(), model.clone());
            last = Some((cx, bytes));
        }
    }
}
