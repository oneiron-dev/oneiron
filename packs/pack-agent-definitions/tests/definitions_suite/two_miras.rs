//! One definition, one person, two facets of her, through the Gate of a rooted vault: `mira:lab` and `mira:daily`.

use crate::calls::{bind, entries, entry, home, id, partial, request, save, vault};
use core_grant::rows::TABLE_GRANT;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::carry::facet_policy::{
    FacetGrantCeiling, LiveCoreAuthority, MemorySharingMode, facet_key,
};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{Draft, RowKey, Want};
use pack_agent_definitions::definition_forms::Patch;
use pack_agent_definitions::facets::{facet_row_key, tombstone_row_key};
use pack_agent_definitions::forms::*;
use pack_agent_definitions::rules::tree::Edit;
use pack_agent_definitions::{kinds, verbs, words};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, stamp};
use proofs_host::{Vault, refused};
use serde::Serialize;
use std::collections::BTreeSet;

const LAB_SEAT: Name = Name::new("lab-runner");
const LOOP_SEAT: Name = Name::new("loop");
const PUT: Name = Name::new("notes.note.put");
const LIST: Name = Name::new("notes.note.list");

struct Mira {
    v: Vault,
    at: Place,
    definition: Id,
    person: Id,
}

fn names(of: &[&str]) -> BTreeSet<String> {
    of.iter().map(|name| name.to_string()).collect()
}

impl Mira {
    fn open() -> Mira {
        let mut v = vault();
        let at = v.start_project("Company", id("home"));
        let person = v.let_in_agent("Mira", Some(at)).person.0;
        let skill = |name: &str| SkillRef {
            name: name.into(),
            min_version: None,
        };
        let fields = Definition {
            name: "Mira".into(),
            instructions: "You are Mira.".into(),
            skills: vec![skill("papers"), skill("calendar")],
            models: vec!["big".into(), "small".into()],
            seat: Some(LOOP_SEAT),
            ..Definition::default()
        };
        let saved: Saved = v.owner(verbs::SAVE, &request(None, fields), at);
        let mut mira = Mira {
            v,
            at,
            definition: saved.made.definition,
            person,
        };
        mira.made_from(saved.made);
        mira
    }

    fn made_from(&mut self, made: VersionRef) {
        let bound = self
            .v
            .owner_answer(verbs::BIND, &bind(self.person, made), self.at);
        self.v.done_or_confirmed(bound, &verbs::BIND);
        self.definition = made.definition;
    }

    /// The same person at another place, made from a definition of that place's own. Every call is made there from now on.
    fn also_at(&mut self, place: Place) {
        self.at = place;
        let skill = |name: &str| SkillRef {
            name: name.into(),
            min_version: None,
        };
        let fields = Definition {
            name: "Mira".into(),
            skills: vec![skill("papers"), skill("calendar")],
            models: vec!["big".into(), "small".into()],
            ..Definition::default()
        };
        let saved: Saved = self.v.owner(verbs::SAVE, &request(None, fields), place);
        self.made_from(saved.made);
    }

    fn erase_person(&mut self) -> FacetEraseReport {
        let args = FacetErasePersonArgs {
            core_person: self.person,
        };
        self.v.owner(verbs::FACET_ERASE_PERSON, &args, self.at)
    }

    fn lab(&self) -> FacetSaveArgs {
        FacetSaveArgs {
            agent_definition: self.definition,
            core_person: self.person,
            facet_id: "lab".into(),
            revision: None,
            display_name: "Mira · Lab".into(),
            avatar: FacetAvatar {
                artifact_id: Some(id("lab coat")),
                preset: None,
                badge_hint: Some("flask".into()),
            },
            role_prompt: "You run the experiments.".into(),
            skill_filter: Some(names(&["papers"])),
            grant_ceiling: FacetGrantCeiling {
                allowed_verbs: Some([PUT].into()),
                propose_only: true,
                max_exposure_band: Some(1),
                line_maxima: [(id("line"), 5)].into(),
                allowed_models: Some(names(&["big"])),
                ..FacetGrantCeiling::default()
            },
            model_slot: Some("big".into()),
            seat: Some(LAB_SEAT),
            memory_sharing: MemorySharingMode::SharedCoreReadOnlyLocalWrite,
        }
    }

    fn daily(&self) -> FacetSaveArgs {
        FacetSaveArgs {
            facet_id: "daily".into(),
            display_name: "Mira · Daily".into(),
            avatar: FacetAvatar {
                preset: Some("cardigan".into()),
                ..FacetAvatar::default()
            },
            role_prompt: "You keep the days.".into(),
            skill_filter: None,
            grant_ceiling: FacetGrantCeiling::default(),
            model_slot: Some("small".into()),
            seat: None,
            memory_sharing: MemorySharingMode::SharedCoreReadWrite,
            ..self.lab()
        }
    }

    fn save(&mut self, args: &FacetSaveArgs) -> FacetRecord {
        self.v.owner(verbs::FACET_SAVE, args, self.at)
    }

    fn both(&mut self) -> (FacetRecord, FacetRecord) {
        let (lab, daily) = (self.lab(), self.daily());
        (self.save(&lab), self.save(&daily))
    }

    fn no(&mut self, verb: Name, args: &impl Serialize) -> Name {
        refused(self.v.owner_answer(verb, args, self.at)).word
    }

    fn resolve_args(&self, facet_id: &str, live: Option<LiveCoreAuthority>) -> FacetResolveArgs {
        FacetResolveArgs {
            core_person: self.person,
            facet_id: facet_id.into(),
            live,
        }
    }

    fn resolve(&mut self, facet_id: &str, live: Option<&LiveCoreAuthority>) -> FacetResolvedOut {
        let args = self.resolve_args(facet_id, live.cloned());
        self.v.owner(verbs::FACET_RESOLVE, &args, self.at)
    }

    fn set(&mut self, facet_id: &str, state: FacetState) -> FacetStateOut {
        let args = FacetStateArgs {
            core_person: self.person,
            facet_id: facet_id.into(),
            state,
        };
        self.v.owner(verbs::FACET_SET_STATE, &args, self.at)
    }

    fn list(&mut self, include_inactive: bool) -> FacetListOut {
        let args = FacetListArgs {
            agent_definition: None,
            core_person: Some(self.person),
            include_inactive,
        };
        self.v.owner(verbs::FACET_LIST, &args, self.at)
    }

    fn live(&self) -> LiveCoreAuthority {
        LiveCoreAuthority {
            person: self.person,
            verbs: [PUT, LIST].into(),
            places: vec![self.at],
            propose_only: false,
            exposure_band: 3,
            line_maxima: [(id("line"), 9)].into(),
            skills: names(&["papers", "calendar"]),
            models: names(&["big", "small"]),
        }
    }

    /// The keys of every Grant and of every row of People.
    fn holders(&mut self) -> Vec<RowKey> {
        let rows = self.v.rows_and_reopen().into_iter();
        let holders = rows.filter(|(key, row)| {
            key.table == TABLE_GRANT || row.kind.as_str().starts_with("people.")
        });
        holders.map(|(key, _)| key).collect()
    }
}

#[test]
fn two_miras_are_one_person_with_two_looks_seats_and_ceilings_and_no_new_holder() {
    let mut mira = Mira::open();
    let before = mira.holders();
    assert!(
        before.iter().any(|key| key.table == TABLE_GRANT)
            && before.iter().any(|key| key.table != TABLE_GRANT)
    );
    let (lab, daily) = mira.both();
    assert_eq!(mira.holders(), before);

    assert_eq!(
        (lab.core_person, daily.core_person),
        (mira.person, mira.person)
    );
    assert_eq!(lab.facet_key, facet_key(mira.person, "lab"));
    assert_ne!(lab.facet_key, daily.facet_key);
    assert_ne!(lab.avatar, daily.avatar);
    assert_eq!((lab.revision, lab.state), (1, FacetState::Active));
    assert_eq!(mira.list(false).facets, [daily.clone(), lab.clone()]);
    let got: FacetRecord = {
        let args = FacetGetArgs {
            core_person: mira.person,
            facet_id: "lab".into(),
        };
        mira.v.owner(verbs::FACET_GET, &args, mira.at)
    };
    assert_eq!(got, lab);

    let (of_lab, of_daily) = (mira.resolve("lab", None), mira.resolve("daily", None));
    assert_eq!((&of_lab.seat, &of_daily.seat), (&LAB_SEAT, &LOOP_SEAT));
    assert_eq!(
        (of_lab.model_slot.as_deref(), of_daily.model_slot.as_deref()),
        (Some("big"), Some("small"))
    );
    assert_eq!(
        of_lab.effective_prompt,
        "You are Mira.\n\nYou run the experiments."
    );
    assert_eq!(
        (
            of_lab.qualified_handle.as_str(),
            of_daily.qualified_handle.as_str()
        ),
        ("mira:lab", "mira:daily")
    );
    assert_eq!(
        (of_lab.stamp.person, of_lab.stamp.facet_key),
        (mira.person, lab.facet_key)
    );
    let skills = |of: &FacetResolvedOut| {
        of.effective_skills
            .iter()
            .map(|skill| skill.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (skills(&of_lab), skills(&of_daily)),
        (
            vec!["papers".into()],
            vec!["papers".into(), "calendar".into()]
        )
    );
}

#[test]
fn what_their_person_loses_both_lose_and_neither_is_ever_given_more() {
    let mut mira = Mira::open();
    mira.both();
    let live = mira.live();
    let may = |mira: &mut Mira, facet_id: &str, live: &LiveCoreAuthority| {
        let may = mira
            .resolve(facet_id, Some(live))
            .effective_authority
            .expect("asked with live");
        assert!(may.is_within(live), "{facet_id}: {may:?}");
        may
    };
    let lab = may(&mut mira, "lab", &live);
    assert_eq!(
        (&lab.verbs, lab.propose_only, lab.exposure_band),
        (&[PUT].into(), true, 1)
    );
    assert_eq!(
        (lab.line_maximum(&id("line")), &lab.models),
        (5, &names(&["big"]))
    );
    let daily = may(&mut mira, "daily", &live);
    assert_eq!(
        (&daily.verbs, daily.propose_only, daily.exposure_band),
        (&live.verbs, false, 3)
    );

    let no_put = LiveCoreAuthority {
        verbs: [LIST].into(),
        ..live.clone()
    };
    assert!(may(&mut mira, "lab", &no_put).verbs.is_empty());
    assert_eq!(may(&mut mira, "daily", &no_put).verbs, [LIST].into());
    let nowhere = LiveCoreAuthority {
        places: vec![],
        ..live.clone()
    };
    let at = mira.at;
    for facet_id in ["lab", "daily"] {
        assert!(!may(&mut mira, facet_id, &nowhere).allows_place(&at));
    }

    let other = LiveCoreAuthority {
        person: id("somebody else"),
        ..live
    };
    let args = mira.resolve_args("lab", Some(other));
    assert_eq!(mira.no(verbs::FACET_RESOLVE, &args), words::INVALID_FACET);
}

#[test]
fn a_save_is_of_a_made_agent_at_the_revision_that_stands_and_within_its_definition() {
    let mut mira = Mira::open();
    let (lab, _) = mira.both();
    let args = mira.lab();
    assert_eq!(mira.no(verbs::FACET_SAVE, &args), words::NOT_THE_NEWEST);
    let next = FacetSaveArgs {
        revision: Some(1),
        display_name: "Mira · Bench".into(),
        ..args.clone()
    };
    let second = mira.save(&next);
    assert_eq!(
        (second.revision, second.facet_key, second.created_at),
        (2, lab.facet_key, lab.created_at)
    );
    assert_eq!(mira.no(verbs::FACET_SAVE, &next), words::NOT_THE_NEWEST);

    let stranger = mira.v.let_in_agent("Lin", Some(mira.at)).person.0;
    let fresh = FacetSaveArgs {
        facet_id: "night".into(),
        ..args
    };
    for (args, word) in [
        (
            FacetSaveArgs {
                core_person: stranger,
                ..fresh.clone()
            },
            words::NO_SUCH_AGENT,
        ),
        (
            FacetSaveArgs {
                facet_id: "Night Shift".into(),
                ..fresh.clone()
            },
            words::INVALID_FACET,
        ),
        (
            FacetSaveArgs {
                skill_filter: Some(names(&["lasers"])),
                ..fresh.clone()
            },
            words::INVALID_FACET,
        ),
        (
            FacetSaveArgs {
                model_slot: Some("huge".into()),
                ..fresh.clone()
            },
            words::INVALID_FACET,
        ),
    ] {
        assert_eq!(mira.no(verbs::FACET_SAVE, &args), word, "{args:?}");
    }
    let key = mira.v.agent("no role").key;
    let answer = mira.v.call_as(&key, verbs::FACET_SAVE, &fresh, mira.at);
    refused(answer);
    assert_eq!(mira.list(true).facets.len(), 2);
}

#[test]
fn a_disabled_facet_keeps_all_and_comes_back_and_a_deleted_id_is_never_used_again() {
    let mut mira = Mira::open();
    let (lab, daily) = mira.both();
    let off = mira.set("lab", FacetState::Disabled);
    assert_eq!((off.state, off.tombstone), (FacetState::Disabled, None));
    let run = mira.resolve_args("lab", None);
    assert_eq!(mira.no(verbs::FACET_RESOLVE, &run), words::FACET_INACTIVE);
    assert_eq!(mira.list(false).facets, [daily.clone()]);
    let kept = mira.list(true).facets.pop().unwrap();
    assert_eq!(
        (&kept.role_prompt, kept.facet_key),
        (&lab.role_prompt, lab.facet_key)
    );
    mira.set("lab", FacetState::Active);
    assert_eq!(mira.resolve("lab", None).stamp.facet_key, lab.facet_key);

    let gone = mira
        .set("lab", FacetState::Deleted)
        .tombstone
        .expect("a tombstone");
    assert_eq!(
        (gone.facet_key, gone.last_display_name.as_str()),
        (lab.facet_key, "Mira · Lab")
    );
    assert_eq!(mira.list(true).tombstones, [gone]);
    for revision in [None, Some(4)] {
        let again = FacetSaveArgs {
            revision,
            ..mira.lab()
        };
        assert_eq!(mira.no(verbs::FACET_SAVE, &again), words::FACET_GONE);
    }
    let back = FacetStateArgs {
        core_person: mira.person,
        facet_id: "lab".into(),
        state: FacetState::Active,
    };
    assert_eq!(mira.no(verbs::FACET_SET_STATE, &back), words::FACET_GONE);
    assert_eq!(mira.resolve("daily", None).revision, daily.revision);
}

#[test]
fn an_erased_facet_leaves_its_person_and_its_sibling_and_no_word_of_its_own() {
    let mut mira = Mira::open();
    let (lab, daily) = mira.both();
    let (at, holders) = (mira.at, mira.holders());
    let note = mira.v.keep_record("a note of Mira herself", at);
    let own = Place {
        facet: Axis::One(lab.facet_key),
        ..home()
    };
    let noted = mira.v.keep_record("a note in the lab's lane", own);
    let out = mira.set("lab", FacetState::Erased);
    let report = out.erased.expect("a report");
    assert_eq!(
        (report.erased_facet_keys, report.preserved_siblings),
        (vec![lab.facet_key], vec![daily.facet_key])
    );
    assert!(report.preserved_core && out.facet.is_none());

    let rows = mira.v.rows_and_reopen();
    let has = |key: &RowKey| rows.iter().any(|(held, _)| held == key);
    assert!(!has(&facet_row_key(&mira.person, &lab.facet_key)));
    assert!(has(&tombstone_row_key(&mira.person, &lab.facet_key)));
    assert!(has(&facet_row_key(&mira.person, &daily.facet_key)) && has(&note));
    // The report names the lane by the facet's key; the words of it are for the eraser of memory to take.
    assert!(has(&noted));
    assert_eq!(mira.holders(), holders);
    assert_eq!(mira.resolve("daily", None).stamp.facet_key, daily.facet_key);
    let stone = mira.list(true).tombstones.pop().unwrap();
    assert_eq!(
        (stone.state, stone.last_display_name.as_str()),
        (FacetState::Erased, "")
    );
    let again = mira.lab();
    assert_eq!(mira.no(verbs::FACET_SAVE, &again), words::FACET_GONE);
    assert_eq!(mira.set("lab", FacetState::Erased).erased, None);
}

#[test]
fn erasing_a_person_takes_every_facet_of_theirs_the_disabled_and_the_deleted_too() {
    let mut mira = Mira::open();
    mira.both();
    let night = FacetSaveArgs {
        facet_id: "night".into(),
        ..mira.daily()
    };
    mira.save(&night);
    mira.set("lab", FacetState::Disabled);
    mira.set("night", FacetState::Deleted);
    let args = FacetErasePersonArgs {
        core_person: mira.person,
    };
    let report: FacetEraseReport = mira.v.owner(verbs::FACET_ERASE_PERSON, &args, mira.at);
    let erased: BTreeSet<Id> = report.erased_facet_keys.into_iter().collect();
    assert_eq!(
        erased,
        ["lab", "daily", "night"]
            .map(|facet_id| facet_key(mira.person, facet_id))
            .into()
    );
    assert!(report.preserved_siblings.is_empty());

    let left = mira.list(true);
    assert!(left.facets.is_empty());
    assert!(
        left.tombstones.len() == 3
            && left
                .tombstones
                .iter()
                .all(|stone| stone.state == FacetState::Erased)
    );
    assert!(
        mira.v
            .rows_and_reopen()
            .iter()
            .all(|(key, _)| key.table != kinds::FACET)
    );
    let run = mira.resolve_args("daily", None);
    assert_eq!(mira.no(verbs::FACET_RESOLVE, &run), words::NO_SUCH_FACET);
}

/// A person may have facets at places that know nothing of each other. From one of them an erase of the person is refused
/// whole, and from a place that encloses them all it takes them all at once.
#[test]
fn erasing_a_person_takes_their_facets_at_every_place_or_none() {
    let mut mira = Mira::open();
    let project_a = mira.at;
    mira.both();
    mira.set("daily", FacetState::Disabled);
    let project_b = mira.v.start_project("Studio", id("home"));
    mira.also_at(project_b);
    for facet_id in ["paint", "night", "dusk"] {
        let args = FacetSaveArgs {
            facet_id: facet_id.into(),
            ..mira.daily()
        };
        mira.save(&args);
    }
    mira.set("night", FacetState::Deleted);
    // One erased facet says which others still stand, at the other project too.
    let report = mira
        .set("dusk", FacetState::Erased)
        .erased
        .expect("a report");
    assert_eq!(report.preserved_siblings.len(), 4);

    let args = FacetErasePersonArgs {
        core_person: mira.person,
    };
    let held = |mira: &mut Mira| {
        let rows = mira.v.rows_and_reopen().into_iter();
        rows.filter(|(key, _)| [kinds::FACET, kinds::FACET_TOMBSTONE].contains(&key.table))
            .collect::<Vec<_>>()
    };
    let before = held(&mut mira);
    for place in [project_a, project_b] {
        mira.at = place;
        assert_eq!(
            mira.no(verbs::FACET_ERASE_PERSON, &args),
            words::NOT_AT_ITS_PLACE
        );
    }
    assert_eq!(held(&mut mira), before);

    mira.at = home();
    let report = mira.erase_person();
    let person = mira.person;
    let key = |facet_id: &str| facet_key(person, facet_id);
    let erased: BTreeSet<Id> = report.erased_facet_keys.iter().copied().collect();
    assert_eq!(erased, ["lab", "daily", "paint", "night"].map(key).into());
    assert!(report.erased_facet_keys.len() == 4 && report.preserved_siblings.is_empty());
    let after = held(&mut mira);
    assert!(
        after.len() == 5
            && after
                .iter()
                .all(|(key, _)| key.table == kinds::FACET_TOMBSTONE)
    );
    for (key, row) in &after {
        let stone: FacetTombstone = row.read_in_form().unwrap();
        assert_eq!(
            (stone.state, stone.last_display_name.as_str()),
            (FacetState::Erased, "")
        );
        let at_a = ["lab", "daily"].contains(&stone.facet_id.as_str());
        assert_eq!(
            row.place,
            if at_a { project_a } else { project_b },
            "{key:?} stays where its facet was"
        );
    }

    // Nothing is left to erase, from anywhere.
    for place in [home(), project_a] {
        mira.at = place;
        assert!(mira.erase_person().erased_facet_keys.is_empty());
    }
    assert_eq!(held(&mut mira), after);
}

/// A delete leaves a name in a tombstone. Where the facet's row is gone since, the person's erase still blanks that name,
/// at the tombstone's own place, and passes over a tombstone that is blank already.
#[test]
fn erasing_a_person_sweeps_a_deleted_facets_tombstone_that_stands_without_its_facet() {
    let (person, project) = (id("mira"), |name| Place {
        project: Axis::One(id(name)),
        ..home()
    });
    let stone = |facet_id: &str, state, name: &str, place| {
        let facet_key = facet_key(person, facet_id);
        let key = tombstone_row_key(&person, &facet_key);
        let stone = FacetTombstone {
            person,
            facet_id: facet_id.into(),
            facet_key,
            last_display_name: name.into(),
            state,
            updated_at: Moment(1),
        };
        Draft::in_form(key, kinds::FACET_TOMBSTONE, place, &stone)
            .unwrap()
            .stamped(&stamp("a delete"))
    };
    let (here, there) = (project("a"), project("b"));
    let rows = [
        stone("stray", FacetState::Deleted, "Mira · Stray", here),
        stone("blank", FacetState::Erased, "", there),
    ];
    let body = pack_agent_definitions::body();
    let erase = |place| {
        let cx = call_of_a_person(place, 9, Default::default());
        let alone = BodyAlone::new(&body, cx, Rows(rows.iter().cloned().collect()), []);
        let args = FacetErasePersonArgs {
            core_person: person,
        };
        alone.call(&verbs::FACET_ERASE_PERSON, encode(&args))
    };
    let why = erase(there).expect_err("the stray stands at another place");
    assert_eq!(why.word, words::NOT_AT_ITS_PLACE);
    for place in [here, home()] {
        let answer = erase(place).unwrap();
        let report: FacetEraseReport = proofs_host::decode(&answer.output);
        assert_eq!(report.erased_facet_keys, [facet_key(person, "stray")]);
        let [Want::Put(draft)] = answer.batch.wants.as_slice() else {
            panic!("one tombstone is written: {:?}", answer.batch.wants)
        };
        let (key, row) = draft.clone().stamped(&stamp("an erase"));
        let swept: FacetTombstone = row.read_in_form().unwrap();
        assert_eq!((&key, row.place), (&rows[0].0, here));
        assert_eq!(
            (
                swept.state,
                swept.last_display_name.as_str(),
                swept.updated_at
            ),
            (FacetState::Erased, "", Moment(9))
        );
    }
}

/// A facet runs what a launch would take and nothing less: its definition whole, and everything it stands on switched on.
#[test]
fn a_facet_runs_only_what_a_launch_of_its_definition_would() {
    let mut mira = Mira::open();
    mira.at = home();
    mira.person = mira
        .v
        .let_in_agent("Mira of the house", Some(home()))
        .person
        .0;
    let base = Definition {
        name: "House".into(),
        models: vec!["big".into()],
        ..Definition::default()
    };
    let first = save(
        &mut mira.v,
        None,
        &entries(
            None,
            base.clone(),
            &[entry("tone", "Be kind."), entry("work", "Work.")],
        ),
    )
    .made;
    let change = Patch {
        base: Some(first),
        edits: vec![Edit::Replace("tone".into(), "Be brief.".into())],
        ..Patch::default()
    };
    let made = save(
        &mut mira.v,
        None,
        &partial(None, "Mira of the house", change),
    )
    .made;
    mira.made_from(made);
    let plain = FacetSaveArgs {
        skill_filter: None,
        grant_ceiling: FacetGrantCeiling::default(),
        model_slot: None,
        ..mira.lab()
    };
    mira.save(&plain);
    assert!(
        mira.resolve("lab", None)
            .effective_prompt
            .starts_with("Be brief.")
    );

    // The base loses the entry that the definition changes: it is mended with what is left, and not run on that.
    let second = save(
        &mut mira.v,
        None,
        &entries(Some(first), base.clone(), &[entry("work", "Work.")]),
    )
    .made;
    let run = mira.resolve_args("lab", None);
    let answer = mira.v.owner_answer(verbs::FACET_RESOLVE, &run, mira.at);
    refused(answer);
    mira.save(&FacetSaveArgs {
        revision: Some(1),
        ..plain
    });
    save(
        &mut mira.v,
        None,
        &entries(
            Some(second),
            base,
            &[entry("tone", "Be kind."), entry("work", "Work.")],
        ),
    );
    mira.resolve("lab", None);

    // The definition itself is on, and what it stands on is off; then that is retired, and its words are archived.
    for (verb, of, word) in [
        (verbs::SET_OFF, first, words::OFF),
        (verbs::RETIRE, first, words::NO_SUCH_DEFINITION),
        (verbs::RETIRE, made, words::RETIRED),
    ] {
        let _: Switched = mira.v.owner(
            verb,
            &SwitchArgs {
                definition: of.definition,
            },
            mira.at,
        );
        assert_eq!(mira.no(verbs::FACET_RESOLVE, &run), word);
    }
}
