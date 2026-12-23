//! The declaration on its own, and the body's pure conversions. The ported rules carry their own properties in
//! their modules (`PORTED.md`); the pack in a real vault is under `tests/`.

use crate::forms::{ChannelArg, MemberStateSeen, MemberStored};
use crate::member_fold::{MemberHead, MemberState, fold_member_heads};
use crate::{body, declaration, effects, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{Access, CompiledBody, Declaration, NameTable, NameTables, Undo};
use proptest::prelude::*;

/// The names the core owns that the pack uses: Check-in's classes and Grant's read power.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ,
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and
/// every name it uses is its own or the core's, but the seven verbs of other packs its body calls.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_it_uses_resolves() {
    let decl = declaration();
    core_pack::validate(&decl).expect("the crm pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    let mut unresolved: Vec<String> = decl.unresolved(&TheCore).into_iter().map(|used| used.name.as_str().to_owned()).collect();
    unresolved.sort();
    assert_eq!(unresolved, ["compliance.judge", "mail.account.list", "mail.draft.put", "mail.draft.read", "mail.message.send", "savedquery.changes"], "the only names of other packs are the verbs the body calls from inside its acts");
    assert_eq!(decl.hears, vec![Name::new("savedquery.change"), Name::new("mail.outgoing")]);
}

/// The classes, the undos and the guards, said truly; and sentence 9 of the gate as far as a declaration says it:
/// no verb of the pack moves money, no key and no sealed format of the pack holds a secret, the one guarded
/// effect is the send by a person, and no key of the pack admits what its own job states.
#[test]
fn a_send_is_an_outbound_send_that_is_never_taken_back_the_jobs_ask_nobody_and_no_key_admits_the_jobs_own_word() {
    let decl = declaration();
    let of = |verb: &Name| decl.verbs.iter().find(|declared| &declared.name == verb).expect("declared").clone();
    let write = |verb: &Name| match of(verb).access {
        Access::Write { class, undo } => (class, undo),
        _ => panic!("{verb} is a write"),
    };
    let guarded = |verb: &Name| of(verb).effects.iter().any(|effect| decl.effects.iter().any(|declared| &declared.name == effect && declared.guarded));
    assert_eq!(write(&verbs::STEP_SEND), (classes::OUTBOUND_SEND, Undo::OneWay));
    assert!(guarded(&verbs::STEP_SEND) && of(&verbs::STEP_SEND).reads_recipients && of(&verbs::STEP_SEND).effects.contains(&effects::SENT_OUTSIDE));
    assert_eq!(write(&verbs::CAMPAIGN_LAUNCH).0, classes::OUTBOUND_SEND, "from the launch on the campaign's steps send");
    // The pack's own jobs: reversible work, no guarded effect, not one-way, so they fire with no ask. The firing
    // of an entry reaches the pack's own rows and no other effect: it hands nothing to a sender.
    assert_eq!(of(&verbs::STEP_DUE).effects, vec![effects::ROWS]);
    assert!(decl.effects.iter().all(|effect| effect.name == effects::ROWS || effect.name == effects::SENT_OUTSIDE), "{:?}", decl.effects);
    for job in [verbs::STEP_DUE, verbs::ENROL_SCAN, verbs::MEMBER_WAKE] {
        let (class, undo) = write(&job);
        assert!(class == classes::REVERSIBLE_WORK && undo != Undo::OneWay && !guarded(&job), "{job}");
        assert!(decl.jobs.iter().any(|declared| declared.name == job) && decl.grant_asked.powers.contains(&job));
    }
    // A stop and a stage are not taken back; no role's preset holds a send, a launch or a job's power.
    for verb in [verbs::MEMBER_SUPPRESS, verbs::STAGE_ADVANCE, verbs::STAGE_ATTEST, verbs::CAMPAIGN_ARCHIVE] {
        assert_eq!(write(&verb).1, Undo::OneWay, "{verb}");
    }
    // An enrol by hand names no undo: an exit would take back more than an enrol of a paused member did.
    assert_eq!(write(&verbs::MEMBER_ENROLL).1, Undo::Unstated);
    // A review names no undo: a put of the same words keeps it, so no put takes a review back.
    assert_eq!(write(&verbs::PROGRAM_REVIEW).1, Undo::Unstated);
    // A review of copy is a verb of its own, and a put of a program carries no word about a review.
    assert_eq!(write(&verbs::PROGRAM_REVIEW).0, classes::REVERSIBLE_WORK);
    // An Admin holds every verb a person calls but the send (the core gives no verb that reaches a guarded effect
    // by a role: a Grant names it); a Member holds no launch, no review and no send; no role's preset holds a
    // job's power.
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    let preset_of = |role: &Name| decl.words.role_presets.iter().find(|preset| &preset.role == role).expect("the role has a preset").powers.clone();
    let (admin, member) = (preset_of(&ADMIN), preset_of(&MEMBER));
    assert!(!admin.contains(&verbs::STEP_SEND) && guarded(&verbs::STEP_SEND));
    for verb in decl.verbs.iter().filter(|verb| ![verbs::STEP_SEND, verbs::STEP_DUE, verbs::ENROL_SCAN, verbs::MEMBER_WAKE, verbs::ENROL].contains(&verb.name)) {
        assert!(admin.contains(&verb.name), "an Admin holds {}", verb.name);
    }
    for verb in [verbs::STEP_SEND, verbs::CAMPAIGN_LAUNCH, verbs::PROGRAM_REVIEW, verbs::CAMPAIGN_ARCHIVE] {
        assert!(!member.contains(&verb), "a Member holds no {verb}");
    }
    for verb in [verbs::STEP_DUE, verbs::ENROL_SCAN, verbs::MEMBER_WAKE, verbs::ENROL] {
        assert!(!admin.contains(&verb) && !member.contains(&verb), "{verb} is in no role's preset");
    }
    // Sentence 9: no request leaves by this pack, no port, no sealed format.
    assert!(decl.requests.shapes.is_empty() && decl.ports_offered.is_empty() && decl.ports_filled.is_empty() && decl.sealed_formats.is_empty());
    assert!(!decl.keys.iter().any(core_pack_api::decls::setting::is_import_settles_key), "no key of the pack admits a claim of its own job");
    assert!(decl.keys.iter().any(|key| key.name == keys::COPY_REVIEW));
    // The words: a receipt word is no error word, and every claim kind is a Claim of Memory's.
    assert!(words::RECEIPT_WORDS.iter().all(|word| !words::ERROR_WORDS.contains(word)));
    assert!(kinds::CLAIMS.iter().all(|kind| decl.kinds.iter().any(|declared| &declared.name == kind && declared.shape == core_pack_api::rows::store::Shape::Claim)));
}

const TEST: Purpose = Purpose::new("crm.test");

fn a_state() -> impl Strategy<Value = MemberStateSeen> {
    prop_oneof![
        Just(MemberStateSeen::Enrolled),
        Just(MemberStateSeen::Exited),
        Just(MemberStateSeen::Suppressed),
        (proptest::option::of(0u64..9), any::<bool>()).prop_map(|(until, new_trigger)| MemberStateSeen::Paused { until, new_trigger }),
    ]
}

proptest! {
    /// CRM-I3 on the stored form: of the heads of one membership, in any order of arrival, the fold reads the
    /// most restrictive state in the old code's order (suppressed over paused over enrolled over exited), and
    /// the stored state survives the way into the fold's value and back.
    #[test]
    fn the_heads_of_one_membership_fold_to_the_most_restrictive_state_whatever_their_order(states in proptest::collection::vec(a_state(), 1..6), turn in 0usize..6) {
        let campaign = Id::of(TEST, &[b"campaign"]);
        let stored: Vec<MemberStored> = states.iter().enumerate().map(|(n, state)| MemberStored { campaign, enrollment: Id::of(TEST, &[b"entry", &[n as u8]]), state: *state, channels: vec![ChannelArg { channel: "email".into(), basis_evidence: campaign, sender: campaign }], derivation: None, since: n as u64 }).collect();
        for head in &stored {
            prop_assert_eq!(crate::body_for_tests::seen(crate::body_for_tests::value_of(head).state), head.state);
        }
        let mut heads: Vec<MemberHead<u8>> = stored.iter().enumerate().map(|(n, head)| MemberHead { key: Id::of(TEST, &[b"head", &[n as u8]]), value: crate::body_for_tests::value_of(head), isolation: 0, since: head.since }).collect();
        let len = heads.len();
        heads.rotate_left(turn % len);
        let folded = fold_member_heads(heads).expect("under the ceiling").expect("one head at least");
        let strictest = stored.iter().map(|head| crate::body_for_tests::value_of(head).state.fold_rank()).max().expect("one head at least");
        prop_assert_eq!(folded.value.state.fold_rank(), strictest);
        prop_assert_eq!(folded.value.state == MemberState::Suppressed, states.contains(&MemberStateSeen::Suppressed));
    }
}

/// A step's review stands on over a put only for the same words under the same subject, byte for byte.
#[test]
fn a_review_stands_on_only_while_the_words_and_the_subject_are_what_was_read() {
    use crate::step_rules::copy_unchanged;
    let subject = Some("The heron survey".to_string());
    assert!(copy_unchanged("A first note.", &subject, "A first note.", &subject));
    assert!(!copy_unchanged("A first note.", &subject, "A first note. ", &subject), "one more space is another copy");
    assert!(!copy_unchanged("A first note.", &subject, "A first note.", &Some("Another subject".to_string())));
    assert!(!copy_unchanged("A first note.", &subject, "A first note.", &None));
}

/// The looks at a send that has not ended: the old held send's waits (30 seconds, doubling, 15 minutes at most). With
/// no number set they go on and no count fails the send; a number the Owner sets ends them.
#[test]
fn the_looks_at_a_send_that_has_not_ended_wait_longer_each_time_up_to_a_cap_and_end_after_a_bound() {
    use crate::body::for_tests::look_again_after;
    use crate::declaration::defaults::{LOOK_AGAIN_CAP_SECS, LOOK_AGAIN_FIRST_SECS};
    assert_eq!(
        [0, 1, 2, 3, 4, 5, 6].map(|looks| look_again_after(looks, None)),
        [
            Some(30),
            Some(60),
            Some(120),
            Some(240),
            Some(480),
            Some(900),
            Some(900)
        ]
    );
    assert_eq!(
        look_again_after(u32::MAX, None),
        Some(LOOK_AGAIN_CAP_SECS),
        "with none set no look is the last"
    );
    let most = Some(192);
    assert_eq!(
        (
            look_again_after(0, most),
            look_again_after(191, most),
            look_again_after(192, most),
            look_again_after(u32::MAX, most)
        ),
        (
            Some(LOOK_AGAIN_FIRST_SECS),
            Some(LOOK_AGAIN_CAP_SECS),
            None,
            None
        )
    );
    // After the last look a set number allows, a send whose row has not ended FAILS.
    use crate::body::for_tests::{Look, after_look};
    use crate::forms::EntryState;
    use crate::forms::leans::OutgoingState;
    assert_eq!(
        after_look(OutgoingState::Sending, u32::MAX, None),
        Look::Again(LOOK_AGAIN_CAP_SECS)
    );
    assert_eq!(
        after_look(OutgoingState::Drafted, 191, most),
        Look::Again(LOOK_AGAIN_CAP_SECS)
    );
    assert_eq!(
        after_look(OutgoingState::Drafted, 192, most),
        Look::Ends(EntryState::Failed)
    );
    assert_eq!(
        after_look(OutgoingState::Sending, 192, most),
        Look::Ends(EntryState::Failed)
    );
    assert_eq!(
        after_look(OutgoingState::Sent, 192, most),
        Look::Ends(EntryState::Sent)
    );
    assert_eq!(
        after_look(OutgoingState::NotConfirmed, 0, most),
        Look::Ends(EntryState::NotConfirmed)
    );
}

/// The way out of a one-to-one mail is written in the language of the receiver's LATEST observed place (the first
/// token among equal moments; the weight plays no part, as in the old `select_jurisdiction`), and in English where
/// no place is known or the place has no language of its own.
#[test]
fn the_way_out_line_is_in_the_language_of_the_receivers_latest_observed_place_whatever_its_weight() {
    use crate::opt_out_line::{EmailOptOut, OptOutLanguage, one_to_one_opt_out};
    let line = |places: &[(&'static str, u64)]| one_to_one_opt_out(places.iter().copied());
    assert_eq!(line(&[]), EmailOptOut::BodyLine(OptOutLanguage::English));
    assert_eq!(line(&[("UK", 5)]), EmailOptOut::BodyLine(OptOutLanguage::English));
    assert_eq!(line(&[("EU/DE", 5)]), EmailOptOut::BodyLine(OptOutLanguage::German));
    // Seen in JP at weight 700, later in EU/DE at weight 300: the later observation, German.
    assert_eq!(line(&[("JP", 1), ("EU/DE", 9)]), EmailOptOut::BodyLine(OptOutLanguage::German), "the latest observation");
    assert_eq!(line(&[("EU/FR", 2), ("EU/DE", 2)]), EmailOptOut::BodyLine(OptOutLanguage::German), "the first token among equal moments");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.3.0 202c08a08c6dc0a4bf45054140ef4853f769c1e872a181ad144c2f86782b351c");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
