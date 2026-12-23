//! Only keeping an enabled definition on across a model widening uses the save opening.

use core_gate::types::CallAnswer;
use core_grant::{Holder, Reach};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{owner_open_key, powers, roles};
use core_pack_api::rows::scope::Place;
use pack_agent_definitions::definition_forms::{Patch, SaveInput};
use pack_agent_definitions::forms::{
    Definition, DefinitionListed, DefinitionSeen, ForkArgs, GetArgs, ListArgs, SaveArgs, Saved,
    SwitchArgs, Switched,
};
use pack_agent_definitions::{body, declaration, receipt_words, verbs, version_key};
use proofs_host::openings::{Openings, plain};
use proofs_host::{LetIn, Vault, decode, done, setting_key_power};
use serde::Serialize;

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("agentdef.save_test"), &[b"workshop"]))
}

/// A stored, enabled definition, and the arguments of its next save.
fn next(v: &mut Vault) -> (SaveArgs, Saved) {
    let mut args = SaveArgs {
        definition: None,
        after: None,
        fields: Definition {
            name: "Index cards".into(),
            instructions: "Sort by title".into(),
            models: vec!["alpha".into()],
            ..Definition::default()
        },
    };
    let first: Saved = v.owner(verbs::SAVE, &args, place());
    assert!(first.on);
    args.definition = Some(first.made.definition);
    args.after = Some(first.made.version);
    (args, first)
}

fn wider(v: &mut Vault, _: u32) -> ActInput {
    let mut args = next(v).0;
    args.fields.models.push("beta".into());
    plain(&args)
}

fn saved(on: bool) -> impl Fn(&mut Vault, &ActInput, &[u8]) {
    move |_, _, output| {
        let saved: Saved = decode(output);
        assert_eq!((saved.on, saved.widened, saved.made.version), (on, true, 2));
    }
}

#[test]
fn owner_key_definitions() {
    let proved = Openings::of(declaration(), body())
        .ordinary(&[powers::READ], place())
        .role(roles::MEMBER)
        .reads(verbs::SAVE, wider, saved(false))
        .open(saved(true))
        .hold();
    let (mut v, editor, base) = (proved.vault, proved.person, proved.base);
    let key = setting_key_power(&owner_open_key(verbs::SAVE.as_str()).unwrap()).unwrap();

    // The models of an erased version are not known, so the save after it counts as a wider one.
    let erased = |v: &mut Vault| {
        let (args, first) = next(v);
        v.erase(&version_key(&first.made), place());
        let answer = v.call_signed(&editor.key, verbs::SAVE, &args, place());
        let saved: Saved = decode(&done(answer, &verbs::SAVE).0);
        assert!(saved.widened);
        saved.on
    };
    assert!(!erased(&mut v));
    v.grant(
        Holder::person(editor.person),
        None,
        std::slice::from_ref(&key),
        Reach::Vault,
    );
    assert!(erased(&mut v));

    // An ordinary save spends no opening, and no save switches a definition on.
    for off in [false, true] {
        let (mut args, first) = next(&mut v);
        args.fields.instructions.push_str(", revised");
        if off {
            args.fields.models.push("beta".into());
            let definition = first.made.definition;
            let _: Switched = v.owner(verbs::SET_OFF, &SwitchArgs { definition }, place());
        }
        let answer = v.call_signed(&editor.key, verbs::SAVE, &args, place());
        let (output, receipt) = done(answer, &verbs::SAVE);
        assert_eq!(decode::<Saved>(&output).on, !off);
        assert_eq!(receipt.under, [base.0]);
    }

    // The power decides, not who writes: an agent that holds it saves the next version and forks as a person does. What
    // it widens stays on by the opening alone, and a new definition that names more than its author can lend starts off,
    // the opening in hand or not.
    let agent = v.agent("Indexer");
    v.grant(
        Holder::person(agent.person),
        Some(roles::MEMBER),
        &[verbs::SAVE, powers::READ],
        Reach::Vault,
    );
    for opened in [false, true] {
        if opened {
            v.grant(
                Holder::person(agent.person),
                None,
                std::slice::from_ref(&key),
                Reach::Vault,
            );
        }
        let (mut args, first) = next(&mut v);
        let definition = first.made.definition;
        args.fields.instructions.push_str(", then by author");
        let (second, _) = made(&mut v, &agent, verbs::SAVE, &args);
        assert_eq!(
            (second.made.definition, second.made.version),
            (definition, 2)
        );
        assert!(second.on && !second.widened);

        let (copy, word) = made(&mut v, &agent, verbs::FORK, &copy_of(definition));
        assert!(copy.on && copy.made.definition != definition);
        assert_eq!(word, Some(receipt_words::FORKED));

        args.after = Some(2);
        args.fields.models.push("beta".into());
        let (third, _) = made(&mut v, &agent, verbs::SAVE, &args);
        assert_eq!(
            (third.on, third.widened, third.made.version),
            (opened, true, 3)
        );

        let wider = SaveInput::Partial {
            definition: None,
            after: None,
            name: "Index cards, wider".into(),
            template: Patch {
                base: Some(first.made),
                pin: true,
                models: Some(args.fields.models.clone()),
                ..Patch::default()
            },
        };
        let whole = SaveInput::Fields(SaveArgs {
            definition: None,
            after: None,
            fields: args.fields.into(),
        });
        for new in [whole, wider] {
            let (new, word) = made(&mut v, &agent, verbs::SAVE, &new);
            assert_eq!((new.on, word), (false, Some(receipt_words::PROPOSED)));
        }
    }

    // One that may read a definition and not save it is asked for: what is saved stands as it is until a holder says
    // yes, and that yes makes the one call it was asked about. It opens nothing. One such request of his waits at a
    // time, so the fork is settled before the revision is asked for.
    let reader = v.agent("Reader");
    v.grant(
        Holder::person(reader.person),
        None,
        &[powers::READ, verbs::GET],
        Reach::Vault,
    );
    let (mut args, first) = next(&mut v);
    args.fields.models.push("beta".into());
    let definition = first.made.definition;
    let before = newest(&mut v, definition);
    let forks = copies(&mut v).len();
    let fork = v.call_signed(&reader.key, verbs::FORK, &copy_of(definition), place());
    assert!(matches!(fork, CallAnswer::Held { .. }), "{fork:?}");
    assert_eq!(copies(&mut v).len(), forks);
    v.settled(fork).expect("a holder settled the fork");
    let copied = copies(&mut v);
    assert_eq!(copied.len(), forks + 1);
    assert!(copied.iter().all(|copy| copy.on));

    let revision = v.call_signed(&reader.key, verbs::SAVE, &args, place());
    assert!(matches!(revision, CallAnswer::Held { .. }), "{revision:?}");
    assert_eq!(newest(&mut v, definition), before);
    v.settled(revision).expect("a holder settled the revision");
    let after = newest(&mut v, definition);
    assert_eq!((after.made.version, after.on), (2, false));
    assert_eq!(after.fields, args.fields);
}

const COPY: &str = "Index cards, copied";

fn copy_of(definition: Id) -> ForkArgs {
    ForkArgs {
        from: definition,
        version: None,
        name: COPY.into(),
    }
}

/// What a call of `who` that is done makes, and the word its receipt ends in.
fn made<T: Serialize>(v: &mut Vault, who: &LetIn, verb: Name, args: &T) -> (Saved, Option<Name>) {
    let answer = v.call_signed(&who.key, verb.clone(), args, place());
    let (output, receipt) = done(answer, &verb);
    (decode(&output), receipt.word)
}

fn newest(v: &mut Vault, definition: Id) -> DefinitionSeen {
    let newest = GetArgs {
        definition,
        version: None,
    };
    v.owner(verbs::GET, &newest, place())
}

/// The forks this test made.
fn copies(v: &mut Vault) -> Vec<DefinitionListed> {
    let named = ListArgs {
        words: Some(COPY.into()),
        with_retired: false,
    };
    v.owner(verbs::LIST, &named, place())
}

#[test]
fn further_version_widening_tools_without_enable_lands_off() {
    use pack_agent_definitions::forms::{Bound, SkillRef};
    use pack_agent_definitions::powers as agentdef_powers;
    use proofs_host::Build;

    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v.never_ask_for_reversible_work();

    let key = setting_key_power(&owner_open_key(verbs::SAVE.as_str()).unwrap()).unwrap();
    let agent = v.agent("Smuggler");
    let agent_base = v.grant(
        Holder::person(agent.person),
        Some(roles::MEMBER),
        &[verbs::SAVE, powers::READ],
        Reach::Vault,
    );
    // Even holding the model-widening opening does not substitute for `agentdef.enable`.
    v.grant(
        Holder::person(agent.person),
        None,
        std::slice::from_ref(&key),
        Reach::Vault,
    );
    let member = v.let_in("Member", None);
    let member_base = v.grant(
        Holder::person(member.person),
        Some(roles::MEMBER),
        &[verbs::SAVE, powers::READ],
        Reach::Vault,
    );
    v.grant(
        Holder::person(member.person),
        None,
        std::slice::from_ref(&key),
        Reach::Vault,
    );
    let enabler = v.let_in("Enabler", None);
    v.grant(
        Holder::person(enabler.person),
        Some(roles::MEMBER),
        &[verbs::SAVE, powers::READ, agentdef_powers::ENABLE],
        Reach::Vault,
    );

    let plain_def = || Definition {
        name: "Plain helper".into(),
        instructions: "Be concise".into(),
        ..Definition::default()
    };
    let other_place = Place::whole_world(Id::of(Purpose::new("agentdef.save_test"), &[b"other"]));

    for (caller, base_grant) in [(&agent, agent_base), (&member, member_base)] {
        // An ordinary non-widening v2 over an enabled empty definition stays enabled.
        let (v1, word) = made(
            &mut v,
            caller,
            verbs::SAVE,
            &SaveArgs {
                definition: None,
                after: None,
                fields: plain_def(),
            },
        );
        assert_eq!((v1.on, word), (true, Some(receipt_words::SAVED)));
        let mut ordinary = plain_def();
        ordinary.instructions = "Be concise and clear".into();
        let (v2, word) = made(
            &mut v,
            caller,
            verbs::SAVE,
            &SaveArgs {
                definition: Some(v1.made.definition),
                after: Some(1),
                fields: ordinary,
            },
        );
        assert_eq!(
            (v2.on, v2.widened, word),
            (true, false, Some(receipt_words::SAVED))
        );
        assert!(newest(&mut v, v1.made.definition).on);

        // Widening any of verbs, connectors, skills, seat, or places past the act's in v2
        // without `agentdef.enable` MUST land off (`proposed`) and spend no save opening.
        let widenings: [(&str, Box<dyn Fn(&mut Definition)>); 5] = [
            ("verbs", Box::new(|d| d.bound.verbs.push(verbs::GET))),
            (
                "connectors",
                Box::new(|d| d.connectors.push("camera".into())),
            ),
            (
                "skills",
                Box::new(|d| {
                    d.skills.push(SkillRef {
                        name: "birds.count".into(),
                        min_version: None,
                    });
                }),
            ),
            ("seat", Box::new(|d| d.seat = Some(Name::new("custom")))),
            ("places", Box::new(|d| d.bound.places.push(other_place))),
        ];
        for (label, widen) in widenings {
            let (first, word) = made(
                &mut v,
                caller,
                verbs::SAVE,
                &SaveArgs {
                    definition: None,
                    after: None,
                    fields: plain_def(),
                },
            );
            assert_eq!(
                (first.on, word),
                (true, Some(receipt_words::SAVED)),
                "{label}"
            );
            let mut next_fields = plain_def();
            widen(&mut next_fields);
            let args = SaveArgs {
                definition: Some(first.made.definition),
                after: Some(1),
                fields: next_fields,
            };
            let answer = v.call_signed(&caller.key, verbs::SAVE, &args, place());
            let (output, receipt) = done(answer, &verbs::SAVE);
            let saved: Saved = decode(&output);
            assert_eq!(
                (saved.on, receipt.word),
                (false, Some(receipt_words::PROPOSED)),
                "{label}"
            );
            assert_eq!(
                receipt.under,
                [base_grant.0],
                "{label} must not spend opening"
            );
            assert!(!newest(&mut v, first.made.definition).on, "{label}");
        }

        // Clearing `propose_only` in v2 without `agentdef.enable` also lands off (`proposed`).
        let mut restricted = plain_def();
        restricted.bound = Bound {
            propose_only: true,
            ..Bound::default()
        };
        let (first, word) = made(
            &mut v,
            caller,
            verbs::SAVE,
            &SaveArgs {
                definition: None,
                after: None,
                fields: restricted,
            },
        );
        assert_eq!((first.on, word), (true, Some(receipt_words::SAVED)));
        let (second, word) = made(
            &mut v,
            caller,
            verbs::SAVE,
            &SaveArgs {
                definition: Some(first.made.definition),
                after: Some(1),
                fields: plain_def(),
            },
        );
        assert_eq!((second.on, word), (false, Some(receipt_words::PROPOSED)));
        assert!(!newest(&mut v, first.made.definition).on);
    }

    // A caller who DOES hold `agentdef.enable` keeps the definition enabled when widening tools.
    let (first, _) = made(
        &mut v,
        &enabler,
        verbs::SAVE,
        &SaveArgs {
            definition: None,
            after: None,
            fields: plain_def(),
        },
    );
    assert!(first.on);
    let mut wider_tools = plain_def();
    wider_tools.bound.verbs.push(verbs::GET);
    wider_tools.connectors.push("camera".into());
    wider_tools.skills.push(SkillRef {
        name: "birds.count".into(),
        min_version: None,
    });
    wider_tools.seat = Some(Name::new("custom"));
    wider_tools.bound.places.push(other_place);
    let (second, word) = made(
        &mut v,
        &enabler,
        verbs::SAVE,
        &SaveArgs {
            definition: Some(first.made.definition),
            after: Some(1),
            fields: wider_tools,
        },
    );
    assert_eq!((second.on, word), (true, Some(receipt_words::SAVED)));
    assert!(newest(&mut v, first.made.definition).on);
}
