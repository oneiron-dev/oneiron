//! Settlement, visibility and maintenance through the installed pack.

#[path = "../../../test_conversation.rs"]
pub mod conversation;
#[path = "../../../test_memory.rs"]
pub mod memory;
#[path = "../../../test_agent_pack.rs"]
pub mod support;
#[path = "../../../pack-entity-resolution/tests/real_vault/tag_stand_in.rs"]
#[allow(dead_code)]
mod tag_stand_in;
#[path = "../../../test_notes.rs"]
pub mod test_notes;

use core_gate::core_body::part_a::memory::{
    PUT_ENTITY, PUT_RECORD, PutRecordInput, STATE_CLAIM, StateClaimInput,
};
use core_gate::{CallAnswer, Receipt, ReceiptEnd};
use core_memory::contact::KIND_CONTACT;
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
use settle::candidate;
use support::installed;

mod health;
mod markers;
mod named_subject;
mod settle;

const TEST: Purpose = Purpose::new("consolidate.test");
const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}
fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"elsewhere"]))
}

fn vault() -> Vault {
    installed(Build::default().with_pack(declaration(), body()))
}

fn entity(vault: &mut Vault, origin: &str, place: Place) -> EntityId {
    contact(vault, origin, &format!("contact {origin}"), place)
}

fn contact(vault: &mut Vault, origin: &str, label: &str, place: Place) -> EntityId {
    let new = memory::entity(KIND_CONTACT, origin, label);
    let key: RowKey = vault.owner_at(PUT_ENTITY, &new, place);
    EntityId(Id::from_stored(&key.key).expect("an entity's key is its id"))
}

fn record(vault: &mut Vault, origin: &str, text: &str, sensitivity: u8) -> RowKey {
    let new = PutRecordInput { level: sensitivity, ..memory::record_input(origin, text) };
    vault.owner_at(PUT_RECORD, &new, home())
}

fn statement(
    subject: EntityId,
    value: &str,
    source: Source,
    from: &[RowKey],
    origin: &str,
) -> StateClaimInput {
    let origin = format!("stated/{origin}/0001");
    StateClaimInput {
        source,
        written_from: from.to_vec(),
        ..memory::claim_input(subject.0, "fact.drinks", value, origin)
    }
}

fn claim(
    vault: &mut Vault,
    subject: EntityId,
    value: &str,
    source: Source,
    from: &[RowKey],
    origin: &str,
    place: Place,
) -> RowKey {
    vault.owner_at(STATE_CLAIM, &statement(subject, value, source, from, origin), place)
}

// A steward's call and the nested Memory act can ask separately. Each approval must make progress.
fn agent_act<T: Serialize>(v: &mut Vault, who: LetIn, verb: Name, args: &T) -> Result<(), Name> {
    let answer = if verb.is_under(&PACK) {
        v.call_as(&who.key, verb, args, home())
    } else {
        v.call_at(Some(who), verb, args, home())
    };
    let held = match answer {
        CallAnswer::Done { .. } => return Ok(()),
        CallAnswer::Refused { refusal, .. } => return Err(refusal.word),
        CallAnswer::Held { receipt, .. } => receipt,
    };
    let mut seen = std::collections::BTreeSet::new();
    loop {
        let asks = v.open_asks();
        assert!(!asks.is_empty() && asks.iter().all(|a| seen.insert(a.ask)), "stalled {held:?}");
        let (receipts, _) = v.confirm_every_open_ask();
        for receipt in receipts.into_iter().filter(|r| r.call == held.call) {
            match receipt.end {
                ReceiptEnd::Applied => return Ok(()),
                ReceiptEnd::Refused => return Err(receipt.word.unwrap()),
                _ => {}
            }
        }
    }
}

fn generated_claim(v: &mut Vault, agent: &LetIn, subject: EntityId, value: &str, from: &[RowKey]) -> RowKey {
    let new = statement(subject, value, Source::Generated, from, "by-the-agent");
    agent_act(v, *agent, STATE_CLAIM, &new).unwrap();
    let mut claims = v.rows_and_reopen().into_iter().filter(|(key, row)| {
        key.table == TABLE_CLAIM && row.read::<ClaimBody>().unwrap().source == Source::Generated
    });
    let (key, _) = claims.next().unwrap();
    assert!(claims.next().is_none());
    key
}

fn firings(receipts: &[Receipt]) -> Vec<&Receipt> {
    receipts
        .iter()
        .filter(|r| r.verb == verbs::UPKEEP && r.actor == pack_holder(&PACK) && !r.under.is_empty())
        .collect()
}

fn page(vault: &mut Vault, offered_to_archive: bool) -> Vec<StrengthSeen> {
    let page: StrengthPage = vault.owner(
        verbs::STRENGTH_PAGE,
        &StrengthPageAsked { after: None, limit: 0, offered_to_archive },
        home(),
    );
    page.rows
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    let report = vault.install(&declaration());
    let fired = firings(&report.receipts);
    assert_eq!(fired.len(), 1, "automatic upkeep: {:?}", report.refused);
    assert_eq!(fired[0].end, ReceiptEnd::Applied);
    let ana = entity(&mut vault, "ana", home());
    let tea = claim(&mut vault, ana, "Tea", Source::UserStated, &[], "tea-1", home());
    let found: CohortsFound =
        vault.owner(verbs::COHORTS, &CohortsAsked { subject: core_memory::entity_key(ana) }, home());
    assert_eq!(found.cohorts.iter().map(|c| c.claims.clone()).collect::<Vec<_>>(), vec![vec![tea]]);
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let mut c = candidate(&mut vault, ana, "tea", &said);
    c.passage.end = 16;
    c.quote = ByteSpan { start: 4, end: 15 };
    c.evidence[0].quote = c.quote;
    c.witnesses.push(c.source.clone());
    // Include versions to detect in-place rewrites as well as extra claims or evidence.
    let memory_rows = |vault: &mut Vault| -> Vec<(RowKey, Id)> {
        vault
            .rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| {
                key.table.as_str().starts_with("memory.") || key.table.as_str().starts_with("consolidate.")
            })
            .map(|(key, row)| (key, row.version()))
            .collect()
    };
    let before = memory_rows(&mut vault);
    assert!(
        before.iter().any(|(key, _)| key.table == TABLE_CLAIM) && before.iter().any(|(key, _)| key == &said),
        "the baseline holds the claim and the source"
    );
    let mut too_many = c.clone();
    let limit = pack_memory_consolidation::body::CITATIONS_PER_CANDIDATE_AT_MOST;
    too_many.evidence = vec![c.evidence[0].clone(); limit + 1];
    let far = Candidate { place: elsewhere(), ..c.clone() };
    for (candidates, word) in
        [(vec![c.clone(), far], words::NOT_ONE_PLACE), (vec![too_many], words::OVER_CEILING)]
    {
        let denied = refused(vault.owner_answer(verbs::SETTLE, &SettleAsked { candidates }, home()));
        assert_eq!(denied.word, word, "{denied:?}");
        if word == words::OVER_CEILING {
            assert!(denied.why.contains("1024"), "{denied:?}");
        }
        assert_eq!(memory_rows(&mut vault), before, "a refusal wrote rows");
    }
    let ask = SettleAsked { candidates: vec![c] };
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
    vault
        .rows_and_reopen()
        .iter()
        .filter(|(row_key, _)| row_key.table == core_setting::TABLE_CHANGE)
        .map(|(_, row)| row.read_in_form::<core_setting::ChangeRow>().unwrap())
        .filter(|change| &change.key == key)
        .count()
}

#[test]
fn the_key_that_lets_a_settlement_lift_a_restriction_is_false_and_is_changed_by_the_owner_only_and_the_change_stands_in_the_list_of_changes() {
    let mut vault = vault();
    let key = declaration().keys.into_iter().find(|k| k.name == keys::MAY_LIFT_RESTRICTION).expect("declared");
    assert_eq!(key.default, Value::Bool(false));
    let bea = vault.let_in("Bea", Some(home()));
    // She may set a NORMAL key of the pack (the Owner gives her the core's `setting.set`); her set of the risky
    // one is refused by its exact word.
    vault.give(Holder::person(bea.person.0), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let normal = vault.set_signed(Some(bea.key), keys::COHORT_FLOOR, Value::Int(800));
    assert!(!matches!(normal, CallAnswer::Refused { .. }), "her change of a normal key is admitted: {normal:?}");
    let refusal = refused(vault.set_signed(Some(bea.key), keys::MAY_LIFT_RESTRICTION, Value::Bool(true)));
    assert_eq!(refusal.word.as_str(), "setting.risky_needs_owner", "{refusal:?}");
    assert_eq!(changes_of(&mut vault, &keys::MAY_LIFT_RESTRICTION), 0, "her refused change is not in the list of changes");
    vault.put_setting(keys::MAY_LIFT_RESTRICTION, Value::Bool(true));
    assert_eq!(changes_of(&mut vault, &keys::MAY_LIFT_RESTRICTION), 1, "the Owner's change stands in the list of changes");
}

#[test]
fn a_second_reader_who_must_not_see_is_given_no_strength_row_and_no_cohort() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let tea = claim(&mut vault, ana, "tea", Source::UserStated, &[said], "tea", home());
    vault.tick_after(HOUR);
    let subject = core_memory::entity_key(ana);
    assert_eq!(page(&mut vault, false).into_iter().map(|row| row.claim).collect::<Vec<_>>(), vec![tea], "the Owner is given the row");
    let bea = vault.let_in("Bea", Some(elsewhere()));
    let hers: StrengthPage = vault.done_by(Some(bea.key), verbs::STRENGTH_PAGE, &StrengthPageAsked { after: None, limit: 0, offered_to_archive: false }, elsewhere());
    assert!(hers.rows.is_empty(), "{hers:?}");
    let found: CohortsFound = vault.done_by(Some(bea.key), verbs::COHORTS, &CohortsAsked { subject: subject.clone() }, elsewhere());
    assert!(found.cohorts.is_empty(), "{found:?}");
    // The two other reads: no count of the Owner's claims or rows, no marker page.
    let health: Health = vault.done_by(Some(bea.key), verbs::HEALTH, &(), elsewhere());
    assert_eq!(health, Health::default(), "she counts nothing of another world");
    let owners: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!((owners.believed, owners.strength_rows), (1, 1), "the Owner counts what she is not given");
    let markers: ConflictPage = vault.done_by(Some(bea.key), verbs::CONFLICT_PAGE, &ConflictPageAsked { subject: subject.clone(), after: None, limit: 0 }, elsewhere());
    assert!(markers.markers.is_empty() && markers.next.is_none());
    let cal = vault.let_in("Cal", None);
    let refusal = refused(vault.call_as(&cal.key, verbs::COHORTS, &CohortsAsked { subject }, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal:?}");
}

fn quiet_ms() -> u64 {
    let key = declaration().keys.into_iter().find(|k| k.name == keys::ARCHIVE_QUIET_MS).expect("declared");
    key.default.as_int().and_then(|n| u64::try_from(n).ok()).expect("a count of milliseconds")
}

fn archived_then_restored(v: &mut Vault, agent: LetIn, claim: &RowKey) -> u64 {
    agent_act(v, agent, powers::ARCHIVE, claim).unwrap();
    agent_act(v, agent, verbs::RESTORE, &ClaimNamed { claim: claim.clone() }).unwrap();
    let mut marks = v.rows_and_reopen().into_iter()
        .filter(|(key, _)| key.table == kinds::TABLE_RESTORED)
        .map(|(_, row)| row.read_in_form::<RestoredRow>().unwrap());
    let mark = marks.next().unwrap();
    assert!(marks.next().is_none());
    mark.restored_at
}

#[test]
fn a_restored_claim_is_quiet_again_at_restore_plus_quiet_not_twice_that_and_an_archive_past_every_fence_is_refused_until_mc3() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let agent = steward_agent(&mut vault);
    let generated = generated_claim(&mut vault, &agent, ana, "tea", &[said]);
    vault.tick_after(HOUR);
    vault.tick_after(31 * DAY);
    let restored_at = archived_then_restored(&mut vault, agent, &generated);
    vault.tick_after(HOUR);
    let until = restored_at + quiet_ms();
    // Each call moves the vault's clock on a little: a minute before T+Q, then T+Q passed (the exact moment is the
    // unit test `the_one_deadline_of_quiet_is_the_later_of_activity_plus_quiet_and_a_restores_window`).
    let wait = until - 60_000 - vault.now();
    vault.tick_after(wait);
    assert!(page(&mut vault, true).is_empty(), "a minute before T+Q the page offers nothing");
    assert_eq!(agent_act(&mut vault, agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }).unwrap_err(), words::NOT_ARCHIVABLE, "a minute before T+Q: not quiet");
    vault.tick_after(60_000);
    assert!(vault.now() >= until && vault.now() < until + quiet_ms());
    assert_eq!(page(&mut vault, true).into_iter().map(|row| row.claim).collect::<Vec<_>>(), vec![generated.clone()], "at T+Q the page offers it");
    agent_act(&mut vault, agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }).unwrap();
    let mark = core_memory::archive_key_of(&generated);
    assert!(vault.rows_and_reopen().iter().any(|(key, _)| *key == mark));
    vault.tick_after(DAY);
    assert!(!page(&mut vault, false).iter().any(|row| row.claim == generated));
}

fn steward_agent(vault: &mut Vault) -> LetIn {
    let agent = vault.let_in_agent("Dreamer", Some(home()));
    vault.give(Holder::person(agent.person.0), Some(core_pack_api::decls::grant::roles::STEWARD), &[], core_grant::Reach::At(home()));
    agent
}
