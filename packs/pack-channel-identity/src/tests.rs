//! The declaration and the pure parts added by the first build (the ported modules keep their tests beside them).

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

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

#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the identity pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ERRORS.iter().chain(words::RECEIPTS) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// The bytes of the port's answers, as the mailbox provider's names page spells them: `Unknown` is variant 2, then
/// the reference's length and bytes; `Proved::Held` is variant 0, then the login (0: none), then the reference. An
/// answer is read in this exact form: one cut short (a "held" with no reference) reads as nothing.
#[test]
fn the_ports_answers_carry_the_providers_reference_last_and_an_answer_cut_short_before_it_does_not_read() {
    use crate::forms::{Proved, Provisioned};
    let reference = b"mail.example.net/a1".to_vec();
    let framed = |variant: &[u8]| [variant, &[19], reference.as_slice()].concat();
    assert_eq!(postcard::to_allocvec(&Provisioned::Unknown { reference: reference.clone() }).unwrap(), framed(&[2]));
    assert_eq!(postcard::to_allocvec(&Provisioned::Held { login: None, reference: reference.clone() }).unwrap(), framed(&[0, 0]));
    assert_eq!(postcard::to_allocvec(&Proved::Held { login: None, reference: reference.clone() }).unwrap(), framed(&[0, 0]));
    assert_eq!(postcard::from_bytes::<Proved>(&framed(&[0, 0])), Ok(Proved::Held { login: None, reference: reference.clone() }));
    assert_eq!(postcard::to_allocvec(&Provisioned::Unknown { reference: Vec::new() }).unwrap(), [2, 0], "an empty reference is one zero byte, always written");
    assert!(postcard::from_bytes::<Proved>(&[0, 0]).is_err() && postcard::from_bytes::<Provisioned>(&[0, 0]).is_err(), "a held with no reference is cut short");
    assert!(postcard::from_bytes::<Proved>(&[0, 0, 1]).is_err(), "a reference of one byte whose byte is missing is cut short");
    assert!(postcard::from_bytes::<Provisioned>(&[2]).is_err() && postcard::from_bytes::<Provisioned>(&[9]).is_err());
}

/// A provider is asked about a row only when the row holds the address its own key is made from: an account's id
/// is made from its text in any spelling, the id of an address of the vault's own from its holder and the key it
/// was born under, never from its text. Another holder's giving of the same text is another id.
#[test]
fn a_row_is_its_own_only_when_it_holds_the_address_its_key_is_made_from() {
    use crate::address_life::{AddressLife, AddressShape};
    use crate::body::is_its_own_rows;
    use crate::forms::AddressRow;
    use crate::selection::Face;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    let id = |of: &str| Id::of(Purpose::new("tests.identity"), &[of.as_bytes()]);
    let (scout, courier, key) = (id("scout"), id("courier"), id("a request"));
    let row = |shape, address: &str, speaks_for, born_under| AddressRow { platform: Name::new("email"), address: address.into(), face: Face::AgentNamedAddress, speaks_for, facet: None, login: None, provider: None, life: AddressLife::requested(shape, 0), asked_under: None, start_mode: None, reference: Vec::new(), provider_released: false, asked: false, make_opened: false, reads: 0, no_make: false, assignment: None, born_under };
    let account = address_id("email", " scout@EXAMPLE.net ");
    assert!(is_its_own_rows(account, &row(AddressShape::Delegated, "scout@example.net", scout, None)));
    assert!(!is_its_own_rows(account, &row(AddressShape::Delegated, "scout@example.org", scout, None)));
    let own = own_address_id(scout, key);
    assert!(is_its_own_rows(own, &row(AddressShape::OwnAddress, "anything@example.net", scout, Some(key))), "the text is no part of the id");
    assert!(!is_its_own_rows(own, &row(AddressShape::OwnAddress, "anything@example.net", courier, Some(key))), "another holder under the same key is another id");
    assert!(!is_its_own_rows(account, &row(AddressShape::OwnAddress, "scout@example.net", scout, None)), "an address of the vault's own is never keyed by its text");
    assert_ne!(own_address_id(scout, key), own_address_id(courier, key));
    assert_ne!(make_key(own, key), make_key(own_address_id(courier, key), key), "two addresses never share a make's key");
    assert_eq!(derived_local_part(own).len(), 5 + 32, "`mail-` and 32 hex digits");
}

/// The declaration says what is true: a pin names no way back (no verb takes a passport away), a release is
/// one-way with its losses named, the job's verb and the two tellings are reached by no call by hand, and no role
/// is given the read at large or a signal's write but the admin's read.
#[test]
fn the_declaration_names_no_undo_that_undoes_nothing_and_no_role_notes_a_signal() {
    use core_pack_api::decls::grant::roles;
    use core_pack_api::decls::setting::Loss;
    use core_pack_api::{Access, Callers, Undo};
    let decl = declaration();
    let verb = |name: &Name| decl.verbs.iter().find(|verb| &verb.name == name).expect("a declared verb");
    let undo = |name: &Name| match &verb(name).access {
        Access::Write { undo, .. } => undo.clone(),
        Access::Read => panic!("{name} is a write"),
    };
    assert_eq!((undo(&verbs::PIN), undo(&verbs::RELEASE)), (Undo::Unstated, Undo::OneWay));
    assert_eq!(verb(&verbs::RELEASE).losses, [Loss::DataWithNoCopy, Loss::SecretLeaving]);
    for only_the_core in [verbs::SIGNAL, verbs::MAKE_TOLD] {
        assert_eq!(verb(&only_the_core).callers, Callers::CoreOnly, "{only_the_core}");
    }
    for preset in &decl.words.role_presets {
        assert!(!preset.powers.contains(&verbs::SIGNAL) && !preset.powers.contains(&verbs::SETTLE), "{}", preset.role);
        assert_eq!(preset.powers.contains(&verbs::READ), preset.role == roles::ADMIN, "{}: the read at large is the admin's", preset.role);
        assert!(preset.powers.contains(&verbs::READ_OWN), "{}", preset.role);
    }
}

mod properties {


    use crate::rule_rows::{rules_from_value, rules_to_value};
    use crate::selection::{Candidate, Face, Relationship, RuleScope, SelectionRule, compile_rules, select_address};
    use crate::standing::{Marks, SignalCounts, Standing, Warmup, standing_of};
    use crate::{address_id, words};
    use core_pack_api::base::fingerprint::Id;
    use proptest::prelude::*;

    const FACES: [Face; 6] = [Face::OwnerAccount, Face::AgentNamedAddress, Face::SideDomainAddress, Face::HouseIdentity, Face::CompanionIdentity, Face::NamedGroupParticipant];
    const RELATIONSHIPS: [Relationship; 6] = [Relationship::WorkDeal, Relationship::SchedulingLogistics, Relationship::CampaignOutreach, Relationship::TransactionalSystem, Relationship::PersonalFriends, Relationship::GroupSpace];

    fn counts() -> impl Strategy<Value = SignalCounts> {
        (0u64..5_000, 0u64..300, 0u64..40, 0u64..50).prop_map(|(deliveries, bounces, complaints, replies)| SignalCounts { deliveries, bounces, complaints, replies })
    }

    /// How bad a standing is for a sender: a mark reached outranks every stage of the warm-up.
    fn rank(standing: Standing) -> u8 {
        match standing {
            Standing::Degraded => 2,
            Standing::Constrained => 1,
            _ => 0,
        }
    }

    proptest! {
        /// One more bounce or complaint among the same deliveries never makes an address stand better.
        #[test]
        fn a_bounce_or_a_complaint_more_never_improves_the_standing(c in counts(), bounce in any::<bool>()) {
            let worse = if bounce { SignalCounts { bounces: c.bounces + 1, ..c } } else { SignalCounts { complaints: c.complaints + 1, ..c } };
            // A bounce is also a send, so it thins the complaints' rate: the rule holds for the bounce's own mark.
            let (before, after) = (standing_of(c, Marks::DEFAULT, Warmup::DEFAULT), standing_of(worse, Marks::DEFAULT, Warmup::DEFAULT));
            if !bounce || c.complaints == 0 {
                prop_assert!(rank(after) >= rank(before), "{:?} then {:?}", before, after);
            }
        }

        /// The rule rows read back from the Setting's value as they were written, a row that names one address too.
        #[test]
        fn the_rule_rows_read_back_from_the_settings_value(rows in prop::collection::vec((0usize..6, 0usize..6, -5i32..5, any::<bool>(), 0u64..1_000_000, any::<bool>()), 0..12)) {
            let named = ("email".to_owned(), "desk@example.com".to_owned());
            let rules: Vec<SelectionRule<Id>> = rows.iter().enumerate().map(|(n, (relationship, face, priority, enabled, updated_at, pinned))| SelectionRule {
                id: format!("row.{n}"),
                relationship: RELATIONSHIPS[*relationship],
                scope: RuleScope::Vault,
                face: FACES[*face],
                pinned_address: pinned.then(|| address_id(&named.0, &named.1)),
                priority: *priority,
                enabled: *enabled,
                updated_at: *updated_at,
            }).collect();
            let value = rules_to_value(&rules, |_| Some(named.clone()));
            prop_assert_eq!(rules_from_value(&value, address_id).ok(), Some(rules));
        }

        /// FIX 1158: whatever the candidates, a selection by the rule rows gives a live address of the face its
        /// rule names, or `identity.none_fits`; it never falls to another face and never to an address not live.
        #[test]
        fn a_selection_never_falls_to_another_face_or_to_an_address_that_is_not_live(relationship in 0usize..6, candidates in prop::collection::vec((0usize..6, any::<bool>()), 0..8)) {
            let rules = compile_rules::<Id>(&[]).expect("the six default rows");
            let wanted = rules.iter().find(|rule| rule.relationship == RELATIONSHIPS[relationship]).expect("a default row per relationship").face;
            let candidates: Vec<Candidate<Id>> = candidates.iter().enumerate().map(|(n, (face, active))| Candidate { address: address_id("email", &format!("a{n}@example.com")), face: FACES[*face], active: *active }).collect();
            match select_address(&rules, RELATIONSHIPS[relationship], &[], &candidates, None) {
                Ok(selected) => {
                    prop_assert_eq!(selected.face, wanted);
                    prop_assert!(candidates.iter().any(|candidate| candidate.address == selected.address && candidate.active && candidate.face == wanted));
                }
                Err(refusal) => {
                    prop_assert!(refusal.word() == words::NONE_FITS.as_str(), "{}", refusal.word());
                    prop_assert!(!candidates.iter().any(|candidate| candidate.active && candidate.face == wanted), "a live address of the face was there");
                }
            }
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.2.0 a3de23ae1515cf6e9e839bf5dd04273f8c58f878bd0a324652acc50ce4017794");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
