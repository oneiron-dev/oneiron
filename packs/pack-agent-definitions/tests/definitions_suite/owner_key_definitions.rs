//! Only keeping an enabled definition on across a model widening uses the save opening.

use crate::calls::{fields, get, home, id, request, vault};
use core_gate::types::{CallAnswer, Receipt};
use core_grant::{Holder, Reach};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::rows::scope::Place;
use pack_agent_definitions::definition_forms::{Patch, SaveInput};
use pack_agent_definitions::forms::{
    Definition, DefinitionListed, ForkArgs, ListArgs, SaveArgs, Saved, SkillRef, SwitchArgs,
    Switched,
};
use pack_agent_definitions::{body, declaration, receipt_words, verbs, version_key};
use proofs_host::openings::{Openings, opening_of, plain};
use proofs_host::{LetIn, Vault, decode, done};
use serde::Serialize;

fn next(v: &mut Vault) -> (SaveArgs, Saved) {
    let fields = Definition {
        name: "Index cards".into(),
        instructions: "Sort by title".into(),
        models: vec!["alpha".into()],
        ..Definition::default()
    };
    let first: Saved = v.owner(verbs::SAVE, &request(None, &fields), home());
    assert!(first.on);
    (request(Some(first.made), fields), first)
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
        .ordinary(&[powers::READ], home())
        .role(roles::MEMBER)
        .reads(verbs::SAVE, wider, saved(false))
        .open(saved(true))
        .hold();
    let (mut v, editor, base) = (proved.vault, proved.person, proved.base);
    let key = opening_of(&verbs::SAVE);

    // The models of an erased version are not known, so the save after it counts as a wider one.
    let erased = |v: &mut Vault| {
        let (args, first) = next(v);
        v.erase(&version_key(&first.made), home());
        let answer = v.call_signed(&editor.key, verbs::SAVE, &args, home());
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
            let _: Switched = v.owner(verbs::SET_OFF, &SwitchArgs { definition }, home());
        }
        let answer = v.call_signed(&editor.key, verbs::SAVE, &args, home());
        let (output, receipt) = done(answer, &verbs::SAVE);
        assert_eq!(decode::<Saved>(&output).on, !off);
        assert_eq!(receipt.under, [base.0]);
    }

    // Opening a wider revision does not enable a new proposal.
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

        let (copy, receipt) = made(&mut v, &agent, verbs::FORK, &copy_of(definition));
        assert!(copy.on && copy.made.definition != definition);
        assert_eq!(receipt.word, Some(receipt_words::FORKED));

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
        let whole = fields(None, args.fields);
        for new in [whole, wider] {
            let (new, receipt) = made(&mut v, &agent, verbs::SAVE, &new);
            assert_eq!(
                (new.on, receipt.word),
                (false, Some(receipt_words::PROPOSED))
            );
        }
    }

    // A holder can settle a single requested act without opening future saves.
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
    let before = get(&mut v, None, definition, None);
    let forks = copies(&mut v).len();
    let fork = v.call_signed(&reader.key, verbs::FORK, &copy_of(definition), home());
    assert!(matches!(fork, CallAnswer::Held { .. }), "{fork:?}");
    assert_eq!(copies(&mut v).len(), forks);
    v.settled(fork).expect("a holder settled the fork");
    let copied = copies(&mut v);
    assert_eq!(copied.len(), forks + 1);
    assert!(copied.iter().all(|copy| copy.on));

    let revision = v.call_signed(&reader.key, verbs::SAVE, &args, home());
    assert!(matches!(revision, CallAnswer::Held { .. }), "{revision:?}");
    assert_eq!(get(&mut v, None, definition, None), before);
    v.settled(revision).expect("a holder settled the revision");
    let after = get(&mut v, None, definition, None);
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

fn made(v: &mut Vault, who: &LetIn, verb: Name, args: &impl Serialize) -> (Saved, Receipt) {
    let answer = v.call_signed(&who.key, verb.clone(), args, home());
    let (output, receipt) = done(answer, &verb);
    (decode(&output), receipt)
}

fn copies(v: &mut Vault) -> Vec<DefinitionListed> {
    let named = ListArgs {
        words: Some(COPY.into()),
        with_retired: false,
    };
    v.owner(verbs::LIST, &named, home())
}

#[test]
fn further_version_widening_tools_without_enable_lands_off() {
    use pack_agent_definitions::powers::ENABLE;
    let mut v = vault();
    v.never_ask_for_reversible_work();
    let key = opening_of(&verbs::SAVE);
    let changes: [fn(&mut Definition); 5] = [
        |d| d.bound.verbs.push(verbs::GET),
        |d| d.connectors.push("camera".into()),
        |d| {
            d.skills.push(SkillRef {
                name: "birds.count".into(),
                min_version: None,
            })
        },
        |d| d.seat = Some(Name::new("custom")),
        |d| d.bound.places.push(Place::whole_world(id("other"))),
    ];
    let plain = Definition {
        name: "Plain helper".into(),
        instructions: "Be concise".into(),
        ..Definition::default()
    };
    for (caller, enable) in [
        (v.agent("Indexer"), false),
        (v.let_in("Member", None), false),
        (v.let_in("Enabler", None), true),
    ] {
        let holder = Holder::person(caller.person);
        let mut powers = vec![verbs::SAVE, powers::READ];
        if enable {
            powers.push(ENABLE);
        }
        let base = v.grant(holder, Some(roles::MEMBER), &powers, Reach::Vault);
        if !enable {
            // The opening for models is independent of the power to widen a tool set.
            v.grant(holder, None, std::slice::from_ref(&key), Reach::Vault);
        }
        let mut revision = |first: &Definition, next: &Definition, wider: bool| {
            let (initial, receipt) = made(&mut v, &caller, verbs::SAVE, &request(None, first));
            assert_eq!(
                (initial.on, receipt.word),
                (true, Some(receipt_words::SAVED))
            );
            let args = request(Some(initial.made), next);
            let (saved, receipt) = made(&mut v, &caller, verbs::SAVE, &args);
            let on = !wider || enable;
            let word = if on {
                receipt_words::SAVED
            } else {
                receipt_words::PROPOSED
            };
            assert_eq!((saved.on, receipt.word), (on, Some(word)), "{next:?}");
            assert_eq!(receipt.under, [base.0]);
            // Connectors, skills and seats need enablement without widening the bound.
            assert_eq!(saved.widened, first.bound != next.bound);
            let seen = get(&mut v, None, initial.made.definition, None);
            assert_eq!((seen.on, seen.fields), (on, next.clone()));
        };
        let mut revised = plain.clone();
        revised.instructions.push_str(" and clear");
        revision(&plain, &revised, false);
        let mut limited = plain.clone();
        limited.bound.propose_only = true;
        revision(&limited, &plain, true);
        let mut all = plain.clone();
        for widen in changes {
            let mut one = plain.clone();
            widen(&mut one);
            revision(&plain, &one, true);
            widen(&mut all);
        }
        revision(&plain, &all, true);
    }
}
