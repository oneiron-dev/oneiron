//! `agentdef.bind`: a live agent of the vault is bound to a saved version of a definition, at the definition's own
//! place, and nothing else of either changes.

use core_gate::core_body::part_b::people::{self, InviteArgs, Invited};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::rows::scope::Place;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, VerbDecl, Version, base::register::Refusal, rows::store::View,
};
use core_vault::log::log_place;
use pack_agent_definitions::forms::*;
use pack_agent_definitions::{PACK, body, declaration, verbs, version_key, words};
use proofs_host::{Build, Vault, decode, done, refused};

fn id(of: &str) -> Id {
    Id::of(Purpose::new("agentdef.bind_test"), &[of.as_bytes()])
}

struct Case {
    v: Vault,
    /// The company the definitions live in: a project of the home world.
    at: Place,
}

impl Case {
    fn of(build: Build, more: &[Declaration]) -> Case {
        let mut v = Vault::open(build.with_pack(declaration(), body()));
        for pack in [declaration()].iter().chain(more) {
            v.install(pack);
        }
        let at = v.start_project("Company", id("home"));
        Case { v, at }
    }

    fn save(&mut self, name: &str, before: Option<VersionRef>, at: Place) -> VersionRef {
        let fields = Definition {
            name: name.into(),
            instructions: "coordinate the work with care".into(),
            seat: Some(Name::new("loop")),
            ..Definition::default()
        };
        let save = SaveArgs {
            definition: before.map(|made| made.definition),
            after: before.map(|made| made.version),
            fields,
        };
        let saved: Saved = self.v.owner(verbs::SAVE, &save, at);
        saved.made
    }

    fn no(&mut self, agent: Id, made: VersionRef, at: Place) -> Name {
        refused(self.v.owner_answer(verbs::BIND, &bind(agent, made), at)).word
    }

    fn made_from(&mut self, definition: Id) -> Vec<MadeSeen> {
        self.v
            .owner(verbs::MADE_FROM, &MadeFromArgs { definition }, self.at)
    }
}

fn bind(agent: Id, made: VersionRef) -> BindArgs {
    BindArgs {
        agent,
        definition: made.definition,
        version: made.version,
    }
}

/// A pack that asks the core whether somebody is a live agent.
struct Curious(Declaration);

impl CompiledBody for Curious {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let who: Id = decode(&decode::<ActInput>(input).args);
        let output = postcard::to_allocvec(&core.person_is_live_agent(who)).unwrap();
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Only an agent who stands in the vault is bound, only to a version that stands, is on and lives at the place of the
/// call; whatever is refused makes no row. No other pack learns from the core who is an agent.
#[test]
fn out_of_scope_version_invalid_states_and_non_agent_targets_create_nothing() {
    let check = Name::new("curious.check");
    let mut curious = Declaration::new(Name::new("curious"), Version::new(0, 1, 0));
    curious.body = BodyForm::Compiled;
    let form = Name::new("curious.form");
    curious.verbs = vec![VerbDecl::read(check.clone(), form.clone(), form)];
    let build = Build::default().with_pack(curious.clone(), Curious(curious.clone()));
    let mut c = Case::of(build, &[curious]);
    let at = c.at;
    let lead = c.v.let_in_agent("Lead", Some(at)).person.0;
    let seen: bool = c.v.owner(check, &lead, at);
    assert!(!seen);

    let first = c.save("Company", None, at);
    let second = c.save("Company, again", Some(first), at);
    let other = Place::whole_world(id("another world"));
    let elsewhere = c.save("Elsewhere", None, other);
    let (off, retired) = (c.save("Off", None, at), c.save("Retired", None, at));
    for (verb, made) in [(verbs::SET_OFF, off), (verbs::RETIRE, retired)] {
        let definition = made.definition;
        let _: Switched = c.v.owner(verb, &SwitchArgs { definition }, at);
    }
    // The second version is erased; its row is let go of with the pack switched off.
    let switch = |c: &mut Case, verb: Name| {
        done(c.v.owner_answer(verb.clone(), &PACK, log_place()), &verb);
    };
    switch(&mut c, core_pack::verbs::SWITCH_OFF);
    c.v.erase(&version_key(&second), at);
    switch(&mut c, core_pack::verbs::SWITCH_ON);
    let version = |version| VersionRef { version, ..first };
    for (made, place, word) in [
        (elsewhere, at, words::NO_SUCH_DEFINITION),
        (
            first,
            Place::whole_world(id("home")),
            words::NOT_AT_ITS_PLACE,
        ),
        (version(0), at, words::NO_SUCH_DEFINITION),
        (version(99), at, words::NO_SUCH_DEFINITION),
        (second, at, words::NO_SUCH_DEFINITION),
        (off, at, words::OFF),
        (retired, at, words::RETIRED),
    ] {
        assert_eq!(c.no(lead, made, place), word, "{made:?}");
    }

    let invite = InviteArgs {
        kind: PersonKind::Agent,
        label: "Not here yet".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: Invited = c.v.owner(people::INVITE, &invite, log_place());
    let gone = c.v.let_in_agent("Gone", Some(at)).person;
    // The argument's own form is not public: a person, and the second way out, "remove".
    let out: (PersonId, u8) = (gone, 1);
    let out = c.v.owner_answer(people::PUT_OUT, &out, log_place());
    c.v.done_or_confirmed(out, &people::PUT_OUT);
    let human = c.v.let_in("Human", Some(at)).person.0;
    let owner = c.v.owner_person().0;
    for who in [
        owner,
        human,
        id("nobody"),
        first.definition,
        invited.person.0,
        gone.0,
    ] {
        assert_eq!(c.no(who, first, at), words::NO_SUCH_AGENT);
    }
    for made in [first, off, retired] {
        assert!(c.made_from(made.definition).is_empty());
    }
    let seat = refused(c.v.owner_answer(verbs::SEAT_OF, &SeatOfArgs { agent: lead }, at));
    assert_eq!(seat.word, words::NO_SUCH_AGENT);
}

/// A binding is told by the definition and by the agent, stands through a reopen and ticks, and is made once.
#[test]
fn binding_persists_across_vault_reopen_and_ticks() {
    let mut c = Case::of(Build::default(), &[]);
    let at = c.at;
    let agent = c.v.let_in_agent("Lead", Some(at)).person.0;
    let made = c.save("Company", None, at);
    let bound: Vec<MadeSeen> = c.v.owner(verbs::BIND, &bind(agent, made), at);
    assert_eq!(bound.len(), 1);
    c.v.reopen();
    c.v.ticks(3);
    assert_eq!(c.made_from(made.definition), bound);
    let seat: SeatOf = c.v.owner(verbs::SEAT_OF, &SeatOfArgs { agent }, at);
    assert_eq!(
        (seat.definition, seat.version, seat.on, seat.seat),
        (made.definition, 1, true, Name::new("loop"))
    );
    let again: Vec<MadeSeen> = c.v.owner(verbs::BIND, &bind(agent, made), at);
    assert_eq!(again, bound);
    let listed: Vec<DefinitionListed> = c.v.owner(verbs::LIST, &ListArgs::default(), at);
    assert_eq!(listed.len(), 1);
}

/// The power to bind is asked for by name: no role and no pack holds it, and its argument is agent, definition, version.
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
    let args = bind(
        id("agent"),
        VersionRef {
            definition: id("definition"),
            version: 3,
        },
    );
    let bytes = postcard::to_allocvec(&args).unwrap();
    assert_eq!(
        bytes,
        postcard::to_allocvec(&(id("agent"), id("definition"), 3u32)).unwrap()
    );
}

#[test]
fn wood_clone_lead_bound_at_vault_resolves_seat_and_respects_sibling_isolation() {
    use core_pack_api::decls::grant::{Holder, Reach, powers};
    use pack_agent_definitions::definition_forms::{ResolveInput, Resolved, selector};

    let mut c = Case::of(Build::default(), &[]);
    let at = c.at;
    let world = Place::whole_world(at.world);
    let sibling = c.v.start_project("Sibling", at.world);
    let lead = c.v.let_in_agent("Lead", Some(at));
    let agent = lead.person.0;
    // The view shows the enclosing world, including both projects. The verbs are granted at A.
    c.v.give(
        Holder::person(lead.person),
        None,
        &[powers::READ],
        Reach::At(world),
    );
    let made = c.save("Lead", None, world);
    let definition = made.definition;
    let bound: Vec<MadeSeen> = c.v.owner(verbs::BIND, &bind(agent, made), world);
    let who = Some(lead.key);
    let seat: SeatOf = c.v.done_by(who, verbs::SEAT_OF, &SeatOfArgs { agent }, at);
    assert_eq!(
        (seat.definition, seat.version, seat.seat),
        (definition, made.version, Name::new("loop"))
    );
    let get = |definition| GetArgs {
        definition,
        version: None,
    };
    let seen: DefinitionSeen = c.v.done_by(who, verbs::GET, &get(definition), at);
    assert_eq!((seen.made, seen.place), (made, world));
    let residents: Vec<MadeSeen> =
        c.v.done_by(who, verbs::MADE_FROM, &MadeFromArgs { definition }, at);
    assert_eq!(residents, bound);

    let select = |template| ResolveInput::Select {
        own: made,
        kind: "solo".into(),
        template: Some(template),
        one_shot: None,
    };
    let by_name = select("Lead".into());
    let chosen: Option<Resolved> = c.v.done_by(who, verbs::RESOLVE, &by_name, at);
    assert_eq!(chosen.unwrap().chain, [made]);
    let local = c.save("Lead", None, at);
    let chosen: Option<Resolved> = c.v.done_by(who, verbs::RESOLVE, &by_name, at);
    assert_eq!(chosen.unwrap().chain, [local]);
    let by_id = select(selector(&definition));
    let chosen: Option<Resolved> = c.v.done_by(who, verbs::RESOLVE, &by_id, at);
    assert_eq!(chosen.unwrap().chain, [made]);

    let other = c.v.let_in_agent("Sibling lead", Some(sibling)).person.0;
    let hidden = c.save("Other", None, sibling);
    let _: Vec<MadeSeen> = c.v.owner(verbs::BIND, &bind(other, hidden), sibling);
    let absent = words::NO_SUCH_DEFINITION;
    let outside = hidden.definition;
    let from = MadeFromArgs {
        definition: outside,
    };
    let by_id = select(selector(&outside));
    for answer in [
        c.v.call_as(&lead.key, verbs::GET, &get(outside), at),
        c.v.call_as(&lead.key, verbs::MADE_FROM, &from, at),
        c.v.call_as(&lead.key, verbs::RESOLVE, &by_id, at),
    ] {
        assert_eq!(refused(answer).word, absent);
    }
    let ask = SeatOfArgs { agent: other };
    assert_eq!(
        refused(c.v.call_as(&lead.key, verbs::SEAT_OF, &ask, at)).word,
        words::NO_SUCH_AGENT
    );
    let listed: Vec<DefinitionListed> = c.v.done_by(who, verbs::LIST, &ListArgs::default(), at);
    assert_eq!(
        listed.iter().map(|item| item.newest).collect::<Vec<_>>(),
        [local]
    );

    // Even a writer with every power must go to the definition's own place.
    assert_eq!(c.no(agent, made, at), words::NOT_AT_ITS_PLACE);
    let off =
        c.v.owner_answer(verbs::SET_OFF, &SwitchArgs { definition }, at);
    assert_eq!(refused(off).word, words::NOT_AT_ITS_PLACE);
}
