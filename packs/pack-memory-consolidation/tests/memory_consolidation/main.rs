//! The pack in a real, rooted vault through the base host: `open`, `call`, `tick` only. Every claim, record and
//! entity is written by the core's own verbs; the pack is installed by the core's verb and one tick. Each test is
//! named for the part of its sentence of the gate that it proves (the brief's section 6); the parts that wait for
//! the core are in `NOTES.md`.

use core_gate::core_body::part_a::memory::{PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput, REDACT, Redaction, STATE_CLAIM, SUPERSEDE_CLAIM, StateClaimInput, SupersedeClaimInput};
use core_gate::types::CallId;
use core_gate::{CallAnswer, Receipt, ReceiptEnd};
use core_memory::contact::KIND_CONTACT;
use core_pack_api::{Access, ActInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, EntityId, Source, Stake, TABLE_CLAIM, claim_of_key};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::RowKey;
use pack_memory_consolidation::forms::*;
use pack_memory_consolidation::{PACK, body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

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
    let new = PutRecordInput { kind: Name::new("memory.record"), text: text.into(), fields: Default::default(), source: Source::UserStated, level: sensitivity, written_from: Vec::new(), origin: origin.as_bytes().to_vec() };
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

/// The agent states a claim labelled Generated with the core's own verb (held for the Owner's confirm where the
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
    // The round reads its sources and plans; its write is declared and answers the word for "not built here yet":
    // nothing is written in its place. One place for the whole call: a candidate of another place refuses the round.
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
    let refusal = refused(vault.owner_answer(verbs::SETTLE, &SettleAsked { candidates: vec![candidate(home())] }, home()));
    assert_eq!(refusal.word, words::NOT_BUILT, "{refusal:?}");
    assert!(refusal.why.contains("1 items for 1 candidates"), "the round was planned up to its items: {}", refusal.why);
    assert_eq!(memory_rows(&mut vault), before, "no row of Memory or of the pack was written, rewritten or deleted by the round");
}

/// Sentence 5, the parts that stand today: after a close, a reopen and a tick the upkeep has counted the claims and
/// the sources they name that were written since its cursor, and a repeat of an earlier act returns its first
/// answer. NOT proved here: the marker where one claim has two live replacements. Memory closes the claim a live
/// replacement replaces, and a second replacement of a closed claim is refused; two live ones arise from two held
/// replacements both accepted (Memory's accept of a held claim, which no verb of the core and no landed pack offers
/// a test today) or from two machines (the set-up's note ph-13: a claim at a world does not reach the second
/// machine). Its rule is the unit test `a_marker_is_due_for_two_live_replacements_at_one_place_and_never_across_two`.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_upkeep_has_counted_the_claims_and_sources_since_its_cursor_and_a_repeated_act_answers_its_first_answer() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let (first, second) = (record(&mut vault, "r1", "Ana ordered tea.", level::PRIVATE), record(&mut vault, "r2", "Ana asked for tea again.", level::PRIVATE));
    let tea = claim(&mut vault, ana, "tea", Source::UserStated, &[first.clone(), second], "tea", home());
    let mate = claim(&mut vault, ana, "mate", Source::UserStated, &[first], "mate", home());
    vault.close();
    vault.reopen();
    let report = vault.tick_after(HOUR);
    let fired = firings(&report.receipts);
    assert_eq!((fired.len(), fired[0].end.clone()), (1, ReceiptEnd::Applied), "{:?}", report.refused);
    // The entry that hears (line 37 of the reading) ran the same pass on the committed claims and edges, sooner than
    // the cadence; both move the job's one cursor, so the two claims are counted once between them.
    let heard: Vec<&Receipt> = report.receipts.iter().filter(|r| r.verb == verbs::UPKEEP_HEARD).collect();
    assert!(!heard.is_empty() && heard.iter().all(|r| r.end == ReceiptEnd::Applied), "the entry that hears ran: {:?}", report.receipts);
    // The job's own cursor row (the only one so far) keeps what its last run counted.
    let cursor = |vault: &mut Vault| -> CursorRow {
        let cursors: Vec<(RowKey, CursorRow)> = stored(vault, &kinds::TABLE_CURSOR);
        assert_eq!(cursors.len(), 1);
        cursors[0].1.clone()
    };
    let counted = cursor(&mut vault);
    assert!(counted.counted_until >= report.receipts.iter().map(|r| r.at.0).min().unwrap_or(0), "the cursor has passed the claims");
    let rows: Vec<(RowKey, StrengthRow)> = stored(&mut vault, &kinds::TABLE_STRENGTH);
    let sources_of = |claim: &RowKey| rows.iter().find(|(key, _)| key.key.starts_with(&claim.key)).map(|(_, row)| row.distinct_sources);
    assert_eq!((rows.len(), sources_of(&tea), sources_of(&mate)), (2, Some(2), Some(1)));
    let health: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!((health.believed, health.strength_rows, health.open_markers), (2, 2, 0));
    // Since its cursor: the next run counts nothing, and its cursor has moved on.
    let again = vault.tick_after(HOUR);
    assert_eq!(firings(&again.receipts).len(), 1, "{:?}", again.refused);
    let later = cursor(&mut vault);
    assert_eq!((later.claims, later.edges), (0, 0));
    assert!(later.counted_until > counted.counted_until);
    // A repeat of one act (one call id told twice through the base host) answers its first answer, though a claim
    // was written in between; a new act counts that claim.
    let frame = ActInput { args: postcard::to_allocvec(&()).expect("plain data"), ..ActInput::default() }.encode();
    let tell = |vault: &mut Vault, id: &[u8]| -> UpkeepRun {
        let answer = vault.host().call_with_this_machines_key(CallId::of(&[id]), verbs::UPKEEP, frame.clone(), home());
        decode(&done(answer.expect("this machine keeps the Owner's key"), &verbs::UPKEEP).0)
    };
    let once = tell(&mut vault, b"one upkeep");
    assert_eq!((once.claims, once.edges), (2, 3), "a run by hand reads no cursor: a full pass of that place, two claims and the three sources they name");
    claim(&mut vault, ana, "water", Source::UserStated, &[], "water", home());
    assert_eq!(tell(&mut vault, b"one upkeep"), once, "the repeat answers the first answer");
    assert_eq!(tell(&mut vault, b"another upkeep").claims, 3, "a manual act reads no cursor: a full pass of what its caller is shown");
    // Line 13 of the reading: a manual act moves no cursor the job reads; the job's row stands as its run left it.
    assert_eq!(cursor(&mut vault), later, "the job's cursor is the job's alone");
}

/// Sentence 6: a reader who may not read every source behind a strength row gets no such row; and no cohort joins
/// claims of two places (a world and a project inside it), while equal claims of one place are one cohort.
#[test]
fn a_reader_who_may_not_read_every_source_behind_a_strength_row_gets_no_such_row_and_no_cohort_joins_claims_of_two_places() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let open = record(&mut vault, "open", "Ana ordered tea.", level::PRIVATE);
    let closed = record(&mut vault, "closed", "Ana told her doctor she drinks mate.", level::PRIVATE);
    let tea = claim(&mut vault, ana, "tea", Source::UserStated, &[open.clone()], "tea", home());
    let mate = claim(&mut vault, ana, "mate", Source::UserStated, &[open, closed.clone()], "mate", home());
    let report = vault.tick_after(HOUR);
    assert_eq!(firings(&report.receipts).len(), 1, "{:?}", report.refused);
    // Bea is a member at the same place with the pack's read power. While she reads every source she is given both.
    let bea = vault.let_in("Bea", Some(home()));
    let hers = |vault: &mut Vault| -> Vec<RowKey> {
        let answer = vault.call_as(&bea.key, verbs::STRENGTH_PAGE, &StrengthPageAsked { after: None, limit: 0, offered_to_archive: false }, home());
        let page: StrengthPage = decode(&done(answer, &verbs::STRENGTH_PAGE).0);
        page.rows.into_iter().map(|row| row.claim).collect()
    };
    let both = hers(&mut vault);
    assert!(both.contains(&tea) && both.contains(&mate), "she is given both rows while she reads every source: {both:?}");
    // A page of one row names where the next goes on, and the next page holds the other row and ends there.
    let first: StrengthPage = vault.owner(verbs::STRENGTH_PAGE, &StrengthPageAsked { after: None, limit: 1, offered_to_archive: false }, home());
    let rest: StrengthPage = vault.owner(verbs::STRENGTH_PAGE, &StrengthPageAsked { after: first.next.clone(), limit: 1, offered_to_archive: false }, home());
    assert_eq!((first.rows.len(), first.next.as_ref(), rest.rows.len(), rest.next.as_ref()), (1, Some(&first.rows[0].claim), 1, None));
    assert_ne!(first.rows[0].claim, rest.rows[0].claim);
    // The Owner redacts the second source: it is sealed. She may no longer read every source behind the second
    // row, and is given the first row only.
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&Redaction { key: closed, text: "[redacted]".into() }).expect("plain data"), ..ActInput::default() };
    let redacted = vault.owner_frame(REDACT, frame, home());
    vault.done_or_confirmed(redacted, &REDACT);
    assert_eq!(hers(&mut vault), vec![tea.clone()], "the row behind which she reads every source, and no other");

    // Cohorts: two equal claims at the world, one equal claim at a project inside it.
    let project = vault.start_project("garden", world());
    let ben = entity(&mut vault, "ben", project);
    let (a, b) = (claim(&mut vault, ben, "Tea", Source::UserStated, &[], "a", home()), claim(&mut vault, ben, " tea ", Source::UserStated, &[], "b", home()));
    let inside = claim(&mut vault, ben, "tea", Source::UserStated, &[], "c", project);
    let found: CohortsFound = vault.owner(verbs::COHORTS, &CohortsAsked { subject: RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ben.0.to_stored().to_vec()) }, home());
    let mut groups: Vec<Vec<RowKey>> = found.cohorts.iter().map(|c| c.claims.clone()).collect();
    groups.sort();
    let mut together = vec![a, b];
    together.sort();
    let mut wanted = vec![together, vec![inside]];
    wanted.sort();
    assert_eq!(groups, wanted, "the two claims of the world are one cohort; the claim of the project is its own");
    assert!(found.cohorts.iter().all(|c| c.place == home() || c.place == project) && found.cohorts[0].place != found.cohorts[1].place);
}

/// Sentence 8, its first half, as far as it stands: a weak, quiet, generated claim of the caller is offered and passes
/// every fence of the pack (its archive then waits for MC-3), is restored, and the next pass leaves it alone; a stated
/// claim with the same score is untouched; no row is deleted.
#[test]
fn a_weak_quiet_generated_claim_of_the_caller_passes_every_fence_and_is_restored_and_the_next_pass_leaves_it_alone_and_no_row_is_deleted() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let agent = dreamer(&mut vault);
    let generated = generated_claim(&mut vault, &agent, ana, "tea", &[said.clone()]);
    let stated = claim(&mut vault, ana, "mate", Source::UserStated, &[said], "stated", home());
    vault.tick_after(HOUR);
    assert!(page(&mut vault, true).is_empty(), "nothing is offered before the quiet time has passed");
    assert_eq!(agent_is_refused(&mut vault, &agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }), words::NOT_ARCHIVABLE, "not quiet yet");
    vault.tick_after(31 * DAY);
    let all = page(&mut vault, false);
    let score_of = |claim: &RowKey| all.iter().find(|row| &row.claim == claim).map(|row| (row.score, row.offered_to_archive));
    let (weak, offered) = score_of(&generated).expect("the generated claim's row");
    assert!(weak < 400 && offered, "weak and quiet: {weak}");
    assert_eq!(score_of(&stated), Some((weak, false)), "a stated claim with the same score is not offered");
    assert_eq!(page(&mut vault, true).into_iter().map(|row| row.claim).collect::<Vec<_>>(), vec![generated.clone()]);
    let not_stated = refused(vault.owner_answer(verbs::ARCHIVE, &ClaimNamed { claim: stated.clone() }, home()));
    assert_eq!(not_stated.word, words::NOT_ARCHIVABLE, "a stated claim is untouched: {not_stated:?}");
    let not_his = refused(vault.owner_answer(verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }, home()));
    assert_eq!(not_his.word, words::NOT_ARCHIVABLE, "the archive is for the caller's OWN generated claim: {not_his:?}");

    let claims_stored = |vault: &mut Vault| -> Vec<RowKey> {
        let rows = vault.stored_rows();
        vault.reopen();
        rows.into_iter().map(|(key, _)| key).filter(|key| key.table == TABLE_CLAIM).collect()
    };
    let before = claims_stored(&mut vault);
    // Past every fence of the pack its archive answers "not built" and archives nothing (need MC-3: the body cannot
    // see a replacement that waits where its caller is not shown it). Memory's own archive takes the claim away.
    assert_eq!(agent_is_refused(&mut vault, &agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }), words::NOT_BUILT, "past every fence: waits for MC-3");
    assert!(page(&mut vault, false).iter().any(|row| row.claim == generated), "nothing archived by the pack");
    memorys_archive(&mut vault, Some(&agent), &generated);
    assert!(page(&mut vault, false).iter().all(|row| row.claim != generated), "an archived claim is shown no more");
    assert_eq!(claims_stored(&mut vault), before, "no row is deleted: the archived claim's row stands");

    agent_does(&mut vault, &agent, verbs::RESTORE, &ClaimNamed { claim: generated.clone() });
    assert!(page(&mut vault, false).iter().any(|row| row.claim == generated), "the restored claim is shown again");
    assert!(page(&mut vault, true).is_empty(), "the next pass leaves it alone: it is not offered again");
    assert_eq!(agent_is_refused(&mut vault, &agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }), words::NOT_ARCHIVABLE, "restored: not archived again");
    // The upkeep folds the restore into the strength row as a fresh quiet window and drops its mark.
    vault.tick_after(HOUR);
    assert!(page(&mut vault, true).is_empty(), "nor after the upkeep's next run");
    let row = page(&mut vault, false).into_iter().find(|row| row.claim == generated).expect("its row");
    assert!(row.quiet_until.is_some_and(|until| until.0 > vault.now()), "a fresh quiet window: {row:?}");
    assert!(stored::<RestoredRow>(&mut vault, &kinds::TABLE_RESTORED).is_empty(), "the mark of the restore is gone");
    assert_eq!(claims_stored(&mut vault), before, "no row is deleted");
}

/// A door of the declaration: the undo that `consolidate.restore` names takes a restored claim back to the archive
/// at once (this pack's own archive would refuse it inside the fresh quiet window), and the claim's row stands.
#[test]
fn the_declared_undo_of_a_restore_takes_the_restored_claim_back_to_the_archive() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let agent = dreamer(&mut vault);
    let generated = generated_claim(&mut vault, &agent, ana, "tea", &[said]);
    vault.tick_after(HOUR);
    vault.tick_after(31 * DAY);
    memorys_archive(&mut vault, Some(&agent), &generated);
    agent_does(&mut vault, &agent, verbs::RESTORE, &ClaimNamed { claim: generated.clone() });
    assert!(page(&mut vault, false).iter().any(|row| row.claim == generated), "restored and shown");
    assert_eq!(agent_is_refused(&mut vault, &agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }), words::NOT_ARCHIVABLE, "the pack's archive refuses it");
    let undo = declaration()
        .verbs
        .into_iter()
        .find(|v| v.name == verbs::RESTORE)
        .and_then(|v| match v.access {
            Access::Write { undo, .. } => undo.verb().cloned(),
            _ => None,
        })
        .expect("a restore names the verb that takes it back");
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&generated).expect("plain data"), ..ActInput::default() };
    let answer = vault.call(Some(agent.key.clone()), undo.clone(), frame, home());
    applied(&mut vault, answer, &undo);
    assert!(page(&mut vault, false).iter().all(|row| row.claim != generated), "archived again: shown no more");
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(rows.iter().any(|(key, _)| key == &generated), "no row is deleted: the claim's row stands");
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

/// The fourth: an erase reaches every row the pack writes today, with its body switched off. The strength row and
/// the mark of a restore hang on the claim's key and go with the erase of the claim's source; the cursor holds a
/// moment and two totals and stays.
#[test]
fn an_erase_of_a_source_takes_the_strength_row_and_the_mark_of_a_restore_with_the_body_switched_off() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let agent = dreamer(&mut vault);
    let generated = generated_claim(&mut vault, &agent, ana, "tea", &[said.clone()]);
    vault.tick_after(HOUR);
    vault.tick_after(31 * DAY);
    memorys_archive(&mut vault, Some(&agent), &generated);
    agent_does(&mut vault, &agent, verbs::RESTORE, &ClaimNamed { claim: generated.clone() });
    let holding = |vault: &mut Vault| -> Vec<String> { vault.tables_holding(&generated.key).into_iter().filter(|table| table.starts_with("consolidate.")).collect() };
    let mut before = holding(&mut vault);
    before.sort();
    vault.reopen();
    assert_eq!(before, vec!["consolidate.restored (consolidate.restored)".to_string(), "consolidate.strength (consolidate.strength)".to_string()], "the claim's key stands in the two tables before the erase");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&said, home());
    assert_eq!(holding(&mut vault), Vec::<String>::new(), "no row of the pack's holds the claim's key after the erase, the body off");
    vault.reopen();
    let cursors: Vec<(RowKey, CursorRow)> = stored(&mut vault, &kinds::TABLE_CURSOR);
    assert!(!cursors.is_empty(), "the cursor stays: a moment and two totals, no key of any claim");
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
/// exactly T+Q, for the page and for the archive alike (one deadline). There every fence of the pack passes, and
/// the archive is still refused, by the word for "not built", and archives nothing: the body sees the replacements
/// its caller is shown, not every one that waits, so it cannot prove that nothing waits; Memory's archive that
/// refuses while a replacement waits (need MC-3) turns this refusal into the archive.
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
    assert_eq!(agent_is_refused(&mut vault, &agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }), words::NOT_BUILT, "at T+Q every fence of the pack passes: the archive waits for MC-3");
    vault.tick_after(DAY);
    assert_eq!(agent_is_refused(&mut vault, &agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }), words::NOT_BUILT, "after T+Q the same");
    assert!(page(&mut vault, false).iter().any(|row| row.claim == generated), "nothing was archived");
}

/// Line 4 of the reading: a mark of a restore goes only in the batch that folds it into a strength row. A manual
/// upkeep that is not shown the restored claim (archived again by Memory's own verb) leaves the mark for the job.
#[test]
fn a_manual_upkeep_that_is_not_shown_a_restored_claim_leaves_the_mark_of_its_restore() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let agent = dreamer(&mut vault);
    let generated = generated_claim(&mut vault, &agent, ana, "tea", &[said]);
    vault.tick_after(HOUR);
    archived_then_restored(&mut vault, &agent, &generated);
    memorys_archive(&mut vault, Some(&agent), &generated);
    let _run: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    assert_eq!(stored::<RestoredRow>(&mut vault, &kinds::TABLE_RESTORED).len(), 1, "the mark of a claim the act is not shown stays");
}

/// Sentence 6 (line 6 of the reading): a live claim whose source is archived NOW: the claim is still shown, and its
/// strength row is on no page and in no count, though the row was written while every source was shown.
#[test]
fn a_live_claim_whose_source_is_archived_now_has_no_strength_row_on_the_page_and_none_in_the_count() {
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let (open, other) = (record(&mut vault, "open", "Ana ordered tea.", level::PRIVATE), record(&mut vault, "other", "Ana asked for tea again.", level::PRIVATE));
    let tea = claim(&mut vault, ana, "tea", Source::UserStated, &[open, other.clone()], "tea", home());
    vault.tick_after(HOUR);
    assert_eq!(page(&mut vault, false).into_iter().map(|row| row.claim).collect::<Vec<_>>(), vec![tea.clone()]);
    memorys_archive(&mut vault, None, &other);
    let subject = RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec());
    let found: CohortsFound = vault.owner(verbs::COHORTS, &CohortsAsked { subject }, home());
    assert_eq!(found.cohorts.iter().flat_map(|c| c.claims.clone()).collect::<Vec<_>>(), vec![tea], "the claim itself is still shown");
    assert!(page(&mut vault, false).is_empty(), "no strength row over a source that is not shown now");
    let health: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!(health.strength_rows, 0, "{health:?}");
}

/// Sentence 6 (line 7 of the reading): two SIBLING projects of one world with equal claims, under one read that may
/// see both: two cohorts, each of the claims of one project. (Two relationship places: the proofs' host has no
/// helper that starts a relationship place; that clause is NOT PASSED for want of one.)
#[test]
fn equal_claims_at_two_sibling_projects_under_one_read_are_two_cohorts_each_of_one_project() {
    let mut vault = vault();
    let (garden, kitchen) = (vault.start_project("garden", world()), vault.start_project("kitchen", world()));
    let ben = entity(&mut vault, "ben", home());
    let at_garden = claim(&mut vault, ben, "tea", Source::UserStated, &[], "g", garden);
    let at_kitchen = claim(&mut vault, ben, "Tea", Source::UserStated, &[], "k", kitchen);
    let found: CohortsFound = vault.owner(verbs::COHORTS, &CohortsAsked { subject: RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ben.0.to_stored().to_vec()) }, home());
    let mut seen: Vec<(Place, Vec<RowKey>)> = found.cohorts.iter().map(|c| (c.place, c.claims.clone())).collect();
    seen.sort_by(|a, b| a.1.cmp(&b.1));
    let mut wanted = vec![(garden, vec![at_garden]), (kitchen, vec![at_kitchen])];
    wanted.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(seen, wanted, "one cohort for each project, its members asserted");
}

/// PORT line 26 of the reading (old `memory/claim_cluster.rs` lines 166 to 200): a cohort is the partition of one
/// subject, one predicate root and one place, whatever its members' values; its id is bound to its members, so a
/// cohort that gains a member is another cohort.
#[test]
fn claims_of_one_root_at_one_place_with_two_values_are_one_cohort_whose_id_is_bound_to_its_members() {
    let mut vault = vault();
    let garden = vault.start_project("garden", world());
    let ben = entity(&mut vault, "ben", home());
    let subject = CohortsAsked { subject: RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ben.0.to_stored().to_vec()) };
    let tea = claim(&mut vault, ben, "tea", Source::UserStated, &[], "t", garden);
    let first: CohortsFound = vault.owner(verbs::COHORTS, &subject, home());
    let coffee = claim(&mut vault, ben, "coffee", Source::UserStated, &[], "c", garden);
    let found: CohortsFound = vault.owner(verbs::COHORTS, &subject, home());
    let mut both = vec![tea, coffee];
    both.sort();
    assert_eq!(found.cohorts.iter().map(|c| (c.place, c.claims.clone())).collect::<Vec<_>>(), vec![(garden, both)], "one partition, two values");
    assert_ne!(first.cohorts[0].id, found.cohorts[0].id, "the id names the members");
}

/// Line 17 of the reading: a round is at ONE place, the call's. A candidate whose text row stands at another place
/// (here a project narrower than the place the candidate names), or that names a place narrower than the call's, is
/// refused by name (`NotOnePlace`) and changes nothing for the other candidate, which is planned.
#[test]
fn a_candidate_whose_text_row_or_place_is_not_the_rounds_one_place_is_refused_by_name_and_the_other_is_planned() {
    let mut vault = vault();
    let project = vault.start_project("garden", world());
    let ana = entity(&mut vault, "ana", home());
    let put = |vault: &mut Vault, origin: &str, text: &str, place: Place| -> (RowKey, SourceAt) {
        let new = PutRecordInput { kind: Name::new("memory.record"), text: text.into(), fields: Default::default(), source: Source::UserStated, level: level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() };
        let key: RowKey = core_verb(vault, PUT_RECORD, &new, place);
        let version = vault.stored_rows().into_iter().find(|(k, _)| k == &key).map(|(_, row)| row.version()).expect("stored");
        vault.reopen();
        (key.clone(), SourceAt { key, version })
    };
    let (said, said_at) = put(&mut vault, "said", "Ana ordered tea.", home());
    let (inner, inner_at) = put(&mut vault, "inner", "Ana ordered mate.", project);
    let candidate = |text: &RowKey, at: &SourceAt, value: &str, place: Place| Candidate {
        source: at.clone(),
        place,
        text_row: text.clone(),
        passage: ByteSpan { start: 0, end: 16 },
        quote: ByteSpan { start: 4, end: 15 },
        whitespace_folded: false,
        subject: Subject::Entity { entity: RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec()) },
        predicate: "fact.drinks".into(),
        value: value.into(),
        confidence: 900,
        speaker: Speaker::Person,
        imported: false,
        made_from: MadeFrom::SavedTags,
        hints: Vec::new(),
        evidence: vec![Cited { text: at.clone(), quote: ByteSpan { start: 4, end: 15 }, whitespace_folded: false }],
        witnesses: vec![at.clone()],
    };
    let round = |vault: &mut Vault, candidates: Vec<Candidate>| refused(vault.owner_answer(verbs::SETTLE, &SettleAsked { candidates }, home()));
    let alone = round(&mut vault, vec![candidate(&said, &said_at, "tea", home())]);
    assert!(alone.why.contains("1 items for 1 candidates"), "{}", alone.why);
    // A text row at the project, the candidate naming the world: refused by name, the other planned as alone.
    let wider = round(&mut vault, vec![candidate(&said, &said_at, "tea", home()), candidate(&inner, &inner_at, "mate", home())]);
    assert!(wider.why.contains("1 items for 2 candidates") && wider.why.contains("NotOnePlace"), "{}", wider.why);
    // A candidate naming the project, a place narrower than the call's: refused by name the same way.
    let narrower = round(&mut vault, vec![candidate(&said, &said_at, "tea", home()), candidate(&inner, &inner_at, "mate", project)]);
    assert!(narrower.why.contains("1 items for 2 candidates") && narrower.why.contains("NotOnePlace"), "{}", narrower.why);
}

/// The rest of line 17 of the reading: the primary text row is a row the candidate pins (the source or a cited row,
/// whose version is checked); every cited quote lies inside its row's text; every witness is shown at the version
/// named. A candidate that fails one is refused by name, alone; the other is planned.
#[test]
fn a_candidate_whose_text_row_is_unpinned_or_whose_cited_span_or_witness_does_not_hold_is_refused_by_name_alone() {
    let mut vault = vault();
    let project = vault.start_project("garden", world());
    let ana = entity(&mut vault, "ana", home());
    let put = |vault: &mut Vault, origin: &str, text: &str, place: Place| -> (RowKey, SourceAt) {
        let new = PutRecordInput { kind: Name::new("memory.record"), text: text.into(), fields: Default::default(), source: Source::UserStated, level: level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() };
        let key: RowKey = core_verb(vault, PUT_RECORD, &new, place);
        let version = vault.stored_rows().into_iter().find(|(k, _)| k == &key).map(|(_, row)| row.version()).expect("stored");
        vault.reopen();
        (key.clone(), SourceAt { key, version })
    };
    let (said, said_at) = put(&mut vault, "said", "Ana ordered tea.", home());
    let (inner, inner_at) = put(&mut vault, "inner", "Ana ordered mate.", project);
    let candidate = |text: &RowKey, at: &SourceAt, value: &str, place: Place| Candidate {
        source: at.clone(),
        place,
        text_row: text.clone(),
        passage: ByteSpan { start: 0, end: 16 },
        quote: ByteSpan { start: 4, end: 15 },
        whitespace_folded: false,
        subject: Subject::Entity { entity: RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec()) },
        predicate: "fact.drinks".into(),
        value: value.into(),
        confidence: 900,
        speaker: Speaker::Person,
        imported: false,
        made_from: MadeFrom::SavedTags,
        hints: Vec::new(),
        evidence: vec![Cited { text: at.clone(), quote: ByteSpan { start: 4, end: 15 }, whitespace_folded: false }],
        witnesses: vec![at.clone()],
    };
    let round = |vault: &mut Vault, candidates: Vec<Candidate>| refused(vault.owner_answer(verbs::SETTLE, &SettleAsked { candidates }, home()));
    let good = candidate(&said, &said_at, "tea", home());
    let (other, other_at) = put(&mut vault, "other", "Ana ordered tea, then mate.", home());
    let unpinned = Candidate { text_row: other.clone(), ..candidate(&said, &said_at, "mate", home()) };
    let outside = Candidate { evidence: vec![Cited { text: said_at.clone(), quote: ByteSpan { start: 4, end: 400 }, whitespace_folded: false }], ..candidate(&said, &said_at, "mate", home()) };
    let witness = Candidate { witnesses: vec![SourceAt { key: other, version: said_at.version }], ..candidate(&said, &said_at, "mate", home()) };
    let _ = (other_at, inner, inner_at);
    for (bad, word) in [(unpinned, "SourceMoved"), (outside, "QuoteNotFound"), (witness, "SourceMoved")] {
        let answer = round(&mut vault, vec![good.clone(), bad]);
        assert!(answer.why.contains("1 items for 2 candidates") && answer.why.contains(word), "{word}: {}", answer.why);
    }
}

/// An agent of the vault under the policy a vault ships with: let in as a member at `home()`, given the pack's
/// STEWARD role there by the Owner's own verb (a role, no power by name, no row of Check-in by hand).
fn steward_agent(vault: &mut Vault) -> LetIn {
    let agent = vault.let_in_agent("Dreamer", Some(home()));
    vault.give(Holder::person(agent.person.0), Some(core_pack_api::decls::grant::roles::STEWARD), &[], core_grant::Reach::At(home()));
    agent
}

/// The asks an act of the agent's opens, by verb, before the Owner answers any; then how it ends.
fn asks_then_end<T: Serialize>(vault: &mut Vault, agent: &LetIn, verb: Name, args: &T) -> (Vec<String>, Result<ReceiptEnd, Name>) {
    // Memory's verbs read their place from the frame; this pack's read it from the call.
    let answer = if verb.as_str().starts_with("memory.") {
        let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
        vault.call(Some(agent.key.clone()), verb.clone(), frame, home())
    } else {
        vault.call_as(&agent.key, verb.clone(), args, home())
    };
    match answer {
        CallAnswer::Done { .. } => (Vec::new(), Ok(ReceiptEnd::Applied)),
        CallAnswer::Refused { refusal, .. } => (Vec::new(), Err(refusal.word)),
        CallAnswer::Held { receipt, .. } => {
            let asks: Vec<String> = vault.open_asks().into_iter().map(|ask| format!("{ask:?}")).collect();
            let ended = ended_after_confirms(vault, &receipt);
            (asks, if ended.end == ReceiptEnd::Applied { Ok(ReceiptEnd::Applied) } else { Err(ended.word.expect("a refusal's word")) })
        }
    }
}

/// Sentence 8 (line 8 of the reading) under the policy a vault ships with: the agent, the pack's steward at home,
/// states its generated claim with ONE ask of reversible work, which the Owner confirms; the page offers it; the
/// pack's archive (one ask, confirmed) past every fence ends refused by the word for "not built" (MC-3) and writes no archive mark; with
/// a replacement of it proposed that the agent IS shown, the archive ends refused as pending; Memory's own archive
/// asks once and writes the mark.
#[test]
fn under_the_policy_a_vault_ships_with_the_stewards_archive_is_refused_past_every_fence_until_mc3_and_as_pending_with_a_replacement_it_is_shown() {
    use core_pack_api::rows::memory::KIND_ARCHIVE_MARK;
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let agent = steward_agent(&mut vault);
    let reversible = |asks: &[String]| asks.len() == 1 && asks[0].contains("checkin.class.reversible_work");
    let new = StateClaimInput { kind: Name::new("memory.claim"), subject: ana, predicate: Name::new("fact.drinks"), value: "tea".into(), holds: Window::ALWAYS, source: Source::Generated, stake: Stake::Ordinary, level: level::PRIVATE, written_from: vec![said], origin: b"stated/by-the-agent/0001".to_vec() };
    let (asks, end) = asks_then_end(&mut vault, &agent, STATE_CLAIM, &new);
    assert!(reversible(&asks) && end == Ok(ReceiptEnd::Applied), "one ask of reversible work, then applied: {asks:?} {end:?}");
    vault.tick_after(HOUR);
    vault.tick_after(31 * DAY);
    let offered: Vec<RowKey> = page(&mut vault, true).into_iter().map(|row| row.claim).collect();
    let [generated] = offered.as_slice() else { panic!("the agent's one generated claim is offered: {offered:?}") };
    let marks = |vault: &mut Vault| vault.stored_rows().into_iter().filter(|(_, row)| row.kind == KIND_ARCHIVE_MARK).count();
    let before = marks(&mut vault);
    vault.reopen();
    let (asks, end) = asks_then_end(&mut vault, &agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() });
    assert!(reversible(&asks) && end == Err(words::NOT_BUILT), "one ask, then past every fence: waits for MC-3: {asks:?} {end:?}");
    assert_eq!(marks(&mut vault), before, "no archive mark is written");
    vault.reopen();
    // The Owner proposes a replacement of it, labelled a tool's output: held as proposed, and the agent is shown it.
    let (subject, old) = claim_of_key(generated).expect("a claim's key");
    let replacement = SupersedeClaimInput { old, claim: StateClaimInput { value: "mate".into(), source: Source::ToolOutput, written_from: Vec::new(), origin: b"stated/replacement/0001".to_vec(), subject, ..new.clone() } };
    let proposed = vault.owner_frame(SUPERSEDE_CLAIM, ActInput { place: Some(home()), args: postcard::to_allocvec(&replacement).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(proposed, &SUPERSEDE_CLAIM);
    assert!(waits_on_a_proposed_replacement(&mut vault, generated), "a replacement waits as proposed; the claim stands");
    let (asks, end) = asks_then_end(&mut vault, &agent, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() });
    assert!(reversible(&asks) && end == Err(words::NOT_ARCHIVABLE), "one ask, then a replacement it is shown waits: refused as pending: {asks:?} {end:?}");
    assert_eq!(marks(&mut vault), before, "no archive mark is written");
    vault.reopen();
    let (asks, end) = asks_then_end(&mut vault, &agent, powers::ARCHIVE, generated);
    assert!(reversible(&asks) && end == Ok(ReceiptEnd::Applied), "Memory's own archive asks once: {asks:?} {end:?}");
    assert_eq!(marks(&mut vault), before + 1, "Memory's archive writes its mark");
    vault.reopen();
}

/// Line 2 of the reading, what holds today: the agent's archive is held for its one ask; while the ask is open the
/// Owner proposes a replacement of the claim; when the Owner confirms, the body runs and reads it, and the archive
/// ends refused as pending. No nested archive is ever started, so none can be held and applied after a replacement
/// arrives. With MC-3, Memory's own archive refuses in the same move as well.
#[test]
fn a_replacement_proposed_while_the_archives_ask_is_open_refuses_the_archive_and_no_nested_archive_is_started_until_mc3() {
    use core_pack_api::rows::memory::KIND_ARCHIVE_MARK;
    let mut vault = vault();
    let ana = entity(&mut vault, "ana", home());
    let said = record(&mut vault, "said", "Ana ordered tea.", level::PRIVATE);
    let agent = steward_agent(&mut vault);
    let generated = generated_claim(&mut vault, &agent, ana, "tea", &[said]);
    vault.tick_after(HOUR);
    vault.tick_after(31 * DAY);
    let CallAnswer::Held { receipt, .. } = vault.call_as(&agent.key, verbs::ARCHIVE, &ClaimNamed { claim: generated.clone() }, home()) else { panic!("the agent's archive is held for its ask") };
    let (subject, old) = claim_of_key(&generated).expect("a claim's key");
    let new = StateClaimInput { kind: Name::new("memory.claim"), subject, predicate: Name::new("fact.drinks"), value: "mate".into(), holds: Window::ALWAYS, source: Source::ToolOutput, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin: b"stated/replacement/0002".to_vec() };
    let proposed = vault.owner_frame(SUPERSEDE_CLAIM, ActInput { place: Some(home()), args: postcard::to_allocvec(&SupersedeClaimInput { old, claim: new }).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(proposed, &SUPERSEDE_CLAIM);
    assert!(waits_on_a_proposed_replacement(&mut vault, &generated), "a replacement waits as proposed; the claim stands");
    let ended = ended_after_confirms(&mut vault, &receipt);
    assert_eq!((ended.end, ended.word), (ReceiptEnd::Refused, Some(words::NOT_ARCHIVABLE)), "the body reads the replacement when it runs");
    let marks = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == KIND_ARCHIVE_MARK).count();
    vault.reopen();
    assert_eq!(marks, 0, "nothing was archived");
    assert!(page(&mut vault, false).iter().any(|row| row.claim == generated), "the claim is still shown");
}

/// The refusal is the pending fence's and no other: a replacement of the claim at `key` is stored as proposed, and the
/// claim itself is still believed and approved (so every other fence of the archive stands as before).
fn waits_on_a_proposed_replacement(vault: &mut Vault, key: &RowKey) -> bool {
    let (_, old) = claim_of_key(key).expect("a claim's key");
    let rows = vault.stored_rows();
    vault.reopen();
    let claims: Vec<(RowKey, ClaimBody)> = rows.into_iter().filter(|(k, _)| k.table == TABLE_CLAIM).filter_map(|(k, row)| row.read::<ClaimBody>().map(|claim| (k, claim))).collect();
    let proposed = claims.iter().any(|(_, claim)| claim.supersedes == Some(old) && claim.approval == ApprovalState::Proposed);
    let standing = claims.iter().any(|(k, claim)| k == key && claim.belief == BeliefState::Believed && claim.approval == ApprovalState::Approved);
    proposed && standing
}

/// Sentence 6 (line 6 of the reading), its second case: a claim at one project whose source stands at a SIBLING
/// project. The Owner is given the strength row; a member of the first project only, who does not reach the sibling,
/// is shown neither the claim (Memory gives a claim to the readers of its sources) nor its strength row, and counts
/// none. The core stops this case at the claim; the pack's own check of every source stands behind it.
#[test]
fn a_member_who_does_not_reach_the_place_of_a_claims_source_is_given_neither_the_claim_nor_its_strength_row() {
    let mut vault = vault();
    let (garden, kitchen) = (vault.start_project("garden", world()), vault.start_project("kitchen", world()));
    let ana = entity(&mut vault, "ana", home());
    let new = PutRecordInput { kind: Name::new("memory.record"), text: "Ana ordered tea.".into(), fields: Default::default(), source: Source::UserStated, level: level::PRIVATE, written_from: Vec::new(), origin: b"inner".to_vec() };
    let inner: RowKey = core_verb(&mut vault, PUT_RECORD, &new, kitchen);
    let tea = claim(&mut vault, ana, "tea", Source::UserStated, &[inner], "tea", garden);
    vault.tick_after(HOUR);
    let owners: StrengthPage = vault.owner(verbs::STRENGTH_PAGE, &StrengthPageAsked { after: None, limit: 0, offered_to_archive: false }, garden);
    assert_eq!(owners.rows.into_iter().map(|row| row.claim).collect::<Vec<_>>(), vec![tea.clone()], "the Owner is given the row");
    let bea = vault.let_in("Bea", Some(garden));
    let answer = vault.call_as(&bea.key, verbs::COHORTS, &CohortsAsked { subject: RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec()) }, garden);
    let found: CohortsFound = decode(&done(answer, &verbs::COHORTS).0);
    assert!(found.cohorts.iter().all(|c| !c.claims.contains(&tea)), "she is not shown the claim: {found:?}");
    let answer = vault.call_as(&bea.key, verbs::STRENGTH_PAGE, &StrengthPageAsked { after: None, limit: 0, offered_to_archive: false }, garden);
    let hers: StrengthPage = decode(&done(answer, &verbs::STRENGTH_PAGE).0);
    assert!(hers.rows.is_empty(), "{hers:?}");
    let answer = vault.call_as(&bea.key, verbs::HEALTH, &(), garden);
    let health: Health = decode(&done(answer, &verbs::HEALTH).0);
    assert_eq!(health.strength_rows, 0, "{health:?}");
}

/// A pack of the test's own, `fixture`, whose claims of its own kind may be replaced twice: a fact is stated, two
/// replacements labelled a tool's output wait as proposed (Memory's `supersede_own_claim`), and a person accepts each
/// (Memory's `accept_claim`). So one claim has two live replacements, written by Memory's own moves.
mod fixture {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::checkin::classes;
    use core_pack_api::rows::memory::{ClaimId, EntityId, NewClaim, Source, Stake, TABLE_CLAIM, WriteContext, claim_key};
    use core_pack_api::rows::scope::{Window, level};
    use core_pack_api::rows::store::{Batch, KindDecl, Shape, View};
    use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};

    pub const PACK: Name = Name::new("fixture");
    pub const FACT: Name = Name::new("fixture.fact");
    const FORM: Name = Name::new("fixture.form");
    const ROWS: Name = Name::new("fixture.rows");
    pub const STATE: Name = Name::new("fixture.fact.state");
    pub const REPLACE: Name = Name::new("fixture.fact.replace");
    pub const ACCEPT: Name = Name::new("fixture.fact.accept");

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(FACT, TABLE_CLAIM, Shape::Claim)];
        d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
        d.verbs = [STATE, REPLACE, ACCEPT].into_iter().map(|name| VerbDecl::write(name, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS])).collect();
        d
    }

    pub struct Body(pub Declaration);

    fn fact(cx: &ActContext, about: Id, value: &str, source: Source, origin: &str) -> NewClaim {
        NewClaim { subject: EntityId(about), predicate: Name::new("fact.drinks"), value: value.into(), holds: Window::ALWAYS, place: cx.place, source, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() }
    }

    fn done<T: serde::Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
        Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
    }

    impl CompiledBody for Body {
        fn pin(&self) -> Pin {
            self.0.pin()
        }
        fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
            let decl = self.0.verbs.iter().find(|v| &v.name == name).ok_or_else(|| Refusal::new(Name::new("fixture.no_such_verb"), "no such verb"))?;
            let args = read_input(decl, &cx.place, input)?.args;
            let kind = &self.0.kinds[0];
            let writer = WriteContext { writer: core.memory().writer().expect("a proved writer"), at: cx.at };
            let unreadable = |_| Refusal::new(Name::new("fixture.unreadable"), "the input");
            if name == &STATE {
                let about: Id = postcard::from_bytes(&args).map_err(unreadable)?;
                let (ClaimId(id), batch) = core.memory().state_claim(view, kind, &writer, fact(cx, about, "tea", Source::UserStated, "first"))?;
                done(&id, batch)
            } else if name == &REPLACE {
                let (about, old, value): (Id, Id, String) = postcard::from_bytes(&args).map_err(unreadable)?;
                let origin = format!("replacement/{value}");
                let (ClaimId(id), batch) = core.supersede_own_claim(view, kind, &writer, &claim_key(EntityId(about), ClaimId(old)), fact(cx, about, &value, Source::ToolOutput, &origin))?;
                done(&id, batch)
            } else {
                let (about, id): (Id, Id) = postcard::from_bytes(&args).map_err(unreadable)?;
                done(&(), core.memory().accept_claim(view, kind, &writer, EntityId(about), ClaimId(id))?)
            }
        }
        fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
            Err(Refusal::new(Name::new("fixture.no_such_hook"), format!("{hook}")))
        }
    }
}

/// Sentence 5's marker (line 11 of the reading), with two live replacements written by Memory's own moves: the job
/// finds the marker due and writes none (Memory takes a claim labelled Inferred from no writer of the class the Gate
/// proves for a pack's own job: need CORE-WRITES-PACK-ROWS) and tells it as owed; the Owner's manual upkeep opens it,
/// written from both members, and the marker page shows it with its members.
#[test]
fn two_live_replacements_of_one_claim_make_the_job_tell_a_marker_owed_and_the_owners_upkeep_open_it_over_both() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(fixture::declaration(), fixture::Body(fixture::declaration())));
    vault.install(&declaration());
    vault.install(&fixture::declaration());
    let ana = entity(&mut vault, "ana", home());
    let first: Id = vault.owner(fixture::STATE, &ana.0, home());
    let one: Id = vault.owner(fixture::REPLACE, &(ana.0, first, "mate".to_string()), home());
    let two: Id = vault.owner(fixture::REPLACE, &(ana.0, first, "water".to_string()), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, one), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, two), home());
    let report = vault.tick_after(HOUR);
    assert_eq!(firings(&report.receipts).len(), 1, "{:?}", report.refused);
    let health: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!((health.markers_owed, health.open_markers, health.upkeep_refused), (1, 0, 0), "the job tells the marker owed: {health:?}");
    let run: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    assert_eq!(run.markers_opened, 1, "the Owner's upkeep opens it: {run:?}");
    let subject = RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec());
    let markers: ConflictPage = vault.owner(verbs::CONFLICT_PAGE, &ConflictPageAsked { subject, after: None, limit: 0 }, home());
    let mut members = vec![core_pack_api::rows::memory::claim_key(ana, core_pack_api::rows::memory::ClaimId(one)), core_pack_api::rows::memory::claim_key(ana, core_pack_api::rows::memory::ClaimId(two))];
    members.sort();
    assert_eq!(markers.markers.iter().map(|m| m.members.clone()).collect::<Vec<_>>(), vec![members], "one marker over both members");
    let again: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    assert_eq!(again.markers_opened, 0, "no second marker over the same members");
}

/// PORT line 23 of the reading (old `settle/preference_pair.rs` lines 88 to 94, FIX 3079): a marker is open only
/// while two of its members still stand (believed, not refused, still holding). Once a member is replaced, the
/// page answers no marker and the count holds none open; the marker row itself stays as it was.
#[test]
fn a_marker_one_of_whose_two_members_is_replaced_is_no_longer_open_on_the_page_or_in_the_count() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(fixture::declaration(), fixture::Body(fixture::declaration())));
    vault.install(&declaration());
    vault.install(&fixture::declaration());
    let ana = entity(&mut vault, "ana", home());
    let first: Id = vault.owner(fixture::STATE, &ana.0, home());
    let one: Id = vault.owner(fixture::REPLACE, &(ana.0, first, "mate".to_string()), home());
    let two: Id = vault.owner(fixture::REPLACE, &(ana.0, first, "water".to_string()), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, one), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, two), home());
    let run: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    assert_eq!(run.markers_opened, 1, "{run:?}");
    let subject = RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec());
    let page = |vault: &mut Vault| -> ConflictPage { vault.owner(verbs::CONFLICT_PAGE, &ConflictPageAsked { subject: subject.clone(), after: None, limit: 0 }, home()) };
    assert_eq!(page(&mut vault).markers.len(), 1);
    let three: Id = vault.owner(fixture::REPLACE, &(ana.0, one, "tea".to_string()), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, three), home());
    let replaced = vault.stored_rows().into_iter().find(|(k, _)| *k == core_pack_api::rows::memory::claim_key(ana, core_pack_api::rows::memory::ClaimId(one))).and_then(|(_, row)| row.read::<ClaimBody>()).expect("stored");
    assert_eq!(replaced.belief, BeliefState::Replaced, "the member no longer stands");
    vault.reopen();
    assert!(page(&mut vault).markers.is_empty(), "a marker with one standing member is not open");
    let health: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!(health.open_markers, 0, "{health:?}");
}
