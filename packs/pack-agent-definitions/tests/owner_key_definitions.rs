//! Only keeping an enabled definition on across a model widening uses the save opening.

use core_grant::{Holder, Reach};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{owner_open_key, powers, roles};
use core_pack_api::rows::scope::Place;
use pack_agent_definitions::forms::{Definition, SaveArgs, Saved, SwitchArgs, Switched};
use pack_agent_definitions::{body, declaration, receipt_words, verbs, version_key, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{Vault, decode, done, refused, setting_key_power};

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
        args.fields.bound.verbs.push(verbs::GET);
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

    // An agent proposes a new definition, which stays off, and saves no new version, the opening in hand.
    let agent = v.agent("Indexer");
    v.grant(
        Holder::person(agent.person),
        Some(roles::MEMBER),
        &[verbs::SAVE, powers::READ, key],
        Reach::Vault,
    );
    let (mut args, _) = next(&mut v);
    let version = v.call_signed(&agent.key, verbs::SAVE, &args, place());
    assert_eq!(refused(version).word, words::AGENT_CREATES_ONLY);
    (args.definition, args.after) = (None, None);
    let answer = v.call_signed(&agent.key, verbs::SAVE, &args, place());
    let (output, receipt) = done(answer, &verbs::SAVE);
    assert!(!decode::<Saved>(&output).on);
    assert_eq!(receipt.word, Some(receipt_words::PROPOSED));
}
