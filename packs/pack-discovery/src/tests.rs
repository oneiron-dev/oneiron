//! The declaration's own checks: it validates with no body, its pin is stable, every name sits under the pack's,
//! and the six files are pinned by the hash of their bytes.

use crate::{PACK, declaration, files, jobs, kinds, watch_job};
use core_pack_api::decls::schedule::{ArmBy, Late, RunsOn, When};
use core_pack_api::{BodyForm, ContentHash};

#[test]
fn the_declaration_validates_with_no_body_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(core_pack::validate(&d), Ok(()));
    assert_eq!(d.content_hash(), declaration().content_hash());
    assert_eq!((d.name.clone(), d.body), (PACK, BodyForm::None));
    assert!(d.verbs.is_empty() && d.jobs.is_empty() && d.hooks.is_empty() && d.keys.is_empty() && d.requests.shapes.is_empty(), "nothing runs it");
    assert!(d.grant_asked.powers.is_empty() && d.hears.is_empty() && d.ports_offered.is_empty() && d.ports_filled.is_empty());
    assert_eq!(d.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![kinds::ASSUMPTION, kinds::CALL]);
    let pinned: Vec<_> = d.files.iter().map(|f| (f.path.as_str(), f.hash, f.len)).collect();
    let bytes: Vec<_> = files::ALL.iter().map(|(path, bytes)| (*path, ContentHash::of(bytes), bytes.len() as u64)).collect();
    assert_eq!(pinned, bytes, "six files, each pinned by the hash of its bytes");
}

/// The five skills are in the form `skills` reads (its own reader, `read_skill_file`): each reads, its `name` is the
/// name of its folder, and it names no tool, program, environment or server, so a save of it comes into use with no
/// further word (the road (a) of `skills`' names). The agent definition has no reader of a file form yet (G30).
#[test]
fn the_five_skills_read_in_the_form_of_skills_each_named_as_its_folder() {
    let skills: Vec<_> = files::ALL.iter().filter(|(path, _)| path.starts_with("skills/")).collect();
    assert_eq!(skills.len(), 5);
    for (path, bytes) in skills {
        let text = std::str::from_utf8(bytes).expect("UTF-8");
        let read = pack_skills::skill_file::read_skill_file(text).unwrap_or_else(|fault| panic!("{path}: {fault:?}"));
        assert_eq!(Some(read.name.as_str()), path.split('/').nth(1), "{path} is named as its folder");
        assert!(read.needs.is_same_or_narrower_than(&Default::default()), "{path} names no need");
        assert_eq!(read.call, None, "{path} is no callable: no code");
    }
}

/// The watch kept ready for G22 is the brief's: armed by a person holding its power, per arming, on the home machine,
/// taken again, late once then on from now, and not itself paid.
#[test]
fn the_watch_kept_ready_is_armed_by_a_person_per_arming_on_the_home_machine_and_late_once() {
    let watch = watch_job();
    assert_eq!((watch.name.clone(), watch.when.clone()), (jobs::WATCH, When::PerArming));
    assert_eq!(watch.arm_by, ArmBy::Power(jobs::WATCH), "a person holding the power arms it, not the core alone");
    assert_eq!((watch.runs_on, watch.may_be_taken_again, watch.late.clone(), watch.paid), (RunsOn::HomeMachine, true, Late::Run, false));
    assert!(declaration().jobs.is_empty(), "not declared before G22");
}

/// The verbs of other packs that a text of this pack may name, each copied from where its owner publishes it. A power
/// is a verb's own name (the guide's part 3), so a name outside this list is a power that no verb checks.
const PUBLISHED_VERBS: [(&str, &str); 5] = [
    ("web.search", "packs/pack-web-access/src/lib.rs, verbs::SEARCH"),
    ("web.fetch", "packs/pack-web-access/src/lib.rs, verbs::FETCH"),
    ("web.keep", "packs/pack-web-access/src/lib.rs, verbs::KEEP"),
    // NAMES[notes]: the notes pack has published no names yet; its brief's section 2 declares this verb.
    ("notes.create", "the notes pack's brief, section 2"),
    ("dispatch.wake", "agent-dispatch's published names"),
];

/// The names a text gives in backticks under the packs whose verbs the agent and the watch call.
fn named_powers(text: &str) -> Vec<&str> {
    let spans = text.split('`').skip(1).step_by(2);
    spans.filter(|span| ["web.", "notes.", "dispatch."].iter().any(|pack| span.starts_with(pack))).collect()
}

/// Every power that PACK.md, NOTES.md, the agent's definition and the five skills name is a published verb's own
/// name, and the agent's definition names the same powers as PACK.md, so an owner who gives them by hand (until G30)
/// gives powers that a verb checks. The scan is first shown to see the powers where PACK.md gives them.
#[test]
fn every_power_the_packs_texts_name_is_a_published_verbs_own_name() {
    let pack_md = include_str!("../PACK.md");
    let agent_md = include_str!("../agents/market-watcher/AGENT.md");
    let needed = ["web.search", "web.fetch", "web.keep", "notes.create"];
    assert!(needed.iter().all(|power| named_powers(pack_md).contains(power)), "PACK.md gives the agent's four powers");
    assert_eq!(named_powers(agent_md), needed, "the agent's definition names the powers PACK.md gives it");
    let texts = files::ALL.iter().map(|(path, bytes)| (*path, std::str::from_utf8(bytes).expect("UTF-8")));
    for (path, text) in texts.chain([("PACK.md", pack_md), ("NOTES.md", include_str!("../NOTES.md"))]) {
        for name in named_powers(text) {
            assert!(PUBLISHED_VERBS.iter().any(|(verb, _)| *verb == name), "{path} names `{name}`, the name of no published verb");
        }
    }
    assert!(PUBLISHED_VERBS.iter().any(|(verb, _)| *verb == jobs::CALLS.as_str()), "the watch calls a published verb");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 65b5c5e7815b90d38ca6ccffd1a536f9cf0c3bbdc75c6ae294cf60a302693c66");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
