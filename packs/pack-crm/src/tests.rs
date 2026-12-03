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
    assert_eq!(decl.hears, vec![Name::new("savedquery.change")]);
}

/// The classes, the undos and the guards, said truly; and sentence 9 of the gate as far as a declaration says it:
/// no verb of the pack moves money, no key and no sealed format of the pack holds a secret, the one guarded
/// effect is the send by a person, and the one risky key is the Owner's standing admission.
#[test]
fn a_send_is_an_outbound_send_that_is_never_taken_back_the_jobs_ask_nobody_and_only_the_admission_is_risky() {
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
    // The pack's own jobs: reversible work, no guarded effect, not one-way, so they fire with no ask; what leaves
    // is asked by the sending pack's own verb.
    for job in [verbs::STEP_DUE, verbs::ENROL_SCAN, verbs::MEMBER_WAKE] {
        let (class, undo) = write(&job);
        assert!(class == classes::REVERSIBLE_WORK && undo != Undo::OneWay && !guarded(&job), "{job}");
        assert!(decl.jobs.iter().any(|declared| declared.name == job) && decl.grant_asked.powers.contains(&job));
    }
    // A stop and a stage are not taken back; no role's preset holds a send, a launch or a job's power.
    for verb in [verbs::MEMBER_SUPPRESS, verbs::STAGE_ADVANCE, verbs::STAGE_ATTEST, verbs::CAMPAIGN_ARCHIVE] {
        assert_eq!(write(&verb).1, Undo::OneWay, "{verb}");
    }
    let preset: Vec<&Name> = decl.words.role_presets.iter().flat_map(|preset| preset.powers.iter()).collect();
    for verb in [verbs::STEP_SEND, verbs::CAMPAIGN_LAUNCH, verbs::STEP_DUE, verbs::ENROL_SCAN, verbs::MEMBER_WAKE, verbs::ENROL] {
        assert!(!preset.contains(&&verb), "{verb} is in no role's preset");
    }
    // Sentence 9: no request leaves by this pack, no port, no sealed format; one risky key, the admission.
    assert!(decl.requests.shapes.is_empty() && decl.ports_offered.is_empty() && decl.ports_filled.is_empty() && decl.sealed_formats.is_empty());
    let risky: Vec<&Name> = decl.keys.iter().filter(|key| core_pack_api::decls::setting::is_import_settles_key(key)).map(|key| &key.name).collect();
    assert_eq!(risky, vec![&keys::IMPORT_SETTLES]);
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
