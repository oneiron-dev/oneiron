//! The pack in a real, rooted vault through the base host: `open`, `call`, `tick` only. Every claim, record and
//! entity is written by the core's own verbs; the pack is installed by the core's verb and one tick. Each test is
//! named for the part of its sentence of the gate that it proves (the brief's section 6); the parts that wait for
//! the core are in `NOTES.md`.

use core_gate::core_body::part_a::memory::{PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput, STATE_CLAIM, StateClaimInput};
use core_gate::{CallAnswer, Receipt, ReceiptEnd};
use core_memory::contact::KIND_CONTACT;
use core_pack_api::{ActInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ClaimBody, EntityId, Source, Stake, TABLE_CLAIM};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::RowKey;
use pack_memory_consolidation::forms::*;
use pack_memory_consolidation::{PACK, body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

mod markers;
mod settle;

const TEST: Purpose = Purpose::new("consolidate.test");
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

fn world() -> Id {
    Id::of(TEST, &[b"home"])
}
fn home() -> Place {
    Place::whole_world(world())
}
fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// A call of one of the core's own verbs at `place`, by the Owner (`None`) or by one let in, done: its output.
fn core_verb_by<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, who: Option<&LetIn>, verb: Name, args: &T, place: Place) -> O {
    let frame = ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
    decode(&done(vault.call(who.map(|w| w.key.clone()), verb.clone(), frame, place), &verb).0)
}

fn core_verb<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> O {
    core_verb_by(vault, None, verb, args, place)
}

fn entity(vault: &mut Vault, origin: &str, place: Place) -> EntityId {
    let new = PutEntityInput { kind: KIND_CONTACT, origin: origin.as_bytes().to_vec(), label: format!("contact {origin}"), fields: Default::default(), level: level::PRIVATE, written_from: Vec::new() };
    let key: RowKey = core_verb(vault, PUT_ENTITY, &new, place);
    EntityId(Id::from_stored(&key.key).expect("an entity's key is its id"))
}

fn record(vault: &mut Vault, origin: &str, text: &str, sensitivity: u8) -> RowKey {
    let new = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: sensitivity,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    core_verb(vault, PUT_RECORD, &new, home())
}

/// A claim of the core's own kind stated with the core's own verb, by the Owner (`None`) or by one let in. Its key.
fn claim_by(vault: &mut Vault, who: Option<&LetIn>, subject: EntityId, value: &str, source: Source, from: &[RowKey], origin: &str, place: Place) -> RowKey {
    let new = StateClaimInput { kind: Name::new("memory.claim"), subject, predicate: Name::new("fact.drinks"), value: value.into(), holds: Window::ALWAYS, source, stake: Stake::Ordinary, level: level::PRIVATE, written_from: from.to_vec(), origin: format!("stated/{origin}/0001").into_bytes() };
    core_verb_by(vault, who, STATE_CLAIM, &new, place)
}

fn claim(vault: &mut Vault, subject: EntityId, value: &str, source: Source, from: &[RowKey], origin: &str, place: Place) -> RowKey {
    claim_by(vault, None, subject, value, source, from, origin, place)
}

/// An agent of the vault under the policy a vault ships with (line 8 of the reading): let in by the Owner as a
/// member at `home()` and given this pack's STEWARD role there by the Owner's own verb: no power by name, no row of
/// Check-in by hand. Each act of the agent's asks once (reversible work), and the Owner confirms it.
fn dreamer(vault: &mut Vault) -> LetIn {
    steward_agent(vault)
}

/// How a held call ends once the Owner has confirmed every ask it opens: its own, then the ask of the act of
/// Memory's that its body calls (an agent's acts ask at each depth). The receipt that is applied or refused.
fn ended_after_confirms(vault: &mut Vault, held: &Receipt) -> Receipt {
    let mut seen = Vec::new();
    for _round in 0..4 {
        let (receipts, _) = vault.confirm_every_open_ask();
        if let Some(ended) = receipts.iter().find(|r| r.call == held.call && matches!(r.end, ReceiptEnd::Applied | ReceiptEnd::Refused)) {
            return ended.clone();
        }
        seen.extend(receipts);
    }
    panic!("the held {} ends after the Owner's confirms: {seen:?}", held.verb)
}

/// An act of the agent's that is done at once, or held for asks that the Owner confirms and then applied.
fn applied(vault: &mut Vault, answer: CallAnswer, verb: &Name) {
    match answer {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { receipt, .. } => {
            let ended = ended_after_confirms(vault, &receipt);
            assert_eq!(ended.end, ReceiptEnd::Applied, "the held {verb} is applied: {:?}", ended.word);
        }
        other => panic!("the agent's {verb} is done or held for the Owner's confirm: {other:?}"),
    }
}

/// The word an act of the agent's is refused with, at once or after the Owner confirmed its ask.
fn agent_is_refused<T: Serialize>(vault: &mut Vault, agent: &LetIn, verb: Name, args: &T) -> Name {
    match vault.call_as(&agent.key, verb.clone(), args, home()) {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        CallAnswer::Held { receipt, .. } => {
            let ended = ended_after_confirms(vault, &receipt);
            assert_eq!(ended.end, ReceiptEnd::Refused, "the held {verb} ends refused");
            ended.word.expect("a refusal's receipt names its word")
        }
        other => panic!("the agent's {verb} is refused: {other:?}"),
    }
}

fn agent_does<T: Serialize>(vault: &mut Vault, agent: &LetIn, verb: Name, args: &T) {
    let answer = vault.call_as(&agent.key, verb.clone(), args, home());
    applied(vault, answer, &verb);
}

/// The agent states a claim of source Generated by the core's own verb (held for the Owner's confirm where the
/// vault asks). The claim's key, found among the stored rows by its label.
fn generated_claim(vault: &mut Vault, agent: &LetIn, subject: EntityId, value: &str, from: &[RowKey]) -> RowKey {
    let new = StateClaimInput { kind: Name::new("memory.claim"), subject, predicate: Name::new("fact.drinks"), value: value.into(), holds: Window::ALWAYS, source: Source::Generated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: from.to_vec(), origin: b"stated/by-the-agent/0001".to_vec() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&new).expect("plain data"), ..ActInput::default() };
    let answer = vault.call(Some(agent.key.clone()), STATE_CLAIM, frame, home());
    applied(vault, answer, &STATE_CLAIM);
    let rows = vault.stored_rows();
    vault.reopen();
    let found: Vec<RowKey> = rows.into_iter().filter(|(key, row)| key.table == TABLE_CLAIM && row.read::<ClaimBody>().is_some_and(|claim| claim.source == Source::Generated)).map(|(key, _)| key).collect();
    assert_eq!(found.len(), 1, "the agent's one generated claim");
    found[0].clone()
}

/// The firings of the upkeep in `receipts`: the pack's own act under its own Grant.
fn firings(receipts: &[Receipt]) -> Vec<&Receipt> {
    receipts.iter().filter(|r| r.verb == verbs::UPKEEP && r.actor == pack_holder(&PACK) && !r.under.is_empty()).collect()
}

/// The rows of one of the pack's tables as stored, read in their stored form. The vault is opened again after.
fn stored<T: Serialize + DeserializeOwned>(vault: &mut Vault, table: &Name) -> Vec<(RowKey, T)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, _)| &key.table == table).filter_map(|(key, row)| row.read_in_form::<T>().ok().map(|read| (key, read))).collect()
}

fn page(vault: &mut Vault, offered_to_archive: bool) -> Vec<StrengthSeen> {
    let page: StrengthPage = vault.owner(verbs::STRENGTH_PAGE, &StrengthPageAsked { after: None, limit: 0, offered_to_archive }, home());
    page.rows
}

/// The first of the four every pack owes: installed and used with no step by hand.
#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let report = vault.install(&declaration());
    let fired = firings(&report.receipts);
    assert_eq!(fired.len(), 1, "the upkeep fires at the first tick after the install, with no ask and no Grant by hand: {:?}", report.refused);
    assert_eq!(fired[0].end, ReceiptEnd::Applied);
    let ana = entity(&mut vault, "ana", home());
    let tea = claim(&mut vault, ana, "Tea", Source::UserStated, &[], "tea-1", home());
    let found: CohortsFound = vault.owner(verbs::COHORTS, &CohortsAsked { subject: RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec()) }, home());
    assert_eq!(found.cohorts.iter().map(|c| c.claims.clone()).collect::<Vec<_>>(), vec![vec![tea]]);
    // One place for the whole call: a candidate of another place refuses the round.
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let version = vault.stored_rows().into_iter().find(|(key, _)| key == &said).map(|(_, row)| row.version()).expect("stored");
    vault.reopen();
    let at = SourceAt { key: said.clone(), version };
    let candidate = |place: Place| Candidate {
        source: at.clone(),
        place,
        text_row: said.clone(),
        passage: ByteSpan { start: 0, end: 16 },
        quote: ByteSpan { start: 4, end: 15 },
        whitespace_folded: false,
        subject: Subject::Entity { entity: RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec()) },
        predicate: "fact.drinks".into(),
        value: "tea".into(),
        confidence: 900,
        speaker: Speaker::Person,
        imported: false,
        made_from: MadeFrom::SavedTags,
        hints: Vec::new(),
        evidence: vec![Cited { text: at.clone(), quote: ByteSpan { start: 4, end: 15 }, whitespace_folded: false }],
        witnesses: vec![at.clone()],
    };
    // Every row of Memory's tables and of this pack's, with its version: the baseline the round must leave as it is
    // (line 41 of the reading: a count of claims would not see a rewrite or an evidence write).
    let memory_rows = |vault: &mut Vault| -> Vec<(RowKey, Id)> {
        let rows = vault.stored_rows();
        vault.reopen();
        rows.into_iter().filter(|(key, _)| key.table.as_str().starts_with("memory.") || key.table.as_str().starts_with("consolidate.")).map(|(key, row)| (key, row.version())).collect()
    };
    let before = memory_rows(&mut vault);
    assert!(before.iter().any(|(key, _)| key.table == TABLE_CLAIM) && before.iter().any(|(key, _)| key == &said), "the baseline holds the claim and the source");
    let apart = refused(vault.owner_answer(verbs::SETTLE, &SettleAsked { candidates: vec![candidate(home()), candidate(elsewhere())] }, home()));
    assert_eq!(apart.word, words::NOT_ONE_PLACE, "{apart:?}");
    // A candidate that cites more quotes than one round reads refuses the round, naming the ceiling.
    let mut cites_too_much = candidate(home());
    cites_too_much.evidence = vec![cites_too_much.evidence[0].clone(); pack_memory_consolidation::body::CITATIONS_PER_CANDIDATE_AT_MOST + 1];
    let over = refused(vault.owner_answer(verbs::SETTLE, &SettleAsked { candidates: vec![cites_too_much] }, home()));
    assert!(over.word == words::OVER_CEILING && over.why.contains("1024"), "{over:?}");
    assert_eq!(memory_rows(&mut vault), before, "the two refusals wrote nothing");
    let ask = SettleAsked { candidates: vec![candidate(home())] };
    let (bytes, receipt) = done(vault.owner_answer(verbs::SETTLE, &ask, home()), &verbs::SETTLE);
    let settled: Settled = decode(&bytes);
    assert_eq!(receipt.word, Some(words::CONFLICT_OPEN));
    let ItemOutcome::ConflictOpen { marker } = &settled.items[0].outcome else {
        panic!("{settled:?}");
    };
    let rows = vault.rows_and_reopen();
    let side = core_memory::lineage_key(marker);
    let (_, lineage) = rows.iter().find(|(key, _)| key == &side).unwrap();
    let sources = lineage.read::<core_memory::Lineage>().unwrap();
    assert_eq!(sources.written_from.len(), 2);
    assert!(sources.sources.contains_key(&said));
    let round = settled.round.unwrap();
    assert!(rows.iter().any(|(key, row)| key == &round && row.stamp.basis == lineage.stamp.basis));
    let after = memory_rows(&mut vault);
    let retry: Settled = vault.owner(verbs::SETTLE, &ask, home());
    assert!(retry.round.is_none());
    assert_eq!(memory_rows(&mut vault), after, "a retry wrote no duplicate members or marker");
}

fn changes_of(vault: &mut Vault, key: &Name) -> usize {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.iter().filter(|(row_key, _)| row_key.table == core_setting::TABLE_CHANGE).filter_map(|(_, row)| row.read_in_form::<core_setting::ChangeRow>().ok()).filter(|change| &change.key == key).count()
}

/// Sentence 9, the half about the key: `consolidate.conflict.may_lift_restriction` is false by default, it is
/// changed by the Owner only, and his change stands in the list of changes. (That no settlement lifts a
/// restriction while it is false is the plan's test; the settlement's write waits for the core.)
#[test]
fn the_key_that_lets_a_settlement_lift_a_restriction_is_false_and_is_changed_by_the_owner_only_and_the_change_stands_in_the_list_of_changes() {
    let mut vault = vault();
    let key = declaration().keys.into_iter().find(|k| k.name == keys::MAY_LIFT_RESTRICTION).expect("declared");
    assert_eq!(key.default, Value::Bool(false));
    let bea = vault.let_in("Bea", Some(home()));
    // She may set a NORMAL key of the pack (the Owner gives her the core's `setting.set`); her set of the risky
    // one is refused by its exact word.
    vault.give(Holder::person(bea.person.0), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let normal = vault.set_signed(Some(bea.key.clone()), keys::COHORT_FLOOR, Value::Int(800));
    assert!(!matches!(normal, CallAnswer::Refused { .. }), "her change of a normal key is admitted: {normal:?}");
    let refusal = refused(vault.set_signed(Some(bea.key.clone()), keys::MAY_LIFT_RESTRICTION, Value::Bool(true)));
    assert_eq!(refusal.word.as_str(), "setting.risky_needs_owner", "{refusal:?}");
    assert_eq!(changes_of(&mut vault, &keys::MAY_LIFT_RESTRICTION), 0, "her refused change is not in the list of changes");
    let answer = vault.set_signed(None, keys::MAY_LIFT_RESTRICTION, Value::Bool(true));
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
    assert_eq!(changes_of(&mut vault, &keys::MAY_LIFT_RESTRICTION), 1, "the Owner's change stands in the list of changes");
}

/// The third of the four every pack owes: a second reader who must not see does not see. In another place with the
/// power she is given no row; in the same place without the power she is refused.
#[test]
fn a_second_reader_who_must_not_see_is_given_no_strength_row_and_no_cohort() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let tea = claim(&mut vault, ana, "tea", Source::UserStated, &[said], "tea", home());
    vault.tick_after(HOUR);
    let subject = RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec());
    assert_eq!(page(&mut vault, false).into_iter().map(|row| row.claim).collect::<Vec<_>>(), vec![tea], "the Owner is given the row");
    let bea = vault.let_in("Bea", Some(elsewhere()));
    let answer = vault.call_as(&bea.key, verbs::STRENGTH_PAGE, &StrengthPageAsked { after: None, limit: 0, offered_to_archive: false }, elsewhere());
    let hers: StrengthPage = decode(&done(answer, &verbs::STRENGTH_PAGE).0);
    assert!(hers.rows.is_empty(), "{hers:?}");
    let answer = vault.call_as(&bea.key, verbs::COHORTS, &CohortsAsked { subject: subject.clone() }, elsewhere());
    let found: CohortsFound = decode(&done(answer, &verbs::COHORTS).0);
    assert!(found.cohorts.is_empty(), "{found:?}");
    // The two other reads: no count of the Owner's claims or rows, no marker page.
    let answer = vault.call_as(&bea.key, verbs::HEALTH, &(), elsewhere());
    let health: Health = decode(&done(answer, &verbs::HEALTH).0);
    assert_eq!(health, Health::default(), "she counts nothing of another world");
    let owners: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!((owners.believed, owners.strength_rows), (1, 1), "the Owner counts what she is not given");
    let answer = vault.call_as(&bea.key, verbs::CONFLICT_PAGE, &ConflictPageAsked { subject: subject.clone(), after: None, limit: 0 }, elsewhere());
    let markers: ConflictPage = decode(&done(answer, &verbs::CONFLICT_PAGE).0);
    assert!(markers.markers.is_empty() && markers.next.is_none());
    let cal = vault.let_in("Cal", None);
    let refusal = refused(vault.call_as(&cal.key, verbs::COHORTS, &CohortsAsked { subject }, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal:?}");
}

/// The quiet time a vault ships with, read from the declaration's own default.
fn quiet_ms() -> u64 {
    let key = declaration().keys.into_iter().find(|k| k.name == keys::ARCHIVE_QUIET_MS).expect("declared");
    key.default.as_int().and_then(|n| u64::try_from(n).ok()).expect("a count of milliseconds")
}

/// Memory's own archive of the row at `key`, called at `home()` by the agent (`Some`) or by the Owner (`None`).
fn memorys_archive(vault: &mut Vault, who: Option<&LetIn>, key: &RowKey) {
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(key).expect("plain data"), ..ActInput::default() };
    let answer = vault.call(who.map(|w| w.key.clone()), powers::ARCHIVE, frame, home());
    applied(vault, answer, &powers::ARCHIVE);
}

/// The agent archives its generated claim with Memory's own verb and restores it with this pack's: the mark's moment.
fn archived_then_restored(vault: &mut Vault, agent: &LetIn, claim: &RowKey) -> u64 {
    memorys_archive(vault, Some(agent), claim);
    agent_does(vault, agent, verbs::RESTORE, &ClaimNamed { claim: claim.clone() });
    let marks: Vec<(RowKey, RestoredRow)> = stored(vault, &kinds::TABLE_RESTORED);
    assert_eq!(marks.len(), 1, "one mark of the restore");
    marks[0].1.restored_at
}

/// Sentence 8 (lines 1 to 3 of the reading): a restore at T with the quiet time Q makes the claim quiet again at
/// exactly T+Q, for the page and for the archive alike (one deadline). The checked
/// archive then writes the mark and the claim leaves the page.
#[test]
fn a_restored_claim_is_quiet_again_at_restore_plus_quiet_not_twice_that_and_an_archive_past_every_fence_is_refused_until_mc3() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let agent = dreamer(&mut vault);
    let generated = generated_claim(&mut vault, &agent, ana, "tea", &[said]);
    vault.tick_after(HOUR);
    vault.tick_after(31 * DAY);
    let restored_at = archived_then_restored(&mut vault, &agent, &generated);
    vault.tick_after(HOUR);
    let until = restored_at + quiet_ms();
    // Each call moves the vault's clock on a little: a minute before T+Q, then T+Q passed (the exact moment is the
    // unit test `the_one_deadline_of_quiet_is_the_later_of_activity_plus_quiet_and_a_restores_window`).
    let wait = until - 60_000 - vault.now();
    vault.tick_after(wait);
    assert!(page(&mut vault, true).is_empty(), "a minute before T+Q the page offers nothing");
    assert_eq!(agent_is_refused(&mut vault, &agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }), words::NOT_ARCHIVABLE, "a minute before T+Q: not quiet");
    vault.tick_after(60_000);
    assert!(vault.now() >= until && vault.now() < until + quiet_ms());
    assert_eq!(page(&mut vault, true).into_iter().map(|row| row.claim).collect::<Vec<_>>(), vec![generated.clone()], "at T+Q the page offers it");
    agent_does(&mut vault, &agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() });
    let mark = core_memory::archive_key_of(&generated);
    assert!(vault.rows_and_reopen().iter().any(|(key, _)| *key == mark));
    vault.tick_after(DAY);
    assert!(!page(&mut vault, false).iter().any(|row| row.claim == generated));
}

/// An agent of the vault under the policy a vault ships with: let in as a member at `home()`, given the pack's
/// STEWARD role there by the Owner's own verb (a role, no power by name, no row of Check-in by hand).
fn steward_agent(vault: &mut Vault) -> LetIn {
    let agent = vault.let_in_agent("Dreamer", Some(home()));
    vault.give(Holder::person(agent.person.0), Some(core_pack_api::decls::grant::roles::STEWARD), &[], core_grant::Reach::At(home()));
    agent
}
