//! What a fork that says only its changes takes from its base, how a launch finds one, and what is kept of a run.

use crate::calls::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::scope::Place;
use pack_agent_definitions::definition_forms::{
    ListInput, Patch, ResolveInput, Resolved, SaveInput, selector,
};
use pack_agent_definitions::forms::{
    AdmitArgs, Bound, Definition, DefinitionListed, ListArgs, MadeFromArgs, MadeSeen, Saved,
    SwitchArgs, Switched, VersionRef,
};
use pack_agent_definitions::rules::tree::Edit;
use pack_agent_definitions::{body, declaration, verbs, version_key, words};
use pack_agent_dispatch::fork_forms::{ForkArgs, SpawnInput};
use pack_agent_dispatch::forms::Spawned;
use pack_agent_dispatch::verbs::SPAWN;
use pack_agent_loop::body::body_with_local_steps;
use pack_agent_loop::body::carry::{LocalStepInput, LocalStepPlan};
use pack_agent_loop::forms::SeatEnd;
use proofs_host::{Build, Vault, decode, refused};

/// The launch of an agent made from `own` by the template `template`.
fn select(own: VersionRef, template: &str, one_shot: Option<Patch>) -> ResolveInput {
    ResolveInput::Select {
        own,
        kind: "solo".into(),
        template: Some(template.into()),
        one_shot,
    }
}

/// A fork says what it changes and takes the rest from its base: at each launch from the newest version of it, or, where
/// it is pinned, from the version it named for good. A launch says every version it is made of, from the root on, and
/// the change of one launch comes last.
#[test]
fn a_partial_fork_follows_its_base_or_keeps_the_version_it_named() {
    let mut v = vault();
    let agent = member(&mut v, "Rewriter");
    let (how, north) = (
        entry("how", "count them once"),
        entry("where", "at the north shore"),
    );
    let first = entries(None, heron_counter(), &[how, north.clone()]);
    let first = save(&mut v, None, &first).made;
    let change = |pin| Patch {
        base: Some(first),
        pin,
        edits: vec![Edit::Replace("where".into(), "at the south shore".into())],
        models: Some(vec!["model-a".into()]),
        ..Patch::default()
    };
    let follows = partial(None, "South, as it is", change(false));
    let follows = save(&mut v, Some(&agent), &follows);
    let pinned = partial(None, "South, as it was", change(true));
    let pinned = save(&mut v, Some(&agent), &pinned);
    assert!(follows.on && pinned.on, "neither lends more than its base");
    let moved = Definition {
        description: "Counts birds at dawn".into(),
        ..heron_counter()
    };
    let moved = entries(
        Some(first),
        moved,
        &[entry("how", "count them twice"), north],
    );
    let moved = save(&mut v, None, &moved).made;

    let launches = [
        ("South, as it is", &follows, moved, "count them twice"),
        ("South, as it was", &pinned, first, "count them once"),
    ];
    for (name, fork, base, counts) in launches {
        let read = resolved(&mut v, Some(&agent), &select(first, name, None));
        assert_eq!(read.chain, [base, fork.made]);
        assert_eq!(
            read.fields.instructions,
            format!("{counts}\nat the south shore")
        );
        assert_eq!(read.fields.models, ["model-a"]);
        let of_the_base = get(&mut v, None, base.definition, Some(base.version)).fields;
        assert_eq!(read.fields.description, of_the_base.description);
        assert_eq!(read.fields.connectors, of_the_base.connectors);
        assert_eq!(read.delta, Some(change(*fork == pinned)));
        let seen = get(&mut v, Some(&agent), fork.made.definition, None);
        assert_eq!(
            (&seen.fields, seen.forked_from),
            (&read.fields, Some(first))
        );
        assert_eq!(seen.version_id, fork.version_id);
    }

    let once = Patch {
        edits: vec![Edit::Add(entry("last", "then rest"))],
        connectors: Some(Vec::new()),
        ..Patch::default()
    };
    let launch = select(first, "South, as it is", Some(once.clone()));
    let read = resolved(&mut v, Some(&agent), &launch);
    assert_eq!(read.chain, [moved, follows.made]);
    let words = "count them twice\nthen rest\nat the south shore";
    assert_eq!(read.fields.instructions, words);
    assert!(read.fields.connectors.is_empty());
    assert_eq!(read.delta, Some(once));
}

/// The definitions a launch may name: on, whole and with their bases on. One name to the letter finds one of them; where
/// two have it, each is listed by its selector, which finds that one alone, and the name alone is refused.
#[test]
fn a_launch_finds_a_definition_by_its_name_or_where_two_have_it_by_its_selector() {
    let mut v = vault();
    let agent = member(&mut v, "Launcher");
    let mut new = |name: &str| {
        let named = Definition {
            name: name.into(),
            ..heron_counter()
        };
        save(&mut v, None, &fields(None, named)).made
    };
    let (one, other, longer) = (new("Counter"), new("Counter"), new("Counter of herons"));
    let of_one = Patch {
        base: Some(one),
        ..Patch::default()
    };
    let fork = save(&mut v, None, &partial(None, "Follower", of_one)).made;
    let usable = |v: &mut Vault, words: Option<&str>| {
        let input = ListInput {
            args: ListArgs {
                words: words.map(str::to_owned),
                with_retired: false,
            },
            usable: true,
        };
        let listed: Vec<DefinitionListed> = call(v, Some(&agent), verbs::LIST, &input);
        let mut listed: Vec<(VersionRef, String)> = listed
            .into_iter()
            .map(|listed| (listed.newest, listed.name))
            .collect();
        listed.sort();
        listed
    };
    let by_selector = |made: VersionRef| (made, selector(&made.definition));
    let sorted = |mut listed: Vec<(VersionRef, String)>| {
        listed.sort();
        listed
    };
    let both = sorted(vec![by_selector(one), by_selector(other)]);
    assert_eq!(usable(&mut v, Some("Counter")), both);
    let named = |made: VersionRef, name: &str| (made, name.to_owned());
    let mut all = both;
    all.extend([named(longer, "Counter of herons"), named(fork, "Follower")]);
    assert_eq!(usable(&mut v, None), sorted(all));
    let (_, its_selector) = by_selector(other);
    let found = usable(&mut v, Some(&its_selector));
    assert_eq!(found, [by_selector(other)]);
    let read = resolved(&mut v, Some(&agent), &select(one, &its_selector, None));
    assert_eq!(read.chain, [other]);
    let ask_for = |v: &mut Vault, name: &str| {
        let launch = select(other, name, None);
        refused(v.call_as(&agent.key, verbs::RESOLVE, &launch, home())).word
    };
    assert_eq!(ask_for(&mut v, "Counter"), words::NAME_NOT_ONE);
    assert_eq!(ask_for(&mut v, "counter"), words::NO_SUCH_DEFINITION);

    let off = SwitchArgs {
        definition: one.definition,
    };
    let _: Switched = call(&mut v, None, verbs::SET_OFF, &off);
    let left = [named(other, "Counter")];
    assert_eq!(usable(&mut v, Some("Counter")), left);
    let read = resolved(&mut v, Some(&agent), &select(other, "Counter", None));
    assert_eq!(read.chain, [other]);
    assert!(usable(&mut v, Some("Follower")).is_empty());
    assert_eq!(ask_for(&mut v, "Follower"), words::OFF);
}

/// What the Owner reads of a launch at `place`.
fn read_at(v: &mut Vault, question: &ResolveInput, place: Place) -> Resolved {
    let read: Option<Resolved> = v.owner(verbs::RESOLVE, question, place);
    read.expect("what it runs on")
}

/// A launch with one change of its own, which its base has gone on from since, is read back as it ran; whoever started
/// it keeps that change under a name, on the very version it ran on, with the run it is from. Nobody else keeps it, and
/// of a run that was started with no change of its own there is nothing to keep.
#[test]
fn a_recorded_launch_is_kept_under_a_name_on_the_version_it_ran_on() {
    let rests = |_: &LocalStepInput| LocalStepPlan {
        call: None,
        narrowing_place: None,
        end: SeatEnd::Ended,
    };
    let packs = [
        declaration(),
        pack_agent_dispatch::declaration(),
        pack_agent_loop::declaration(),
    ];
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        )
        .with_pack(pack_agent_loop::declaration(), body_with_local_steps(rests));
    let mut v = installed(build, &packs);
    v.never_ask_for_reversible_work();
    let place = v.start_project("Alpha", world());
    let runs = Definition {
        seat: Some(pack_agent_loop::PACK),
        bound: Bound {
            verbs: vec![verbs::GET, powers::READ],
            ..Bound::default()
        },
        ..heron_counter()
    };
    let first: Saved = v.owner(verbs::SAVE, &fields(None, runs.clone()), place);
    let first = first.made;
    let definition = first.definition;
    let version = first.version;
    let admit = AdmitArgs {
        definition,
        version,
    };
    let admitted = v.owner_answer(verbs::ADMIT, &admit, place);
    v.done_or_confirmed(admitted, &verbs::ADMIT);
    let made: Vec<MadeSeen> = v.owner(verbs::MADE_FROM, &MadeFromArgs { definition }, place);
    let [resident] = made.as_slice() else {
        panic!("one resident: {made:?}")
    };
    v.name_agent(PersonId(resident.made));

    let change = Patch {
        edits: vec![Edit::Add(entry("last", "then count the swans"))],
        ..Patch::default()
    };
    let mut start = |change: Option<&Patch>, name: &str| {
        let in_dispatch =
            |change: &Patch| decode(&postcard::to_allocvec(change).expect("plain data"));
        let args = ForkArgs {
            kind: "solo".into(),
            template: None,
            one_shot: change.map(in_dispatch),
            need: Name::new("lines.need"),
            prompt: version_key(&first),
            narrowing: None,
            id: Some(id(name)),
        };
        let anchor = Some((definition, Some(version)));
        let started: Spawned = v.owner(SPAWN, &SpawnInput::Fork { anchor, args }, place);
        started.child
    };
    let (child, plain) = (start(Some(&change), "one"), start(None, "plain"));
    v.tick_reports(4);
    let later = Definition {
        instructions: "count nothing".into(),
        ..runs.clone()
    };
    let _: Saved = v.owner(verbs::SAVE, &fields(Some(first), later), place);

    let ran = read_at(&mut v, &ResolveInput::Run { child }, place);
    assert_eq!(
        (&ran.chain[..], &ran.delta),
        (&[first][..], &Some(change.clone()))
    );
    let words = format!("{WORDS}\nthen count the swans");
    assert_eq!(ran.fields.instructions, words);
    let keep = |from_child| SaveInput::Promote {
        name: "Swan counter".into(),
        from_child,
    };
    let kept: Saved = v.owner(verbs::SAVE, &keep(child), place);
    let version = kept.made;
    let read = read_at(&mut v, &ResolveInput::Inspect { version }, place);
    assert_eq!(read.chain, [first, kept.made]);
    assert_eq!(read.from_child, Some(child));
    let on_its_basis = Patch {
        base: Some(first),
        pin: true,
        ..change
    };
    assert_eq!(read.delta, Some(on_its_basis));
    assert_eq!(read.entries, ran.entries);
    let named = Definition {
        name: "Swan counter".into(),
        ..ran.fields
    };
    assert_eq!(read.fields, named);
    let again = select(first, "Swan counter", None);
    assert_eq!(read_at(&mut v, &again, place).fields, named);

    let member = v.let_in("a member", Some(place));
    let others = v.call_as(&member.key, verbs::SAVE, &keep(child), place);
    assert_eq!(refused(others).word.as_str(), "gate.run_narrowed");
    let of_its_own = refused(v.owner_answer(verbs::SAVE, &keep(plain), place));
    assert_eq!(of_its_own.word, words::NO_RECORDED_CHANGE);
}
