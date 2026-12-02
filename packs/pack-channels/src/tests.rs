//! The pack's own tests, run alone: the declaration and the pure parts. The pack in a real vault is `tests/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the core owns that the pack uses: Check-in's classes.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            // `identity.select` is the power of the one verb of another pack a send calls (NAMES[channel-identity]).
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ || name == &identity::SELECT,
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own or the core's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the channels pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ERROR_WORDS {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// The promises of the declaration that other packs and the Owner lean on: the send is a send and says truthfully
/// that it is one-way; nothing of a send that waits in a row of the pack is declared (no cancel, no release, no
/// undo window of the pack's own: undo send is the core's one window); the look-up is armed for one delivery and
/// held by the pack's own Grant alone; every operation of the port answers inside the vault; no key is risky.
#[test]
fn the_send_is_declared_one_way_and_no_waiting_send_is_declared_and_the_look_up_is_the_packs_own() {
    use core_pack_api::decls::schedule::When;
    use core_pack_api::{Access, Reach, Undo};
    let decl = declaration();
    let verb = |name: &Name| decl.verbs.iter().find(|verb| &verb.name == name).expect("a declared verb").clone();
    assert_eq!(verb(&verbs::SEND).access, Access::Write { class: classes::OUTBOUND_SEND, undo: Undo::OneWay });
    let declared = |name: &str| decl.verbs.iter().any(|verb| verb.name.as_str() == name) || decl.jobs.iter().any(|job| job.name.as_str() == name) || decl.keys.iter().any(|key| key.name.as_str() == name);
    for gone in ["channels.cancel", "channels.release", "channels.undo_window", "channels.settle"] {
        assert!(!declared(gone), "{gone} is not declared: nothing waits in a row of the pack to be released, and the entry only the core calls is not built");
    }
    assert_eq!(decl.jobs.len(), 1, "one job: the look-up of one send");
    assert!(decl.jobs.iter().any(|declared| declared.name == verbs::LOOK_UP && declared.when == When::PerArming), "the look-up is armed for one delivery");
    assert!(decl.grant_asked.powers.contains(&verbs::LOOK_UP), "the look-up runs under the pack's own Grant");
    assert!(decl.words.role_presets.iter().all(|preset| !preset.powers.contains(&verbs::LOOK_UP)), "no role holds the look-up");
    let platform = &decl.ports_offered[0];
    assert_eq!(platform.operations.iter().map(|operation| operation.name.clone()).collect::<Vec<_>>(), vec![port::DESCRIBE, port::ENCODE, port::DECODE, port::SENDER_CHECK, port::PULL_PLAN, port::LOOKUP]);
    assert!(platform.operations.iter().all(|operation| operation.reach == Reach::Inside), "the platform pack owns its wire");
    assert!(decl.requests.shapes.is_empty(), "the pack shapes no outside request of its own");
    assert_eq!(decl.keys.iter().map(|key| (key.name.clone(), key.default.as_int())).collect::<Vec<_>>(), vec![(keys::LOOKUP_AFTER_MS, Some(60_000))]);
}

mod properties {
    use crate::body::read::{fields_of, thread_of};
    use crate::forms::{AfterSend, Described, Repeat, Thread, WordCarried};
    use crate::vocabulary;
    use core_pack_api::base::register::Name;
    use proptest::prelude::*;

    fn described(words: &[String]) -> Described {
        let carried = |word: &String| WordCarried { word: word.clone(), platform_call: String::new(), interrupts: true, after: AfterSend::FireAndForget, repeat: Repeat::IdempotentEmulated, carries_text: true, about_a_message: false, creates_a_message: true, terms: None };
        Described { platform: Name::new("platform-a"), pushes: false, words: words.iter().map(carried).collect() }
    }

    proptest! {
        /// A word is carried exactly when the platform lists it; a word it does not list is answered with every
        /// word it offers, in the platform's own order, and nothing is dropped in silence.
        #[test]
        fn a_word_is_carried_only_when_the_platform_lists_it_and_else_every_offered_word_is_named(words in proptest::collection::vec("[a-z_]{1,12}", 0..6), word in "[a-z_]{1,12}") {
            match vocabulary::carried(&described(&words), &word) {
                Ok(carried) => prop_assert!(words.contains(&word) && carried.word == word),
                Err(offered) => {
                    prop_assert!(!words.contains(&word));
                    prop_assert_eq!(offered, words.iter().map(String::as_str).collect::<Vec<_>>());
                }
            }
        }

        /// A thread reads back from its record's fields as it was bound, whatever its conversation's id and its
        /// address hold; a record with a field missing is no thread.
        #[test]
        fn a_thread_reads_back_from_its_records_fields_as_it_was_bound(outside in "\\PC{1,40}", contacts in proptest::collection::vec("[a-z0-9@.]{1,20}", 0..4), dropped in 0usize..3) {
            let thread = Thread { platform: Name::new("platform-a"), outside, contacts };
            let fields = fields_of(&thread);
            prop_assert_eq!(thread_of(&fields), Some(thread));
            let mut short = fields.clone();
            let gone = short.keys().nth(dropped).cloned().expect("three fields");
            short.remove(&gone);
            prop_assert_eq!(thread_of(&short), None);
        }
    }
}
