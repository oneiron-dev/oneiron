//! Owner-key opening contract for `feedback.bundle.drop` and `feedback.retry`.

#[rustfmt::skip]
#[path = "feedback/harness.rs"]
mod harness;
#[rustfmt::skip]
#[path = "feedback/shelf.rs"]
mod shelf;
#[rustfmt::skip]
#[path = "feedback/tagger.rs"]
mod tagger;

use crate::harness::{Kept, NOTE, Vault, decode, done, home, refused};
use core_gate::commit::receipt_key;
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::grant::{SHOW, Shown};
use core_gate::core_body::part_b::machine;
use core_gate::types::{CallId, ReceiptId};
use core_gate::{CallAnswer, Receipt, ReceiptEnd};
use core_grant::{Giver, GrantState};
use core_pack::validate;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{
    Give, GrantId, GrantKind, Holder, Reach, owner_open_key, owner_open_setting_basis, pack_holder,
    powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::store::{Row, RowKey};
use core_vault::log::log_place;
use pack_maker_feedback::forms::{
    BundleRef, BundleSeen, DeliveryMoved, DeliveryState, MakerBind, MakerMoved, PreviewArgs,
    Previewed, RetryArgs,
};
use pack_maker_feedback::{
    bundle_record_key, declaration, delivery_key, keys, kinds, maker_of_hub, rows_of_a_send, verbs,
    words,
};
use proofs_host::{LetIn, calling_pack, setting_key_power};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Drop,
    Retry,
}

impl Action {
    fn verb(self) -> Name {
        match self {
            Action::Drop => verbs::BUNDLE_DROP,
            Action::Retry => verbs::RETRY,
        }
    }

    fn key(self) -> Name {
        owner_open_key(self.verb().as_str()).expect("declared opening key")
    }

    fn sibling_key(self) -> Name {
        match self {
            Action::Drop => Action::Retry.key(),
            Action::Retry => Action::Drop.key(),
        }
    }

    fn closed_word(self) -> Name {
        match self {
            Action::Drop => words::NO_SUCH_BUNDLE,
            Action::Retry => words::RETRY_NOT_PROVED,
        }
    }

    fn applied_end(self) -> ReceiptEnd {
        match self {
            Action::Drop => ReceiptEnd::Applied,
            Action::Retry => ReceiptEnd::IntentWritten,
        }
    }
}

fn check_declarations() {
    let decl = declaration();
    validate(&decl).expect("pack declaration validates");
    assert_eq!(
        decl.keys
            .iter()
            .filter(|k| k.set_by == SetBy::Risky)
            .count(),
        3,
        "SEND_PLAIN_HTTP plus the two opening keys"
    );
    for (verb, expected) in [
        (verbs::BUNDLE_DROP, "feedback.owner_open.bundle.drop"),
        (verbs::RETRY, "feedback.owner_open.retry"),
    ] {
        let key = owner_open_key(verb.as_str()).expect("verb has opening key");
        assert_eq!(key.as_str(), expected);
        let mut found = decl.keys.iter().filter(|k| k.name == key);
        let k = found.next().expect("opening key declared");
        assert!(found.next().is_none(), "exactly one entry for {key}");
        assert_eq!(k.value_type, ValueType::Bool);
        assert_eq!(k.default, Value::Bool(false));
        assert_eq!(k.strictest, Value::Bool(false));
        assert_eq!(k.rule, CompareRule::FalseIsStricter);
        assert_eq!(k.set_by, SetBy::Risky);
        assert_eq!(k.places, [PlaceKind::Vault]);
        let power = setting_key_power(&key).expect("setting key power");
        assert!(!decl.grant_asked.powers.contains(&power));
        assert!(
            decl.words
                .role_presets
                .iter()
                .all(|preset| !preset.powers.contains(&power)),
            "no role preset holds {power}"
        );
    }
}

struct Harness {
    vault: Vault,
    owner_grant: Id,
    maker: Id,
    package_hash: String,
    keeper: LetIn,
    seq: u64,
}

impl Harness {
    fn open(nested_verb: Option<Name>) -> Harness {
        let mut vault = Vault::installed();
        if let Some(verb) = nested_verb {
            let (caller, body) = calling_pack::calling(verb.clone());
            vault.build = vault.build.clone().with_pack(caller.clone(), body);
            vault.reopen();
            vault.install(&caller);
            vault.give(
                pack_holder(&calling_pack::PACK),
                None,
                &[verb, powers::READ, powers::WORK],
                Reach::Vault,
            );
        }
        let owner = vault.owner_person();
        let shown: Shown = vault.owner(SHOW, &(), log_place());
        let owner_grant = shown
            .grants
            .iter()
            .find(|(g, state)| {
                *state == GrantState::Standing
                    && g.holder == Holder::person(owner)
                    && g.role == Some(roles::OWNER)
            })
            .expect("standing Owner grant")
            .0
            .id
            .0;
        let (hub, package_hash) =
            vault.package_from_a_hub("Quillfeather shelf", "# Heron ledger\nCount the herons.\n");
        let maker = maker_of_hub(hub);
        vault.bind_maker(maker);
        let keeper = vault.let_in("Keeper", Some(home()));
        Harness {
            vault,
            owner_grant,
            maker,
            package_hash,
            keeper,
            seq: 0,
        }
    }

    fn stored(&mut self) -> BTreeMap<RowKey, Row> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows.into_iter().collect()
    }

    fn read_stored_receipt(&mut self, id: ReceiptId) -> Receipt {
        let rows = self.stored();
        rows.get(&receipt_key(&id))
            .expect("stored receipt row exists")
            .read_in_form()
            .expect("stored receipt decodes")
    }

    fn give(&mut self, to: LetIn, role: Option<Name>, granted: &[Name]) -> GrantId {
        let args = Give::new(
            Holder::person(to.person),
            role,
            granted.iter().cloned().collect(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let (_, receipt) = done(
            self.vault.owner_answer(powers::GIVE, &args, log_place()),
            &powers::GIVE,
        );
        GrantId::of(&[&receipt.acts[0].0.to_stored()])
    }

    fn ordinary_caller(&mut self, label: &str) -> (LetIn, Id) {
        let person = self.vault.let_in(label, None);
        let base = self.give_ordinary(person);
        (person, base)
    }

    fn give_ordinary(&mut self, to: LetIn) -> Id {
        self.give(
            to,
            Some(roles::MEMBER),
            &[
                verbs::PREVIEW,
                verbs::BUNDLE_READ,
                verbs::BUNDLE_DROP,
                verbs::SEND,
                verbs::RETRY,
                pack_self_heal::verbs::REPORT,
                powers::READ,
                powers::WORK,
                calling_pack::CALL,
            ],
        )
        .0
    }

    fn take_back(&mut self, grant: GrantId) {
        let answer = self
            .vault
            .owner_answer(powers::TAKE_BACK, &(grant,), log_place());
        self.vault.done_or_confirmed(answer, &powers::TAKE_BACK);
    }

    fn set_key(&mut self, key: &Name, open: bool) {
        let answer = self.vault.set(None, key.clone(), Value::Bool(open));
        self.vault.done_or_confirmed(answer, &setting::SET);
    }

    fn give_by_non_owner(&mut self, to: LetIn, power: Name) -> GrantId {
        let other = self.vault.let_in("Intermediary", None);
        self.give(other, Some(roles::MEMBER), &[powers::GIVE, power.clone()]);
        let args = Give::new(
            Holder::person(to.person),
            None,
            [power.clone()].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let answer = self
            .vault
            .call_signed(&other.key, powers::GIVE, &args, log_place());
        self.vault.done_or_confirmed(answer, &powers::GIVE);
        let shown: Shown = self.vault.owner(SHOW, &(), log_place());
        let found = shown
            .grants
            .iter()
            .find(|(g, state)| {
                *state == GrantState::Standing
                    && g.holder == Holder::person(to.person)
                    && g.giver == Giver::Person(other.person)
                    && g.powers.contains(&power)
            })
            .expect("standing non-Owner edge recorded");
        found.0.id
    }

    fn name_agent(&mut self, agent: LetIn) {
        let machine_id = self.vault.host().gate().machine();
        let answer = self.vault.owner_answer(
            machine::NAME_AGENT,
            &(agent.person, machine_id, None::<Id>),
            log_place(),
        );
        self.vault.done_or_confirmed(answer, &machine::NAME_AGENT);
    }

    fn preview_by(&mut self, who: Option<LetIn>) -> Kept {
        self.seq += 1;
        let note = format!("{NOTE} #{}", self.seq);
        let key = who.map(|p| p.key);
        let issue = self.vault.report(key, &self.package_hash.clone(), &note);
        let previewed: Previewed = self.vault.done_by(
            key,
            verbs::PREVIEW,
            &PreviewArgs {
                issue,
                category: "bug".into(),
            },
            home(),
        );
        Kept {
            issue,
            maker: self.maker,
            previewed,
        }
    }

    fn fresh_target(&mut self, action: Action) -> Kept {
        let kept = self.preview_by(Some(self.keeper));
        if action == Action::Retry {
            self.make_uncertain(&kept);
        }
        kept
    }

    fn make_uncertain(&mut self, kept: &Kept) {
        self.vault.far.lock().expect("code host").issues_disabled = true;
        let sent = self
            .vault
            .send(None, kept.previewed.bundle, &kept.previewed.digest);
        done(sent, &verbs::SEND);
        self.vault.ticks(6);
        self.vault.far.lock().expect("code host").issues_disabled = false;
        assert_eq!(
            self.vault.state_of(kept.previewed.bundle),
            DeliveryState::Uncertain
        );
    }

    fn retry_frame(
        &self,
        kept: &Kept,
        digest: &str,
        outcome_unknown: bool,
    ) -> core_pack_api::ActInput {
        let mut frame = Vault::send_frame(
            &RetryArgs {
                bundle: kept.previewed.bundle,
                digest: digest.into(),
                outcome_unknown,
            },
            kept.previewed.bundle,
        );
        frame.binds = rows_of_a_send(kept.previewed.bundle, kept.issue);
        frame
    }

    fn bundle_rows_present(&mut self, bundle: Id) -> (bool, bool) {
        let rows = self.stored();
        let rec_key = bundle_record_key(bundle);
        let del_key = delivery_key(&rec_key);
        let has_bundle = rows
            .get(&rec_key)
            .is_some_and(|row| row.kind == kinds::BUNDLE);
        let has_delivery = rows.contains_key(&del_key);
        (has_bundle, has_delivery)
    }

    fn assert_succeeds(
        &mut self,
        who: Option<LetIn>,
        action: Action,
        target: &Kept,
        expected_under: &[Id],
    ) -> Receipt {
        let expected_actor =
            Holder::person(who.map_or_else(|| self.vault.owner_person(), |p| p.person));
        let sends_before = self.vault.sends_seen();
        let receipt = match action {
            Action::Drop => {
                let answer = match who {
                    Some(p) => self.vault.call_as(
                        &p.key,
                        verbs::BUNDLE_DROP,
                        &BundleRef {
                            bundle: target.previewed.bundle,
                        },
                        home(),
                    ),
                    None => self.vault.owner_answer(
                        verbs::BUNDLE_DROP,
                        &BundleRef {
                            bundle: target.previewed.bundle,
                        },
                        home(),
                    ),
                };
                let (out, receipt) = done(answer, &verbs::BUNDLE_DROP);
                let moved: DeliveryMoved = decode(&out);
                assert_eq!(moved.bundle, target.previewed.bundle);
                assert_eq!(moved.state, DeliveryState::Dropped);
                assert_eq!(
                    self.bundle_rows_present(target.previewed.bundle),
                    (false, false),
                    "bundle record and delivery row removed"
                );
                assert_eq!(
                    refused(self.vault.owner_answer(
                        verbs::BUNDLE_READ,
                        &BundleRef {
                            bundle: target.previewed.bundle,
                        },
                        home(),
                    ))
                    .word,
                    words::NO_SUCH_BUNDLE
                );
                assert_eq!(self.vault.sends_seen(), sends_before);
                receipt
            }
            Action::Retry => {
                let frame = self.retry_frame(target, &target.previewed.digest, true);
                let answer = self
                    .vault
                    .call(who.map(|p| p.key), verbs::RETRY, frame, home());
                let receipt = match answer {
                    CallAnswer::Done { output, receipt } => {
                        let moved: DeliveryMoved = decode(&output);
                        assert_eq!(moved.bundle, target.previewed.bundle);
                        assert_eq!(moved.state, DeliveryState::Going);
                        receipt
                    }
                    CallAnswer::Held { held, receipt } => {
                        assert_eq!(receipt.verb, verbs::RETRY);
                        self.vault.answer_the_ask_of(held);
                        let (receipts, refusals) = self.vault.ticks_and_refusals(8);
                        assert!(refusals.is_empty(), "resumed retry refused: {refusals:?}");
                        receipts
                            .into_iter()
                            .find(|r| r.call == receipt.call && r.verb == verbs::RETRY)
                            .expect("resumed retry receipt")
                    }
                    other => panic!("expected Done or Held for retry: {other:?}"),
                };
                self.vault.ticks(8);
                assert_eq!(
                    self.vault.sends_seen(),
                    sends_before + 1,
                    "exactly one outside request for retried send"
                );
                let seen: BundleSeen = self.vault.owner(
                    verbs::BUNDLE_READ,
                    &BundleRef {
                        bundle: target.previewed.bundle,
                    },
                    home(),
                );
                assert_eq!(seen.state, DeliveryState::Sent);
                receipt
            }
        };
        assert_eq!(receipt.verb, action.verb());
        assert_eq!(receipt.actor, expected_actor);
        assert_eq!(receipt.for_whom, expected_actor);
        assert_eq!(receipt.end, action.applied_end());
        assert_eq!(receipt.under, expected_under);
        let stored = self.read_stored_receipt(receipt.id);
        assert_eq!(stored.verb, action.verb());
        assert_eq!(stored.actor, expected_actor);
        assert_eq!(stored.for_whom, expected_actor);
        assert_eq!(stored.end, action.applied_end());
        assert_eq!(stored.under, expected_under);
        receipt
    }

    fn assert_refused(
        &mut self,
        who: Option<LetIn>,
        action: Action,
        target: &Kept,
        digest: &str,
        outcome_unknown: bool,
        expected_word: Name,
    ) {
        let sends_before = self.vault.sends_seen();
        let state_before = self.vault.state_of(target.previewed.bundle);
        match action {
            Action::Drop => {
                let answer = match who {
                    Some(p) => self.vault.call_as(
                        &p.key,
                        verbs::BUNDLE_DROP,
                        &BundleRef {
                            bundle: target.previewed.bundle,
                        },
                        home(),
                    ),
                    None => self.vault.owner_answer(
                        verbs::BUNDLE_DROP,
                        &BundleRef {
                            bundle: target.previewed.bundle,
                        },
                        home(),
                    ),
                };
                assert_eq!(refused(answer).word, expected_word);
                assert_eq!(
                    self.bundle_rows_present(target.previewed.bundle),
                    (true, true),
                    "refused drop leaves bundle and delivery rows intact"
                );
            }
            Action::Retry => {
                let frame = self.retry_frame(target, digest, outcome_unknown);
                let answer = self
                    .vault
                    .call(who.map(|p| p.key), verbs::RETRY, frame, home());
                let refusals = match answer {
                    CallAnswer::Refused { refusal, .. } => vec![refusal],
                    CallAnswer::Held { held, receipt } => {
                        assert_eq!(receipt.verb, verbs::RETRY);
                        self.vault.answer_the_ask_of(held);
                        self.vault.ticks_and_refusals(8).1
                    }
                    other => panic!("expected refused retry: {other:?}"),
                };
                assert!(
                    refusals.iter().any(|r| r.word == expected_word),
                    "expected {expected_word}, got {refusals:?}"
                );
            }
        }
        assert_eq!(self.vault.sends_seen(), sends_before, "no outside send");
        assert_eq!(
            self.vault.state_of(target.previewed.bundle),
            state_before,
            "state unchanged on refusal"
        );
    }
}

fn run_matrix(action: Action) {
    let key = action.key();
    let power = setting_key_power(&key).expect("opening power");
    let sibling_key = action.sibling_key();
    let sibling_power = setting_key_power(&sibling_key).expect("sibling power");

    let mut h = Harness::open(Some(action.verb()));
    let owner_grant = h.owner_grant;

    // 1. Owner direct: succeeds with Owner's own Grant alone.
    let target = h.fresh_target(action);
    h.assert_succeeds(None, action, &target, &[owner_grant]);

    // 2. Eligible non-Owner with ordinary verb power, no K: closed.
    let (ada, ada_base) = h.ordinary_caller("Ada");
    let target = h.fresh_target(action);
    h.assert_refused(
        Some(ada),
        action,
        &target,
        &target.previewed.digest,
        true,
        action.closed_word(),
    );

    // 3. Same actor with direct Owner Grant naming setting.key.<K>: succeeds, exact receipt.
    let opening = h.give(ada, None, &[power.clone()]);
    let target = h.fresh_target(action);
    let named_receipt = h.assert_succeeds(Some(ada), action, &target, &[ada_base, opening.0]);

    // 4. Distinct non-Owner giving setting.key.<K> creates a non-Owner edge that does not open.
    let (noor, _noor_base) = h.ordinary_caller("Noor");
    let _non_owner_edge = h.give_by_non_owner(noor, power.clone());
    let target = h.fresh_target(action);
    h.assert_refused(
        Some(noor),
        action,
        &target,
        &target.previewed.digest,
        true,
        action.closed_word(),
    );

    // 5. Owner takes back the opening Grant once: prior receipt persists, fresh call closes,
    //    ordinary power still stands.
    h.take_back(opening);
    let persisted = h.read_stored_receipt(named_receipt.id);
    assert_eq!(persisted.actor, Holder::person(ada.person));
    assert_eq!(persisted.verb, action.verb());
    assert_eq!(persisted.under, [ada_base, opening.0]);

    let target = h.fresh_target(action);
    h.assert_refused(
        Some(ada),
        action,
        &target,
        &target.previewed.digest,
        true,
        action.closed_word(),
    );
    // Ordinary power still stands.
    let shown: Shown = h.vault.owner(SHOW, &(), log_place());
    assert!(
        shown
            .grants
            .iter()
            .any(|(g, state)| g.id.0 == ada_base && *state == GrantState::Standing),
        "ordinary Grant still stands after taking back opening"
    );
    if action == Action::Drop {
        let own = h.preview_by(Some(ada));
        h.assert_succeeds(Some(ada), Action::Drop, &own, &[ada_base]);
    } else {
        // Ordinary retry (outcome_unknown: false) still reaches the body under ordinary power.
        h.assert_refused(
            Some(ada),
            Action::Retry,
            &target,
            &target.previewed.digest,
            false,
            words::WRONG_STATE,
        );
    }

    // 6. Change One: Setting K = true opens the verb with Setting basis; K = false closes again.
    h.set_key(&key, true);
    let target = h.fresh_target(action);
    let basis = owner_open_setting_basis(&key);
    h.assert_succeeds(Some(ada), action, &target, &[ada_base, basis]);
    // Previewer dropping own preview while K = true uses previewer access (no Setting basis).
    if action == Action::Drop {
        let own = h.preview_by(Some(ada));
        h.assert_succeeds(Some(ada), Action::Drop, &own, &[ada_base]);
    }
    h.set_key(&key, false);
    let target = h.fresh_target(action);
    h.assert_refused(
        Some(ada),
        action,
        &target,
        &target.previewed.digest,
        true,
        action.closed_word(),
    );

    // 7. Sibling key separation: sibling Grant and sibling Setting true never open this verb.
    let sibling_grant = h.give(ada, None, &[sibling_power]);
    h.set_key(&sibling_key, true);
    let target = h.fresh_target(action);
    h.assert_refused(
        Some(ada),
        action,
        &target,
        &target.previewed.digest,
        true,
        action.closed_word(),
    );
    h.set_key(&sibling_key, false);
    h.take_back(sibling_grant);

    // 8. Agent eligibility: named agent with direct Owner Grant succeeds under its own actor id.
    let agent = h.vault.let_in_agent("Courier", None);
    h.name_agent(agent);
    let agent_base = h.give_ordinary(agent);
    let agent_open = h.give(agent, None, &[power.clone()]);
    let target = h.fresh_target(action);
    h.assert_succeeds(Some(agent), action, &target, &[agent_base, agent_open.0]);

    // 9. Nested call isolation via calling_pack.
    if action == Action::Drop {
        let ada_open = h.give(ada, None, &[power]);
        for caller in [None, Some(ada)] {
            let other_target = h.fresh_target(Action::Drop);
            let answer = match caller {
                None => h.vault.owner_answer(
                    calling_pack::CALL,
                    &BundleRef {
                        bundle: other_target.previewed.bundle,
                    },
                    home(),
                ),
                Some(p) => h.vault.call_as(
                    &p.key,
                    calling_pack::CALL,
                    &BundleRef {
                        bundle: other_target.previewed.bundle,
                    },
                    home(),
                ),
            };
            let (out, _) = done(answer, &calling_pack::CALL);
            let called: calling_pack::Called = decode(&out);
            assert_eq!(called.verb, verbs::BUNDLE_DROP);
            assert!(called.done.is_none());
            assert_eq!(
                called.refused.as_deref(),
                Some(words::NO_SUCH_BUNDLE.as_str())
            );
            assert_eq!(
                h.bundle_rows_present(other_target.previewed.bundle),
                (true, true)
            );
        }
        // Previewer's own drop STILL works in a nested call (ordinary nested work).
        let own = h.preview_by(Some(ada));
        let (out, _) = done(
            h.vault.call_as(
                &ada.key,
                calling_pack::CALL,
                &BundleRef {
                    bundle: own.previewed.bundle,
                },
                home(),
            ),
            &calling_pack::CALL,
        );
        let called: calling_pack::Called = decode(&out);
        assert_eq!(called.verb, verbs::BUNDLE_DROP);
        assert!(called.done.is_some());
        assert_eq!(called.refused, None);
        assert_eq!(h.bundle_rows_present(own.previewed.bundle), (false, false));
        h.take_back(ada_open);
    } else {
        // Nested outcome_unknown retry stays refused even for Owner and even with K = true.
        h.set_key(&key, true);
        let target = h.fresh_target(Action::Retry);
        let sends_before = h.vault.sends_seen();
        let (out, _) = done(
            h.vault.owner_answer(
                calling_pack::CALL,
                &RetryArgs {
                    bundle: target.previewed.bundle,
                    digest: target.previewed.digest.clone(),
                    outcome_unknown: true,
                },
                home(),
            ),
            &calling_pack::CALL,
        );
        let called: calling_pack::Called = decode(&out);
        assert_eq!(called.verb, verbs::RETRY);
        assert!(called.done.is_none());
        assert_eq!(
            called.refused.as_deref(),
            Some(words::RETRY_NOT_PROVED.as_str())
        );
        assert_eq!(h.vault.sends_seen(), sends_before);
        h.set_key(&key, false);
    }
}

fn run_boundaries() {
    let mut h = Harness::open(None);
    let (ada, _ada_base) = h.ordinary_caller("Ada");
    let drop_power = setting_key_power(&Action::Drop.key()).unwrap();
    let retry_power = setting_key_power(&Action::Retry.key()).unwrap();
    let _drop_open = h.give(ada, None, &[drop_power]);
    let _retry_open = h.give(ada, None, &[retry_power]);

    // 1. Non-preview drop (Uncertain and Sent): refused with WRONG_STATE even with Owner / opening.
    let uncertain = h.fresh_target(Action::Retry);
    for who in [None, Some(ada)] {
        h.assert_refused(
            who,
            Action::Drop,
            &uncertain,
            &uncertain.previewed.digest,
            false,
            words::WRONG_STATE,
        );
    }

    // 2. Wrong digest on retry: refused with DIGEST_MISMATCH, zero duplicate send.
    for who in [None, Some(ada)] {
        h.assert_refused(
            who,
            Action::Retry,
            &uncertain,
            "sha256:0000000000000000000000000000000000000000000000000000000000000000",
            true,
            words::DIGEST_MISMATCH,
        );
    }

    // 3. Ordinary NotDelivered retry (outcome_unknown: false) on Uncertain: refused WRONG_STATE.
    for who in [None, Some(ada)] {
        h.assert_refused(
            who,
            Action::Retry,
            &uncertain,
            &uncertain.previewed.digest,
            false,
            words::WRONG_STATE,
        );
    }

    // 4. Replay after unknown: one Owner CallId told twice produces exactly one send,
    //    and a fresh retry after Sent is refused WRONG_STATE with zero duplicate send.
    let sends_before = h.vault.sends_seen();
    let call_id = CallId::of(&[b"owner-key-feedback replay retry"]);
    let frame = h.retry_frame(&uncertain, &uncertain.previewed.digest, true);
    let first = h
        .vault
        .host()
        .call_with_this_machines_key(call_id, verbs::RETRY, frame.encode(), home())
        .expect("Owner key signs");
    let (_, first_receipt) = done(first, &verbs::RETRY);
    assert_eq!(first_receipt.call, call_id);
    assert_eq!(first_receipt.end, ReceiptEnd::IntentWritten);
    // Telling the exact same CallId again before ticks returns the exact same IntentWritten receipt.
    let replay_early = h
        .vault
        .host()
        .call_with_this_machines_key(call_id, verbs::RETRY, frame.encode(), home())
        .expect("Owner key signs early replay");
    let (_, early_receipt) = done(replay_early, &verbs::RETRY);
    assert_eq!(early_receipt.id, first_receipt.id);
    assert_eq!(early_receipt.call, call_id);
    assert_eq!(early_receipt.end, ReceiptEnd::IntentWritten);
    h.vault.ticks(8);
    assert_eq!(h.vault.sends_seen(), sends_before + 1);
    assert_eq!(
        h.vault.state_of(uncertain.previewed.bundle),
        DeliveryState::Sent
    );
    // Telling the exact same CallId again after ticks returns the recorded outcome with zero duplicate send.
    let replay = h
        .vault
        .host()
        .call_with_this_machines_key(call_id, verbs::RETRY, frame.encode(), home())
        .expect("Owner key signs replay");
    let (_, replay_receipt) = done(replay, &verbs::RETRY);
    assert_eq!(replay_receipt.call, call_id);
    assert_eq!(replay_receipt.end, ReceiptEnd::OutcomeRecorded);
    h.vault.ticks(6);
    assert_eq!(
        h.vault.sends_seen(),
        sends_before + 1,
        "replayed CallId causes zero duplicate send"
    );
    // Sent bundle cannot be dropped or retried again.
    h.assert_refused(
        None,
        Action::Drop,
        &uncertain,
        &uncertain.previewed.digest,
        false,
        words::WRONG_STATE,
    );
    h.assert_refused(
        Some(ada),
        Action::Retry,
        &uncertain,
        &uncertain.previewed.digest,
        true,
        words::WRONG_STATE,
    );

    // 5. Reporter + encryption binding: even with plain_http = true and opening Grant,
    //    retrying another person's words over an unencrypted maker binding is refused NOT_ENCRYPTED.
    let unencrypted = h.fresh_target(Action::Retry);
    h.set_key(&keys::SEND_PLAIN_HTTP, true);
    let rebound: MakerMoved = h.vault.owner(
        verbs::MAKER_BIND,
        &MakerBind {
            maker: h.maker,
            host: harness::CODE_HOST.into(),
            path: harness::ISSUES_PATH.into(),
            login: None,
            encrypted: false,
        },
        home(),
    );
    assert!(rebound.bound);
    h.assert_refused(
        Some(ada),
        Action::Retry,
        &unencrypted,
        &unencrypted.previewed.digest,
        true,
        words::NOT_ENCRYPTED,
    );
}

#[test]
fn owner_key_feedback() {
    check_declarations();
    for action in [Action::Drop, Action::Retry] {
        run_matrix(action);
    }
    run_boundaries();
}
