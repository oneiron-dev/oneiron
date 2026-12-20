//! Only keeping an enabled definition on across a model widening uses the save opening.
use core_gate::commit::read_receipt;
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::{grant, machine::NAME_AGENT};
use core_gate::{Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, Holder, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{
    owner_open_key, owner_open_setting_basis, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::scope::Place;
use core_vault::log::log_place;
use pack_agent_definitions::forms::{
    Definition, DefinitionSeen, GetArgs, SaveArgs, Saved, SwitchArgs, Switched,
};
use pack_agent_definitions::{body, declaration, keys, receipt_words, verbs, version_key, words};
use proofs_host::{Build, LetIn, Vault, calling_pack, decode, done, refused, setting_key_power};

const KEY: Name = Name::new("agentdef.owner_open.save");

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("agentdef.save_test"), &[b"workshop"]))
}

fn installed() -> Vault {
    let d = declaration();
    assert_eq!(owner_open_key(verbs::SAVE.as_str()), Some(KEY));
    assert_eq!(d.keys.len(), 3);
    for key in [keys::DEFAULT_SEAT, keys::SKILL_LIMITS] {
        assert!(d.keys.iter().any(|k| k.name == key));
    }
    let expected = KeyDecl::new(
        KEY,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky();
    assert!(d.keys.contains(&expected));
    let power = setting_key_power(&KEY).unwrap();
    assert!(
        d.words
            .role_presets
            .iter()
            .all(|role| !role.powers.contains(&power))
    );
    let (caller, relay) = calling_pack::calling(verbs::SAVE);
    let mut v = Vault::open(
        Build::default()
            .with_pack(d.clone(), body())
            .with_pack(caller.clone(), relay),
    );
    v.install(&d);
    v.install(&caller);
    // The relay must see the prior model list, or even an unchanged list counts as wider.
    v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[powers::READ],
        Reach::Vault,
    );
    v.never_ask_for_reversible_work();
    v
}

fn give(v: &mut Vault, person: LetIn, role: Option<Name>, powers: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(person.person),
        role,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn create() -> SaveArgs {
    SaveArgs {
        definition: None,
        after: None,
        fields: Definition {
            name: "Index cards".into(),
            instructions: "Sort by title".into(),
            models: vec!["alpha".into()],
            ..Definition::default()
        },
    }
}

#[derive(Clone, Copy, Debug)]
enum Edit {
    Wider,
    Erased,
    Off,
    Same,
    BoundOnly,
}

// Start each edit at a fresh, enabled definition. After erasure even the same list counts as wider.
fn revision(v: &mut Vault, edit: Edit) -> SaveArgs {
    let mut args = create();
    let first: Saved = v.owner(verbs::SAVE, &args, place());
    assert!(first.on);
    let definition = first.made.definition;
    args.definition = Some(definition);
    args.after = Some(first.made.version);
    args.fields.instructions = "Sort by date".into();
    if let Edit::Off = edit {
        let off: Switched = v.owner(verbs::SET_OFF, &SwitchArgs { definition }, place());
        assert!(!off.on);
    }
    match edit {
        Edit::Wider | Edit::Off => args.fields.models.push("beta".into()),
        Edit::Erased => {
            v.erase(&version_key(&first.made), place());
        }
        Edit::BoundOnly => args.fields.bound.verbs.push(verbs::GET),
        Edit::Same => {}
    }
    args
}

fn check_version(v: &mut Vault, args: &SaveArgs, bytes: &[u8], actor: Id, on: bool, widened: bool) {
    let saved: Saved = decode(bytes);
    assert_eq!(
        (saved.on, saved.widened, saved.tightened),
        (on, widened, false)
    );
    assert_eq!(saved.made.version, args.after.unwrap_or_default() + 1);
    if let Some(id) = args.definition {
        assert_eq!(saved.made.definition, id);
    }
    let get = GetArgs {
        definition: saved.made.definition,
        version: None,
    };
    let seen: DefinitionSeen = v.owner(verbs::GET, &get, place());
    assert_eq!((seen.made, seen.version_id), (saved.made, saved.version_id));
    assert_eq!(seen.newest, saved.made.version);
    assert_eq!(seen.fields, args.fields);
    assert_eq!((seen.saved_by, seen.on, seen.retired), (actor, on, false));
}

fn save(v: &mut Vault, who: Option<LetIn>, edit: Edit, on: bool, under: &[Id]) -> Receipt {
    let args = revision(v, edit);
    let (actor, answer) = match who {
        None => (
            v.owner_person(),
            v.owner_answer(verbs::SAVE, &args, place()),
        ),
        Some(user) => (
            user.person,
            v.call_signed(&user.key, verbs::SAVE, &args, place()),
        ),
    };
    let (bytes, receipt) = done(answer, &verbs::SAVE);
    check_version(v, &args, &bytes, actor.0, on, !matches!(edit, Edit::Same));
    assert_eq!(receipt.actor, Holder::person(actor));
    assert_eq!(receipt.for_whom, receipt.actor);
    assert_eq!(receipt.verb, verbs::SAVE);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!(receipt.word, Some(receipt_words::SAVED));
    assert_eq!(receipt.under, under, "{edit:?}");
    receipt
}

fn opened(v: &mut Vault, editor: LetIn, ordinary: Id, opening: Id) -> Vec<Receipt> {
    let used = &[ordinary, opening][..];
    let unused = &[ordinary][..];
    let mut receipts = Vec::new();
    for (edit, on, basis) in [
        (Edit::Wider, true, used),
        (Edit::Erased, true, used),
        (Edit::Off, false, unused),
        (Edit::Same, true, unused),
        (Edit::BoundOnly, true, unused),
    ] {
        receipts.push(save(v, Some(editor), edit, on, basis));
    }
    let args = revision(v, Edit::Off);
    let switch = SwitchArgs {
        definition: args.definition.unwrap(),
    };
    let denial = refused(v.call_as(&editor.key, verbs::SET_ON, &switch, place()));
    assert!(
        denial
            .why
            .contains(pack_agent_definitions::powers::ENABLE.as_str())
    );
    receipts
}

fn nested(v: &mut Vault, editor: LetIn, opening: Id) {
    for (edit, on) in [(Edit::Wider, false), (Edit::Same, true)] {
        let args = revision(v, edit);
        let answer = v.call_signed(&editor.key, calling_pack::CALL, &args, place());
        let (bytes, outer) = done(answer, &calling_pack::CALL);
        assert!(!outer.under.contains(&opening));
        let inner: calling_pack::Called = decode(&bytes);
        assert_eq!(inner.verb, verbs::SAVE);
        assert_eq!(inner.refused, None);
        check_version(
            v,
            &args,
            &inner.done.unwrap(),
            editor.person.0,
            on,
            matches!(edit, Edit::Wider),
        );
    }
}

fn agent_creates_only(v: &mut Vault) {
    let agent = v.let_in_agent("Indexer", Some(place()));
    let machine = v.host().gate().machine();
    let named = v.owner_answer(
        NAME_AGENT,
        &(agent.person, machine, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(named, &NAME_AGENT);
    let grant = give(v, agent, None, &[setting_key_power(&KEY).unwrap()]);
    let args = create();
    let (bytes, receipt) = done(
        v.call_signed(&agent.key, verbs::SAVE, &args, place()),
        &verbs::SAVE,
    );
    assert_eq!(receipt.word, Some(receipt_words::PROPOSED));
    assert!(!receipt.under.contains(&grant.0));
    check_version(v, &args, &bytes, agent.person.0, false, false);
    let edit = revision(v, Edit::Wider);
    let refusal = refused(v.call_signed(&agent.key, verbs::SAVE, &edit, place()));
    assert_eq!(refusal.word, words::AGENT_CREATES_ONLY);
}

#[test]
fn owner_key_definitions() {
    let mut v = installed();
    let (_, initial) = done(
        v.owner_answer(verbs::SAVE, &create(), place()),
        &verbs::SAVE,
    );
    assert_eq!(initial.under.len(), 1);
    save(&mut v, None, Edit::Wider, true, &initial.under);

    let editor = v.let_in("Editor", None);
    let ordinary = give(
        &mut v,
        editor,
        Some(roles::MEMBER),
        &[verbs::SAVE, powers::READ, calling_pack::CALL],
    )
    .0;
    let closed = save(&mut v, Some(editor), Edit::Wider, false, &[ordinary]);
    for (edit, on) in [
        (Edit::Erased, false),
        (Edit::Off, false),
        (Edit::Same, true),
        (Edit::BoundOnly, true),
    ] {
        save(&mut v, Some(editor), edit, on, &[ordinary]);
    }

    // An opening for another verb and a grant passed on by a non-Owner both leave save closed.
    let sibling = owner_open_key("vault.receipts").unwrap();
    give(
        &mut v,
        editor,
        None,
        &[setting_key_power(&sibling).unwrap()],
    );
    save(&mut v, Some(editor), Edit::Wider, false, &[ordinary]);
    let key = setting_key_power(&KEY).unwrap();
    let giver = v.let_in("Reviewer", None);
    give(
        &mut v,
        giver,
        Some(roles::MEMBER),
        &[powers::GIVE, key.clone()],
    );
    let pass = Give::new(
        Holder::person(editor.person),
        None,
        [key.clone()].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let answer = v.call_signed(&giver.key, grant::GIVE, &pass, log_place());
    let (_, given) = done(answer, &grant::GIVE);
    assert_eq!(given.actor, Holder::person(giver.person));
    save(&mut v, Some(editor), Edit::Wider, false, &[ordinary]);

    let grant = give(&mut v, editor, None, &[key]);
    let mut receipts = opened(&mut v, editor, ordinary, grant.0);
    nested(&mut v, editor, grant.0);
    let taken = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant }, log_place());
    v.done_or_confirmed(taken, &grant::TAKE_BACK);
    save(&mut v, Some(editor), Edit::Wider, false, &[ordinary]);

    let loosen = v.set(None, KEY, Value::Bool(true));
    // The Gate can apply the Owner's own signed change directly or require confirmation.
    if let core_gate::CallAnswer::Done { output, receipt } = &loosen {
        assert_eq!(receipt.actor, initial.actor);
        assert!(decode::<setting::Change>(output).signed);
    }
    v.done_or_confirmed(loosen, &setting::SET);
    receipts.extend(opened(
        &mut v,
        editor,
        ordinary,
        owner_open_setting_basis(&KEY),
    ));
    let tighten = v.set(None, KEY, Value::Bool(false));
    v.done_or_confirmed(tighten, &setting::SET);
    save(&mut v, Some(editor), Edit::Wider, false, &[ordinary]);
    agent_creates_only(&mut v);

    v.close();
    let view = v.machine.closed_store().snapshot();
    assert!(closed.proved.is_some());
    for expected in receipts {
        let stored = read_receipt(&view, &expected.id).unwrap();
        assert_eq!(stored.call, expected.call);
        assert_eq!(stored.actor, Holder::person(editor.person));
        assert_eq!(stored.for_whom, stored.actor);
        assert_eq!(stored.proved, closed.proved);
        assert_eq!(stored.verb, verbs::SAVE);
        assert_eq!(stored.under, expected.under);
        assert_eq!(stored.word, Some(receipt_words::SAVED));
    }
}
