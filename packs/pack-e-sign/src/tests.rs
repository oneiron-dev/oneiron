//! The declaration, checked alone: it validates beside the core's own, and its pin does not move.
use crate::*;
use core_pack::{CORE, put_together, validate};
use crate::event_chain::{ENDING_EVENTS_KEPT_FREE, EVENTS_AT_MOST, append_admitted, check_event_chain, forked, next_event_row};
use crate::request_forms::{EsignAuditActor, EsignEvent, EsignEventRow, Refused, canonical_reference};
use crate::seal_port::{ActiveContent, SealDegrade, SealDegradeReason, SealProfile, SealVerdict, Sealed, Verdict};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::{Declaration, Version};
use proptest::prelude::*;

#[test]
fn the_declaration_validates_and_every_name_it_uses_resolves() {
    let d = declaration();
    validate(&d).expect("the declaration validates");
    // The core's own declaration carries Memory's kinds: an event is a record of Memory's and names its side rows.
    let mut core = Declaration::new(CORE, Version::new(0, 0, 1));
    core.kinds = core_memory::kinds();
    put_together(&core, &[d.clone()]).expect("it joins the core's own declaration");
    // The pin, written down: a change of the declaration (a verb, a kind, a word, a shipped file) moves it, and
    // whoever makes that change writes the new value here and says the change in the notes.
    assert_eq!(
        d.pin().hash.short(),
        "cba59004e8e6",
        "the declaration changed: its pin is no longer the one written down",
    );
}

#[test]
fn the_rules_that_come_with_the_pack_are_shipped_by_their_hash_bytes_unchanged() {
    let d = declaration();
    let file = d.files.iter().find(|file| file.path == "rules_seed_v1.json").expect("the rules are a declared file");
    assert_eq!(file.hash, core_pack_api::ContentHash::of(RULES_SEED));
    // The hash of the shipped rules, written down: a changed byte of the file is a new version of the rules.
    assert_eq!(core_pack_api::base::hex::encode(&file.hash.0), "6528da7c7bc19ea11cca1702844415bdef3accce22a30f55cfab88f6f29e0914");
}

#[test]
fn every_verb_a_job_a_work_or_a_role_names_is_declared_and_no_refusal_word_is_also_a_receipt_word() {
    let d = declaration();
    let verbs: Vec<_> = d.verbs.iter().map(|verb| verb.name.clone()).collect();
    for name in d.jobs.iter().map(|job| &job.name).chain(d.work.iter().map(|work| &work.name)).chain(d.words.role_presets.iter().flat_map(|preset| &preset.powers)) {
        assert!(verbs.contains(name), "{name} is a declared verb");
    }
    assert!(d.words.receipt_words.iter().all(|word| !d.words.error_words.contains(word)));
    // The Grant the pack asks for itself names the seal work and the expiry, and not the send.
    assert!(d.grant_asked.powers.contains(&verbs::SEAL_STEP) && d.grant_asked.powers.contains(&verbs::EXPIRE));
    assert!(!d.grant_asked.powers.contains(&verbs::SEND));
}

const TEST: Purpose = Purpose::new("esign.unit_test");

fn report(verdict: SealVerdict, achieved: Option<SealProfile>) -> Verdict {
    Verdict { verdict, reasons: Vec::new(), achieved, self_verify_ok: verdict == SealVerdict::Passed, report: Vec::new(), active_content: ActiveContent::default() }
}

fn sealed_at(requested: SealProfile, achieved: SealProfile, degraded: Vec<SealDegrade>) -> Sealed {
    Sealed { bytes: Vec::new(), requested, achieved, degraded, self_verify: report(SealVerdict::Passed, Some(achieved)) }
}

#[test]
fn a_seal_is_admitted_only_when_the_verifiers_word_agrees_with_the_sealers_field_by_field() {
    use SealProfile::{BaselineB as B, BaselineLt as LT, BaselineT as T};
    let fell = |achieved| vec![SealDegrade { requested: LT, achieved, reason: SealDegradeReason::TimestampUnavailable }];
    let passed = |achieved| report(SealVerdict::Passed, Some(achieved));
    assert!(coherent(&sealed_at(B, B, Vec::new()), &passed(B), B));
    assert!(coherent(&sealed_at(LT, T, fell(T)), &passed(T), LT), "a seal may fall short of its level when it says why");
    assert!(!coherent(&sealed_at(LT, T, Vec::new()), &passed(T), LT), "a shortfall with no reason");
    assert!(!coherent(&sealed_at(LT, T, fell(B)), &passed(T), LT), "a shortfall that names another level");
    assert!(!coherent(&sealed_at(LT, LT, fell(LT)), &passed(LT), LT), "a reason with no shortfall");
    assert!(!coherent(&sealed_at(B, T, Vec::new()), &passed(T), B), "a seal never passes its level");
    assert!(!coherent(&sealed_at(T, T, Vec::new()), &passed(T), B), "another level than the one asked");
    assert!(!coherent(&sealed_at(B, B, Vec::new()), &passed(T), B), "the verifier read another level");
    assert!(!coherent(&sealed_at(B, B, Vec::new()), &report(SealVerdict::Indeterminate, Some(B)), B));
    assert!(!coherent(&sealed_at(B, B, Vec::new()), &report(SealVerdict::Failed, None), B));
}

fn leap(year: u64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// A chain of `len` events as the body writes it: each row names the hash of the row before.
fn chain(len: usize) -> Vec<EsignEventRow> {
    let mut rows = Vec::new();
    for n in 0..len {
        let actor = EsignAuditActor { actor: Id::of(TEST, &[b"actor"]).to_hex(), ip: None, user_agent: None };
        let row = next_event_row(&rows, EsignEvent::Viewed { recipient: format!("recipient {n}") }, actor, 100 + n as u64, event_hash);
        rows.push(row.expect("a later event follows"));
    }
    rows
}

proptest! {
    #[test]
    fn the_day_of_a_moment_is_its_civil_day(days in 0u64..200_000, second in 0u64..86_400) {
        // The slow way: years, then months, counted from 1 January 1970.
        let (mut year, mut left) = (1970u64, days);
        while left >= if leap(year) { 366 } else { 365 } {
            left -= if leap(year) { 366 } else { 365 };
            year += 1;
        }
        let lengths = [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let mut month = 0;
        while left >= lengths[month] {
            left -= lengths[month];
            month += 1;
        }
        let slow = format!("{:04}-{:02}-{:02}", year, month + 1, left + 1);
        prop_assert_eq!(day_text(days * 86_400 + second), slow);
    }

    #[test]
    fn a_chain_with_one_changed_event_no_longer_checks_or_no_longer_has_its_head(len in 2usize..10, at in 0usize..10, later in 1u64..50) {
        let rows = chain(len);
        prop_assert!(check_event_chain(&rows, event_hash).is_ok());
        let head = event_hash(rows.last().expect("a chain"));
        let at = at % len;
        for change in 0..3 {
            let mut changed = rows.clone();
            match change {
                0 => changed[at].event = EsignEvent::Viewed { recipient: "someone else".to_string() },
                1 => changed[at].at += later,
                _ => changed[at].actor.actor.push('0'),
            }
            let still_a_chain = check_event_chain(&changed, event_hash).is_ok();
            // A change before the last row breaks the link after it; a change of the last row moves the head the
            // request's own row names.
            prop_assert!(!still_a_chain || (at == len - 1 && event_hash(changed.last().expect("a chain")) != head));
        }
        // A row taken out of the middle, and the rows in another order, are refused.
        let mut shorter = rows.clone();
        shorter.remove(at.min(len - 2));
        prop_assert_eq!(check_event_chain(&shorter, event_hash), Err(Refused("broken document hash chain")));
        let mut swapped = rows.clone();
        swapped.swap(0, len - 1);
        prop_assert!(check_event_chain(&swapped, event_hash).is_err());
    }

    #[test]
    fn a_reference_is_the_hex_of_a_stored_id_and_nothing_near_it(seed in any::<[u8; 8]>(), at in 0usize..66) {
        let reference = Id::of(TEST, &[&seed]).to_hex();
        prop_assert!(canonical_reference(&reference).is_ok());
        let mut upper = reference.clone().into_bytes();
        upper[at] = if upper[at].is_ascii_digit() { b'g' } else { upper[at].to_ascii_uppercase() };
        prop_assert!(canonical_reference(&String::from_utf8(upper).expect("ascii")).is_err());
        prop_assert!(canonical_reference(&reference[..65]).is_err());
        let longer = reference.clone() + "0";
        prop_assert!(canonical_reference(&longer).is_err());
    }
}

/// One request and one answer of the port's `seal`, as bytes: a filler's builder compares its own copy of the forms
/// with these, byte for byte (the same bytes stand in the pack's notes).
#[test]
fn the_ports_seal_request_and_answer_have_these_bytes() {
    use crate::request_forms::{FieldGeometry, FieldMeta};
    use crate::seal_port::{SealAnswer, SealField, SealRequest, SealValue};
    let request = SealRequest {
        operation: Id::from_stored(&[1; 33]).expect("a stored id"),
        profile: SealProfile::BaselineT,
        original: b"%PDF".to_vec(),
        fields: vec![SealField { id: "f".to_string(), geometry: FieldGeometry { page: 1, x_percent: 10.0, y_percent: 20.0, width_percent: 30.0, height_percent: 5.0 }, meta: FieldMeta::Text { max_bytes: 64 }, value: SealValue::Text("abc".to_string()) }],
        evidence_lines: vec!["0 100 drafted".to_string()],
        chain_head: [7; 32],
    };
    let answer = SealAnswer::Sealed(Sealed { bytes: b"%PDF+".to_vec(), requested: SealProfile::BaselineT, achieved: SealProfile::BaselineB, degraded: vec![SealDegrade { requested: SealProfile::BaselineT, achieved: SealProfile::BaselineB, reason: SealDegradeReason::TimestampUnavailable }], self_verify: report(SealVerdict::Passed, Some(SealProfile::BaselineB)) });
    let hex = |bytes: Vec<u8>| core_pack_api::base::hex::encode(&bytes);
    assert_eq!(hex(postcard::to_allocvec(&request).expect("plain data")), GOLDEN_SEAL_REQUEST);
    assert_eq!(hex(postcard::to_allocvec(&answer).expect("plain data")), GOLDEN_SEAL_ANSWER);
}

const GOLDEN_SEAL_REQUEST: &str = "2101010101010101010101010101010101010101010101010101010101010101010101042550444601016601000000000000244000000000000034400000000000003e40000000000000144005400003616263010d302031303020647261667465640707070707070707070707070707070707070707070707070707070707070707";
const GOLDEN_SEAL_ANSWER: &str = "0005255044462b0100010100000000010001000000";

#[test]
fn every_event_the_body_writes_has_a_declared_receipt_word_and_none_is_an_error_word() {
    for word in ["drafted", "frozen", "viewed", "access_verified", "field_saved", "reviewed", "signed", "declined", "voided", "expired", "extended", "completed", "rejected", "reseal_requested", "seal_failed"] {
        let name = receipts::of(word).unwrap_or_else(|| panic!("{word} is a declared receipt word"));
        assert!(declaration().words.receipt_words.contains(&name) && !words::ALL.contains(&name));
    }
    // No reminder is written by this build: its word is not declared.
    assert_eq!(receipts::of("reminded"), None);
    assert_eq!(receipts::ALL.len(), 15);
}

/// The old ledger's rule (`ledger.rs`, "event clock moved backwards"): an event earlier than the last one is refused
/// before a row is made, so no later read meets a chain that runs back in time.
#[test]
fn an_event_earlier_than_the_last_one_is_refused_before_a_row_is_made() {
    let rows = chain(3);
    let actor = rows[0].actor.clone();
    let early = next_event_row(&rows, EsignEvent::Frozen, actor.clone(), rows[2].at - 1, event_hash);
    assert_eq!(early, Err(Refused("event clock moved backwards")));
    let at_the_same_moment = next_event_row(&rows, EsignEvent::Frozen, actor, rows[2].at, event_hash).expect("the same second follows");
    assert_eq!(at_the_same_moment.sequence, 3);
}

/// The chain's ceiling is met at the append and never at a read: an ordinary event is refused while places are
/// still free for the events that end a request, and a chain of any length that was written still checks.
#[test]
fn the_ceiling_of_a_chain_refuses_the_append_and_keeps_places_free_for_the_events_that_end_a_request() {
    let last_ordinary = EVENTS_AT_MOST - ENDING_EVENTS_KEPT_FREE;
    assert_eq!(append_admitted(last_ordinary - 1, false), Ok(()));
    assert_eq!(append_admitted(last_ordinary, false), Err(Refused("too many document events")));
    assert_eq!(append_admitted(last_ordinary, true), Ok(()), "a void, a decline, an expiry and the seal still land");
    assert_eq!(append_admitted(EVENTS_AT_MOST - 1, true), Ok(()));
    assert_eq!(append_admitted(EVENTS_AT_MOST, true), Err(Refused("too many document events")));
    // A read has no ceiling: a chain longer than the ceiling (written before it, or on another machine) checks.
    let cheap = |row: &EsignEventRow| { let mut hash = [0; 32]; hash[..8].copy_from_slice(&(row.sequence + 1).to_be_bytes()); hash };
    let actor = EsignAuditActor { actor: String::new(), ip: None, user_agent: None };
    let long: Vec<EsignEventRow> = (0..EVENTS_AT_MOST as u64 + 2).map(|sequence| {
        let mut previous = [0; 32];
        previous[..8].copy_from_slice(&sequence.to_be_bytes());
        EsignEventRow { sequence, previous_sha256: if sequence == 0 { [0; 32] } else { previous }, event: EsignEvent::Frozen, actor: actor.clone(), at: 1 }
    }).collect();
    assert_eq!(check_event_chain(&long, cheap), Ok(()));
}

/// Two events that name the same event before them are a fork; one chain is none.
#[test]
fn two_events_that_name_the_same_event_before_them_are_a_fork() {
    let mut rows = chain(4);
    assert!(!forked(&rows));
    let mut other = rows[3].clone();
    other.event = EsignEvent::Frozen;
    rows.push(other);
    assert!(forked(&rows));
}

/// The version a review names is the version the shipped rules name themselves.
#[test]
fn the_disclosure_version_is_the_shipped_rules_own_id_and_version() {
    let rules: serde_json::Value = serde_json::from_slice(RULES_SEED).expect("the shipped rules are JSON");
    assert_eq!(rules["pack_version"].as_u64(), Some(u64::from(RULES_SEED_VERSION)));
    assert_eq!(rules["pack_id"].as_str(), Some(crate::rule_pack::RULE_PACK_ID));
    assert_eq!(disclosure_version(), "esign.rules/1");
}

/// The undo of a verb is said truly: an edit of a draft names no verb that takes the edit back, a send is one-way,
/// and a discard is the delete it asks.
#[test]
fn the_undo_each_verb_declares_is_true() {
    use core_pack_api::{Access, Undo};
    let d = declaration();
    let undo = |verb: &core_pack_api::base::register::Name| d.verbs.iter().find(|declared| &declared.name == verb).and_then(|declared| match &declared.access {
        Access::Write { undo, .. } => Some(undo.clone()),
        Access::Read => None,
    });
    assert_eq!(undo(&verbs::DRAFT), Some(Undo::ByVerb { verb: verbs::DRAFT_DISCARD }));
    assert_eq!(undo(&verbs::FIELDS_PLACE), Some(Undo::Unstated));
    assert_eq!(undo(&verbs::RECIPIENTS_SET), Some(Undo::Unstated));
    assert_eq!(undo(&verbs::SEND), Some(Undo::OneWay));
    assert_eq!(undo(&verbs::DRAFT_DISCARD), Some(Undo::OneWay));
    assert_eq!(undo(&verbs::EXPIRE), Some(Undo::Unstated));
}

/// The expiry's job is tried again after a failed try, with no person (the brief's policy for the job).
#[test]
fn the_expirys_job_is_tried_again_after_a_failed_try() {
    let d = declaration();
    let plain = core_pack_api::decls::schedule::JobDecl::new(verbs::EXPIRE, core_pack_api::decls::schedule::When::PerArming).at_its_subject().under_power(verbs::EXPIRE);
    assert_eq!(d.jobs, [plain.clone().may_be_taken_again()]);
    assert_ne!(d.jobs, [plain], "a job that is not taken again would leave a deadline unserved after one failed firing");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 cba59004e8e6feae68b8c126803f638110e21dc49f0c0a841437459342a86b20",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
