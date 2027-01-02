//! A resident that holds its powers at one project alone starts itself after two machines each saved the version it is
//! bound to at the vault.

use crate::bench::*;
use crate::definitions::{Asked, Desk, RESOLVE, Resolved};
use crate::seat::*;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use pack_agent_definitions::forms::{SaveArgs, Saved, VersionRef};
use pack_agent_definitions::verbs as saved;
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::forms::Spawned;
use pack_agent_dispatch::verbs::SPAWN;
use proofs_host::{Build, LetIn, Vault};

fn save_after(v: &mut Vault, who: &LetIn, first: VersionRef, words: &str) -> VersionRef {
    let mut fields = lead(&[]);
    fields.instructions = words.into();
    let args = SaveArgs {
        definition: Some(first.definition),
        after: Some(first.version),
        fields,
    };
    let made: Saved = v.done_by(Some(who.key), saved::SAVE, &args, home());
    made.made
}

#[test]
fn a_resident_bound_at_the_vault_starts_itself_on_its_own_save_and_not_on_one_made_beside_it() {
    let (script, desk) = (ScriptedSeat::default(), Desk::default());
    let build = desk
        .observe(Build::default())
        .with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        )
        .with_pack(
            pack_agent_loop::declaration(),
            pack_agent_loop::body::body_with_local_steps(script.clone()),
        )
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body());
    let mut here = installed(build);
    let project = here.start_project("Alpha", home().world);
    let resident = here.let_in_agent("lead", Some(project));
    let may = [SPAWN, saved::GET, saved::SEAT_OF, powers::READ];
    let holder = Holder::person(resident.person);
    here.give(holder, None, &may, Reach::At(project));
    let person = here.let_in("a member", Some(home()));
    let prompt = create_note(&mut here, "Brief", "weigh the two designs", project);
    let first = save(&mut here, lead(&[]), home()).made;
    let mut there = here.pair_a_second_machine();
    here.give_a_full_copy(&mut there);

    let ours = save_after(&mut here, &person, first, "ours");
    assert_eq!(save_after(&mut there, &person, first, "theirs"), ours);
    bind(&mut here, resident.person.0, &ours, home());
    here.exchange_with(&mut there);

    let starts = |here: &mut Vault, key: &str| {
        let child = child_id(&resident.person.0, &id(key));
        let who = Some(resident.key);
        let launch = unnamed(("solo", None, None), &prompt, key);
        let started: Spawned = here.done_by(who, SPAWN, &launch, project);
        assert_eq!(started.child, child);
        here.tick_reports(4);
        let ran = script.seen_runs().into_iter().find(|run| run.id == child);
        let ran = ran.expect("the clone is under way");
        let start = ran.child.expect("it is told what it was started from");
        assert_eq!((start.definition, start.version), (ours.definition, 2));
        // What the launch chose, and the record of it read back.
        let _: Option<Resolved> = here.done_by(who, RESOLVE, &Asked::Run { child }, project);
        let (chosen, traces) = (desk.chosen(), desk.traces(child));
        assert_eq!(traces.len(), 1);
        for read in chosen.iter().chain(&traces) {
            assert_eq!(read.chain, [ours]);
            assert_eq!(read.fields.instructions, "ours");
        }
        chosen.len()
    };
    assert_eq!(starts(&mut here, "beside"), 1);
    // And once a version was saved on what both said.
    let later = save_after(&mut there, &person, ours, "later");
    assert_eq!(later.version, 3);
    here.exchange_with(&mut there);
    assert_eq!(starts(&mut here, "after"), 2);
}
