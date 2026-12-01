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
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ,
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

/// The promises of the declaration that other packs and the Owner lean on: the send is a send whose undo is the
/// cancel inside the undo window; the two jobs are armed for one delivery and held by the pack's own Grant alone;
/// every operation of the port answers inside the vault; no key is risky.
#[test]
fn the_send_is_declared_a_send_with_its_cancel_and_the_jobs_are_the_packs_own() {
    use core_pack_api::decls::schedule::When;
    use core_pack_api::{Access, Reach, Undo};
    let decl = declaration();
    let verb = |name: &Name| decl.verbs.iter().find(|verb| &verb.name == name).expect("a declared verb").clone();
    let send = verb(&verbs::SEND);
    assert_eq!(send.access, Access::Write { class: classes::OUTBOUND_SEND, undo: Undo::ByVerbWithin { verb: verbs::CANCEL, window: keys::UNDO_WINDOW } });
    assert!(matches!(verb(&verbs::RELEASE).access, Access::Write { class, undo: Undo::OneWay } if class == classes::OUTBOUND_SEND), "the release of a waiting send is a send");
    for job in [verbs::SETTLE, verbs::RELEASE] {
        assert!(decl.jobs.iter().any(|declared| declared.name == job && declared.when == When::PerArming), "{job} is armed for one delivery");
        assert!(decl.grant_asked.powers.contains(&job), "{job} runs under the pack's own Grant");
        assert!(decl.words.role_presets.iter().all(|preset| !preset.powers.contains(&job)), "no role holds {job}");
    }
    let platform = &decl.ports_offered[0];
    assert_eq!(platform.operations.iter().map(|operation| operation.name.clone()).collect::<Vec<_>>(), vec![port::DESCRIBE, port::ENCODE, port::DECODE, port::SENDER_CHECK, port::PULL_PLAN, port::LOOKUP]);
    assert!(platform.operations.iter().all(|operation| operation.reach == Reach::Inside), "the platform pack owns its wire");
    assert!(decl.requests.shapes.is_empty(), "the pack shapes no outside request of its own");
    assert_eq!(decl.keys.iter().map(|key| (key.name.clone(), key.default.as_int())).collect::<Vec<_>>(), vec![(keys::UNDO_WINDOW, Some(0)), (keys::LOOKUP_AFTER_MS, Some(60_000))]);
}

mod properties {
    use crate::body::read::{fields_of, thread_of};
    use crate::forms::{AfterSend, Described, Repeat, Thread, WordCarried};
    use crate::vocabulary;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use proptest::prelude::*;

    fn described(words: &[String]) -> Described {
        let carried = |word: &String| WordCarried { word: word.clone(), platform_call: String::new(), interrupts: true, after: AfterSend::FireAndForget, repeat: Repeat::IdempotentEmulated, terms: None };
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
        fn a_thread_reads_back_from_its_records_fields_as_it_was_bound(outside in "\\PC{1,40}", from in "\\PC{1,40}", seed in any::<[u8; 8]>(), dropped in 0usize..4) {
            let thread = Thread { platform: Name::new("platform-a"), outside, identity: Id::of(Purpose::new("channels.test"), &[&seed]), from };
            let fields = fields_of(&thread);
            prop_assert_eq!(thread_of(&fields), Some(thread));
            let mut short = fields.clone();
            let gone = short.keys().nth(dropped).cloned().expect("four fields");
            short.remove(&gone);
            prop_assert_eq!(thread_of(&short), None);
        }
    }
}
