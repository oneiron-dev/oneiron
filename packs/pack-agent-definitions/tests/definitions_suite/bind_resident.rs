use crate::calls::harness;
use crate::calls::{bind, home, id, installed, request, residents, vault};
use core_gate::core_body::part_b::people::{self, InviteArgs, Invited};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use core_pack_api::{BodyForm, Declaration, VerbDecl, Version};
use core_vault::log::log_place;
use pack_agent_definitions::forms::*;
use pack_agent_definitions::{PACK, body, declaration, verbs, version_key, words};
use proofs_host::{Build, Vault, done, models::encode, refused};

fn save(v: &mut Vault, name: &str, before: Option<VersionRef>, at: Place) -> VersionRef {
    let fields = Definition {
        name: name.into(),
        instructions: "Coordinate the work".into(),
        seat: Some(Name::new("loop")),
        ..Definition::default()
    };
    let saved: Saved = v.owner(verbs::SAVE, &request(before, fields), at);
    saved.made
}

fn denied(v: &mut Vault, agent: Id, made: VersionRef, at: Place) -> Name {
    refused(v.owner_answer(verbs::BIND, &bind(agent, made), at)).word
}
#[test]
fn out_of_scope_version_invalid_states_and_non_agent_targets_create_nothing() {
    let check = Name::new("curious.check");
    let mut curious = Declaration::new(Name::new("curious"), Version::new(0, 1, 0));
    curious.body = BodyForm::Compiled;
    let form = Name::new("curious.form");
    curious.verbs = vec![VerbDecl::read(check.clone(), form.clone(), form)];
    let observer = harness::probe(&curious, |call| {
        Ok(harness::answer(
            &call.core.person_is_live_agent(call.args()),
        ))
    });
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(curious, observer);
    let mut v = installed(build);
    let at = v.start_project("Company", id("home"));
    let lead = v.let_in_agent("Lead", Some(at)).person.0;
    let seen: bool = v.owner(check, &lead, at);
    assert!(!seen);

    let first = save(&mut v, "Company", None, at);
    let second = save(&mut v, "Company, again", Some(first), at);
    let other = Place::whole_world(id("another world"));
    let elsewhere = save(&mut v, "Elsewhere", None, other);
    let (off, retired) = (
        save(&mut v, "Off", None, at),
        save(&mut v, "Retired", None, at),
    );
    for (verb, made) in [(verbs::SET_OFF, off), (verbs::RETIRE, retired)] {
        let definition = made.definition;
        let _: Switched = v.owner(verb, &SwitchArgs { definition }, at);
    }
    // The second version is erased; its row is let go of with the pack switched off.
    let switch = |v: &mut Vault, verb: Name| {
        done(v.owner_answer(verb.clone(), &PACK, log_place()), &verb);
    };
    switch(&mut v, core_pack::verbs::SWITCH_OFF);
    v.erase(&version_key(&second), at);
    switch(&mut v, core_pack::verbs::SWITCH_ON);
    let version = |version| VersionRef { version, ..first };
    for (made, place, word) in [
        (elsewhere, at, words::NO_SUCH_DEFINITION),
        (first, home(), words::NOT_AT_ITS_PLACE),
        (version(0), at, words::NO_SUCH_DEFINITION),
        (version(99), at, words::NO_SUCH_DEFINITION),
        (second, at, words::NO_SUCH_DEFINITION),
        (off, at, words::OFF),
        (retired, at, words::RETIRED),
    ] {
        assert_eq!(denied(&mut v, lead, made, place), word, "{made:?}");
    }

    let invite = InviteArgs {
        kind: PersonKind::Agent,
        label: "Not here yet".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: Invited = v.owner(people::INVITE, &invite, log_place());
    let gone = v.let_in_agent("Gone", Some(at)).person;
    // The argument's own form is not public: a person, and the second way out, "remove".
    let out = v.owner_answer(people::PUT_OUT, &(gone, 1u8), log_place());
    v.done_or_confirmed(out, &people::PUT_OUT);
    let human = v.let_in("Human", Some(at)).person.0;
    let owner = v.owner_person().0;
    for who in [
        owner,
        human,
        id("nobody"),
        first.definition,
        invited.person.0,
        gone.0,
    ] {
        assert_eq!(denied(&mut v, who, first, at), words::NO_SUCH_AGENT);
    }
    for made in [first, off, retired] {
        assert!(residents(&mut v, made, at).is_empty());
    }
    let seat = refused(v.owner_answer(verbs::SEAT_OF, &SeatOfArgs { agent: lead }, at));
    assert_eq!(seat.word, words::NO_SUCH_AGENT);
}

#[test]
fn binding_persists_across_vault_reopen_and_ticks() {
    let mut v = vault();
    let at = v.start_project("Company", id("home"));
    let agent = v.let_in_agent("Lead", Some(at)).person.0;
    let made = save(&mut v, "Company", None, at);
    let bound: Vec<MadeSeen> = v.owner(verbs::BIND, &bind(agent, made), at);
    assert_eq!(bound.len(), 1);
    v.reopen();
    v.ticks(3);
    assert_eq!(residents(&mut v, made, at), bound);
    let seat: SeatOf = v.owner(verbs::SEAT_OF, &SeatOfArgs { agent }, at);
    assert_eq!(
        (seat.definition, seat.version, seat.on, seat.seat),
        (made.definition, 1, true, Name::new("loop"))
    );
    let again: Vec<MadeSeen> = v.owner(verbs::BIND, &bind(agent, made), at);
    assert_eq!(again, bound);
    let listed: Vec<DefinitionListed> = v.owner(verbs::LIST, &ListArgs::default(), at);
    assert_eq!(listed.len(), 1);
}

#[test]
fn declaration_and_forms_register_agentdef_bind_in_json_and_postcard_order() {
    let d = declaration();
    let bind_power = pack_agent_definitions::powers::BIND;
    let presets = &d.words.role_presets;
    assert!(
        presets
            .iter()
            .all(|preset| !preset.powers.contains(&bind_power))
    );
    assert!(!d.grant_asked.powers.contains(&bind_power));
    let agent = id("agent");
    let definition = id("definition");
    let made = VersionRef {
        definition,
        version: 3,
    };
    let args = bind(agent, made);
    assert_eq!(encode(&args), encode(&(agent, definition, 3u32)));
    let named = serde_json::json!({"agent":agent,"definition":definition,"version":3});
    assert_eq!(serde_json::to_value(&args).unwrap(), named);
}

#[test]
fn wood_clone_lead_bound_at_vault_resolves_seat_and_respects_sibling_isolation() {
    use core_pack_api::decls::grant::{Holder, Reach, powers};
    use pack_agent_definitions::definition_forms::{ResolveInput, Resolved, selector};

    let mut v = vault();
    let at = v.start_project("Company", id("home"));
    let world = Place::whole_world(at.world);
    let sibling = v.start_project("Sibling", at.world);
    let lead = v.let_in_agent("Lead", Some(at));
    let agent = lead.person.0;
    // The view shows the enclosing world, including both projects. The verbs are granted at A.
    v.give(
        Holder::person(lead.person),
        None,
        &[powers::READ],
        Reach::At(world),
    );
    let made = save(&mut v, "Lead", None, world);
    let definition = made.definition;
    let bound: Vec<MadeSeen> = v.owner(verbs::BIND, &bind(agent, made), world);
    let who = Some(lead.key);
    let seat: SeatOf = v.done_by(who, verbs::SEAT_OF, &SeatOfArgs { agent }, at);
    assert_eq!(
        (seat.definition, seat.version, seat.seat),
        (definition, made.version, Name::new("loop"))
    );
    let get = |definition| GetArgs {
        definition,
        version: None,
    };
    let seen: DefinitionSeen = v.done_by(who, verbs::GET, &get(definition), at);
    assert_eq!((seen.made, seen.place), (made, world));
    let residents: Vec<MadeSeen> =
        v.done_by(who, verbs::MADE_FROM, &MadeFromArgs { definition }, at);
    assert_eq!(residents, bound);

    let select = |template| ResolveInput::Select {
        own: made,
        kind: "solo".into(),
        template: Some(template),
        one_shot: None,
    };
    let resolves = |v: &mut Vault, template, version| {
        let resolved: Option<Resolved> = v.done_by(who, verbs::RESOLVE, &select(template), at);
        assert_eq!(resolved.unwrap().chain, [version]);
    };
    resolves(&mut v, "Lead".into(), made);
    let local = save(&mut v, "Lead", None, at);
    resolves(&mut v, "Lead".into(), local);
    resolves(&mut v, selector(&definition), made);
    let other = v.let_in_agent("Sibling lead", Some(sibling)).person.0;
    let hidden = save(&mut v, "Other", None, sibling);
    let _: Vec<MadeSeen> = v.owner(verbs::BIND, &bind(other, hidden), sibling);
    let absent = words::NO_SUCH_DEFINITION;
    let outside = hidden.definition;
    let from = MadeFromArgs {
        definition: outside,
    };
    let by_id = select(selector(&outside));
    for answer in [
        v.call_as(&lead.key, verbs::GET, &get(outside), at),
        v.call_as(&lead.key, verbs::MADE_FROM, &from, at),
        v.call_as(&lead.key, verbs::RESOLVE, &by_id, at),
    ] {
        assert_eq!(refused(answer).word, absent);
    }
    let ask = SeatOfArgs { agent: other };
    assert_eq!(
        refused(v.call_as(&lead.key, verbs::SEAT_OF, &ask, at)).word,
        words::NO_SUCH_AGENT
    );
    let listed: Vec<DefinitionListed> = v.done_by(who, verbs::LIST, &ListArgs::default(), at);
    assert_eq!(
        listed.iter().map(|item| item.newest).collect::<Vec<_>>(),
        [local]
    );

    // Even a writer with every power must go to the definition's own place.
    assert_eq!(denied(&mut v, agent, made, at), words::NOT_AT_ITS_PLACE);
    let off = v.owner_answer(verbs::SET_OFF, &SwitchArgs { definition }, at);
    assert_eq!(refused(off).word, words::NOT_AT_ITS_PLACE);
}
