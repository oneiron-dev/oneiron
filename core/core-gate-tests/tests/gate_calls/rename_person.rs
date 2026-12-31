//! A person's name may change, by the Owner or by themself: who they are stays, and their former names still lead to
//! them. No name, former or present, is an authority.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::{GrantKind, Reach, powers, roles};
use core_gate::CallAnswer;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{READ, RENAME, RenameArgs, WhoIsIn};
use core_gate::open::vault_place;
use core_grant::fold::Give;
use core_grant::words::MISSING_POWER;
use core_people::PersonId;
use core_people::person::NameMatch;
use laboratory::*;

fn rename<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    person: PersonId,
    label: &str,
) -> CallAnswer {
    let label = label.into();
    lab.call(who, RENAME, &RenameArgs { person, label })
}

fn who_is_in(lab: &mut Lab) -> WhoIsIn {
    lab.read(OWNER, READ, &())
}

#[test]
fn owner_then_agent_rename_keeps_id_and_maps_former_names() {
    let mut lab = Lab::rooted();
    let pip = lab.let_in_agent("Pip", &[]);
    let vera = lab.let_in("Vera", &[powers::READ]);
    let mut peer = lab.pair();
    let before = who_is_in(&mut lab);
    let by_owner = done(rename(&mut lab, OWNER, pip.person, "Scout")).1;
    assert_eq!(by_owner.under, [lab.owner_grant().0]);
    let by_self = done(rename(&mut lab, &pip, pip.person, "Vanguard")).1;
    assert!(by_self.under.is_empty(), "it stands on the person alone");

    let after = who_is_in(&mut lab);
    assert_eq!(after.people, before.people);
    let aliases = ["Pip", "Scout"].map(|name| (pip.person, name.to_string()));
    assert_eq!(after.aliases, aliases);
    let label = (pip.person, "Vanguard".to_string());
    assert!(after.labels.contains(&label));
    for name in ["Pip", "Scout", "Vanguard"] {
        assert_eq!(after.find_name(name), NameMatch::One(pip.person));
    }
    lab.exchange(&mut peer);
    let there = call_on(&mut peer, &vera, READ, &(), lab.clock + 1);
    assert_eq!(decode::<WhoIsIn>(&done(there).0), after);
    // An answer kept from before the field reads without it.
    let mut old = serde_json::to_value(&after).unwrap();
    old.as_object_mut().unwrap().remove("aliases");
    let old: WhoIsIn = serde_json::from_value(old).unwrap();
    assert_eq!((old.aliases.len(), old.labels), (0, after.labels));
}

#[test]
fn rename_authority_boundaries_and_no_alias_authorization() {
    let mut lab = Lab::rooted();
    let [pip, echo] = ["Pip", "Echo"].map(|name| lab.let_in_agent(name, &[RENAME]));
    let kind = GrantKind::Ordinary;
    let admin = Give::new(
        pip.holder(),
        Some(roles::ADMIN),
        [].into(),
        Reach::Vault,
        kind,
    );
    lab.owner(GIVE, &admin);
    #[track_caller]
    fn not_echo(answer: CallAnswer) {
        assert_eq!(refused(answer).word, MISSING_POWER);
    }
    not_echo(rename(&mut lab, &pip, echo.person, "Hijacked"));
    let args = RenameArgs {
        person: echo.person,
        label: "Hijacked".into(),
    };
    not_echo(lab.call_for(&pip, echo.holder(), RENAME, &args));
    not_echo(lab.call_for(OWNER, echo.holder(), RENAME, &args));
    let frame = lab.frame(&RENAME, encode(&args), vault_place());
    let mut by_machine = lab.request(RENAME, frame, vault_place());
    let t = lab.next();
    by_machine.presented = lab.gate.present_machine_key(by_machine.call, t).unwrap();
    not_echo(lab.gate.call(by_machine, t));

    // The Owner's name, former or present, taken by another: two people answer to it, and it gives nothing.
    let owner = lab.owner;
    done(rename(&mut lab, OWNER, owner, "Ann Prime"));
    let mut both = vec![owner, pip.person];
    both.sort();
    for name in ["Ann", "Ann Prime"] {
        done(rename(&mut lab, &pip, pip.person, name));
        not_echo(rename(&mut lab, &pip, echo.person, "Hijacked"));
        let found = who_is_in(&mut lab).find_name(name);
        assert_eq!(found, NameMatch::Many(both.clone()));
    }
}

#[test]
fn aliases_are_set_and_removed_by_exactly_who_may_rename() {
    use core_base::register::Name;
    use core_gate::core_body::part_b::people::{
        BIND_COMPANION, BindCompanionArgs, EDIT_ALIASES, EditAliasesArgs, UNBIND_COMPANION,
        UnbindCompanionArgs,
    };
    use core_gate_read::carry::words::DIRECT_ONLY;
    use core_pack_api::InnerCall;

    const CALLER_PACK: Name = Name::new("alias_caller");
    const CALLER_VERB: Name = Name::new("alias_caller.run");
    let mut caller_decl = declared(CALLER_PACK, &[CALLER_VERB]);
    caller_decl.runs_caller_program = vec![CALLER_VERB];
    let caller_pack = pack_of(caller_decl, |run| {
        let (verb, frame): (String, Vec<u8>) = run.args();
        let inner = match run
            .core
            .call_as_caller(&Name::parse(&verb).unwrap(), &frame)
        {
            InnerCall::Done(out) => Inner::Done(out),
            InnerCall::Refused(r) => Inner::Refused(r.word),
            _ => Inner::Other,
        };
        Ok(says(&inner))
    });

    let mut lab = Lab::open(Rooting::Rooted, vec![probe(), caller_pack]);
    let mika = lab.let_in("Mika", &[EDIT_ALIASES, RELAY, CALLER_VERB]);
    let otto = lab.let_in("Otto", &[EDIT_ALIASES, RELAY]);
    let [pip, echo] = ["Pip", "Echo"].map(|name| lab.let_in_agent(name, &[EDIT_ALIASES, RELAY]));
    lab.give(core_decls::grant::pack_holder(&PROBE), &[EDIT_ALIASES]);
    lab.give(
        core_decls::grant::pack_holder(&CALLER_PACK),
        &[EDIT_ALIASES],
    );
    // Even an Admin role plus an explicit `people.edit_aliases` Grant confers no authority over another person.
    lab.owner(
        GIVE,
        &Give::new(
            mika.holder(),
            Some(roles::ADMIN),
            [].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        ),
    );
    done(lab.call(
        OWNER,
        BIND_COMPANION,
        &BindCompanionArgs {
            agent: pip.person,
            behind: mika.person,
        },
    ));

    let edit =
        |lab: &mut Lab, who: Option<&Device>, person: PersonId, add: &[&str], remove: &[&str]| {
            lab.call(
                who,
                EDIT_ALIASES,
                &EditAliasesArgs {
                    person,
                    add: add.iter().map(|s| (*s).to_string()).collect(),
                    remove: remove.iter().map(|s| (*s).to_string()).collect(),
                },
            )
        };
    let aliases_of = |lab: &mut Lab, person: PersonId| -> Vec<String> {
        who_is_in(lab)
            .aliases
            .into_iter()
            .filter_map(|(id, a)| (id == person).then_some(a))
            .collect()
    };
    let label_of = |lab: &mut Lab, person: PersonId| -> String {
        who_is_in(lab)
            .labels
            .into_iter()
            .find_map(|(id, l)| (id == person).then_some(l))
            .unwrap()
    };

    // 1. Person itself directly (human and agent): stands on Basis::Itself (empty `under`), keeps shown name.
    let self_human = done(edit(&mut lab, Some(&mika), mika.person, &["Mimi"], &[])).1;
    assert!(self_human.under.is_empty(), "stands on the person alone");
    assert_eq!(label_of(&mut lab, mika.person), "Mika");
    assert_eq!(aliases_of(&mut lab, mika.person), vec!["Mimi"]);
    done(edit(&mut lab, Some(&mika), mika.person, &[], &["Mimi"]));
    assert!(aliases_of(&mut lab, mika.person).is_empty());

    let self_agent = done(edit(&mut lab, Some(&pip), pip.person, &["Pippin"], &[])).1;
    assert!(self_agent.under.is_empty(), "stands on the agent alone");
    assert_eq!(label_of(&mut lab, pip.person), "Pip");
    assert_eq!(aliases_of(&mut lab, pip.person), vec!["Pippin"]);

    // 2. Agent by the person behind it: stands on Basis::Itself, can add and remove (including former spellings).
    done(rename(&mut lab, Some(&mika), pip.person, "Scout"));
    assert_eq!(aliases_of(&mut lab, pip.person), vec!["Pip", "Pippin"]);
    let by_behind = done(edit(&mut lab, Some(&mika), pip.person, &["Pips"], &["Pip"])).1;
    assert!(by_behind.under.is_empty(), "stands on the person behind it");
    assert_eq!(label_of(&mut lab, pip.person), "Scout");
    assert_eq!(aliases_of(&mut lab, pip.person), vec!["Pippin", "Pips"]);

    // 3. Anybody else by a proved Owner directly: stands on the Owner Grant, keeps shown name.
    let by_owner = done(edit(&mut lab, OWNER, echo.person, &["Ech"], &[])).1;
    assert_eq!(by_owner.under, [lab.owner_grant().0]);
    assert_eq!(label_of(&mut lab, echo.person), "Echo");
    assert_eq!(aliases_of(&mut lab, echo.person), vec!["Ech"]);
    done(edit(&mut lab, OWNER, echo.person, &[], &["Ech"]));
    assert!(aliases_of(&mut lab, echo.person).is_empty());

    // JSON form round-trips with optional `add` and `remove` defaulting to `[]`.
    let add_only: EditAliasesArgs =
        serde_json::from_value(serde_json::json!({"person": echo.person, "add": ["Ec"]})).unwrap();
    assert_eq!(add_only.add, vec!["Ec"]);
    assert!(add_only.remove.is_empty());
    let remove_only: EditAliasesArgs =
        serde_json::from_value(serde_json::json!({"person": echo.person, "remove": ["Ec"]}))
            .unwrap();
    assert!(remove_only.add.is_empty());
    assert_eq!(remove_only.remove, vec!["Ec"]);

    // 4. Refused for another member (even with Admin + explicit EDIT_ALIASES Grant).
    assert_eq!(
        refused(edit(&mut lab, Some(&otto), echo.person, &["Hijacked"], &[])).word,
        MISSING_POWER
    );
    assert_eq!(
        refused(edit(&mut lab, Some(&mika), echo.person, &["Hijacked"], &[])).word,
        MISSING_POWER
    );
    assert_eq!(
        refused(edit(&mut lab, Some(&pip), echo.person, &["Hijacked"], &[])).word,
        MISSING_POWER
    );

    // 5. Refused for a carried actor (`call_for`), even by the Owner or the person behind the agent.
    let echo_args = EditAliasesArgs {
        person: echo.person,
        add: vec!["Carried".into()],
        remove: Vec::new(),
    };
    let pip_args = EditAliasesArgs {
        person: pip.person,
        add: vec!["Carried".into()],
        remove: Vec::new(),
    };
    assert_eq!(
        refused(lab.call_for(&pip, echo.holder(), EDIT_ALIASES, &echo_args)).word,
        MISSING_POWER
    );
    assert_eq!(
        refused(lab.call_for(OWNER, echo.holder(), EDIT_ALIASES, &echo_args)).word,
        MISSING_POWER
    );
    assert_eq!(
        refused(lab.call_for(&mika, pip.holder(), EDIT_ALIASES, &pip_args)).word,
        MISSING_POWER
    );

    // 6. Refused for a call a pack makes (both `call_verb` and `runs_caller_program` `call_as_caller`).
    let mika_self = EditAliasesArgs {
        person: mika.person,
        add: vec!["PackSet".into()],
        remove: Vec::new(),
    };
    assert_eq!(
        lab.through_a_pack(OWNER, EDIT_ALIASES, &echo_args),
        Inner::Refused(MISSING_POWER)
    );
    assert_eq!(
        lab.through_a_pack(&mika, EDIT_ALIASES, &mika_self),
        Inner::Refused(MISSING_POWER)
    );
    assert_eq!(
        lab.through_a_pack(&pip, EDIT_ALIASES, &pip_args),
        Inner::Refused(MISSING_POWER)
    );
    let owner_frame = lab.frame(&EDIT_ALIASES, encode(&echo_args), vault_place());
    let via_program: Inner = lab.read(
        OWNER,
        CALLER_VERB,
        &(EDIT_ALIASES.as_str().to_string(), owner_frame),
    );
    assert_eq!(via_program, Inner::Refused(DIRECT_ONLY));

    // 7. Refused for a machine key, and refused for Mika once Pip is unbound.
    let frame = lab.frame(&EDIT_ALIASES, encode(&echo_args), vault_place());
    let mut by_machine = lab.request(EDIT_ALIASES, frame, vault_place());
    let t = lab.next();
    by_machine.presented = lab.gate.present_machine_key(by_machine.call, t).unwrap();
    assert_eq!(refused(lab.gate.call(by_machine, t)).word, MISSING_POWER);

    done(lab.call(
        OWNER,
        UNBIND_COMPANION,
        &UnbindCompanionArgs { agent: pip.person },
    ));
    assert_eq!(
        refused(edit(
            &mut lab,
            Some(&mika),
            pip.person,
            &["AfterUnbind"],
            &[]
        ))
        .word,
        MISSING_POWER
    );

    // 8. Taking the Owner's name as an alias confers no power.
    done(edit(&mut lab, Some(&pip), pip.person, &["Ann"], &[]));
    assert_eq!(
        refused(edit(&mut lab, Some(&pip), echo.person, &["Hijacked"], &[])).word,
        MISSING_POWER
    );
    assert!(aliases_of(&mut lab, echo.person).is_empty());
}

#[test]
fn a_store_written_before_aliases_opens_with_its_names_and_former_spellings() {
    use core_base::fingerprint::Id;
    use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
    use core_pack_api::{READ_ROSTER, ScopeRoster, ScopeRosterMember, ScopeRosterQuery};
    use core_rows::scope::Window;

    let mut lab = Lab::rooted();
    let pip = lab.let_in_agent("Pip", &[powers::READ]);
    let vera = lab.let_in("Vera", &[powers::READ]);
    // Write a pre-row rename (creating `alias.0 = "Pip"`, shown name `"Scout"`) and leave Vera untouched.
    done(rename(&mut lab, OWNER, pip.person, "Scout"));
    let room: Id = decode(&done(lab.call_at(OWNER, MAKE_ROOM, &Nothing, vault_place())).0);
    for person in [pip.person, vera.person] {
        done(lab.call_at(
            OWNER,
            ADD_TO_ROOM,
            &RoomAdd {
                room,
                who: person.0,
                history: History::Full,
                role: None,
            },
            vault_place(),
        ));
    }
    let before = who_is_in(&mut lab);

    // Close and reopen the real on-disk store.
    let mut lab = lab.reopen();
    let after = who_is_in(&mut lab);
    assert_eq!(after, before);
    assert!(after.labels.contains(&(pip.person, "Scout".to_string())));
    assert!(after.labels.contains(&(vera.person, "Vera".to_string())));
    assert_eq!(after.aliases, vec![(pip.person, "Pip".to_string())]);

    // `scope.read_roster` with `labels: true` surfaces both shown names and former spellings.
    let roster: Option<ScopeRoster> = decode(
        &done(lab.call_at(
            &vera,
            READ_ROSTER,
            &ScopeRosterQuery {
                of: room,
                within: Window::ALWAYS,
                labels: true,
            },
            vault_place(),
        ))
        .0,
    );
    let roster = roster.expect("room roster seen");
    assert_eq!(
        roster.member(&pip.person.0).unwrap().label.as_deref(),
        Some("Scout")
    );
    assert_eq!(roster.aliases, vec![(pip.person.0, "Pip".to_string())]);

    // Wire compatibility: a pre-row pack decoding `Option<ScopeRoster>` without `aliases` still
    // reads new core bytes, and the new `ScopeRoster` still reads pre-row bytes lacking `aliases`.
    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct OldScopeRoster {
        of: Id,
        private_thread: bool,
        members: Vec<ScopeRosterMember>,
    }
    let new_bytes = encode(&Some(roster.clone()));
    let old_read: Option<OldScopeRoster> = postcard::from_bytes(&new_bytes).unwrap();
    let old_read = old_read.expect("pre-row pack decodes new roster answer");
    assert_eq!(old_read.of, roster.of);
    assert_eq!(old_read.private_thread, roster.private_thread);
    assert_eq!(old_read.members, roster.members);

    let old_bytes = encode(&Some(old_read));
    let new_read: Option<ScopeRoster> = postcard::from_bytes(&old_bytes).unwrap();
    let new_read = new_read.expect("new pack decodes pre-row roster answer");
    assert_eq!(new_read.members, roster.members);
    assert!(new_read.aliases.is_empty());
}

/// The owner's ruling of 30 Dec 2026 ("everything owner only is owner grant"): renaming ANOTHER person is the Owner's
/// by structure and anyone's an Owner gives `people.rename_others` to, a person or an agent. The rename stands on that
/// Grant (its receipt cites it), replicates to a peer, and ends with the Grant: once it is taken back, the same call is
/// refused again. A Grant of the verb's own power, or the Admin role, still gives nothing over another person.
#[test]
fn a_holder_of_people_rename_others_renames_another_person() {
    use core_gate::core_body::part_b::grant::TAKE_BACK;
    use core_grant::fold::TakeBack;
    use core_people::person::RENAME_OTHERS;
    let mut lab = Lab::rooted();
    let pip = lab.let_in_agent("Pip", &[RENAME]);
    let vera = lab.let_in("Vera", &[powers::READ]);
    let cora = lab.let_in_agent("Cora", &[powers::READ]);
    let mut peer = lab.pair();
    not_echoed(rename(&mut lab, &vera, pip.person, "Scout"));
    not_echoed(rename(&mut lab, &cora, vera.person, "Vee"));

    let for_vera = lab.give(vera.holder(), &[RENAME_OTHERS]);
    let (_, receipt) = done(rename(&mut lab, &vera, pip.person, "Scout"));
    assert_eq!(
        receipt.under,
        [for_vera.0],
        "it stands on the Grant an Owner gave"
    );
    let for_cora = lab.give(cora.holder(), &[RENAME_OTHERS]);
    done(rename(&mut lab, &cora, vera.person, "Vee"));
    let after = who_is_in(&mut lab);
    assert!(after.labels.contains(&(pip.person, "Scout".to_string())));
    assert!(after.labels.contains(&(vera.person, "Vee".to_string())));
    lab.exchange(&mut peer);
    let there = call_on(&mut peer, &vera, READ, &(), lab.clock + 1);
    assert_eq!(
        decode::<WhoIsIn>(&done(there).0),
        after,
        "the peer takes the renames"
    );

    lab.owner(TAKE_BACK, &TakeBack { grant: for_cora });
    not_echoed(rename(&mut lab, &cora, vera.person, "Vera"));
    let _ = for_vera;
}

#[track_caller]
fn not_echoed(answer: CallAnswer) {
    assert_eq!(refused(answer).word, MISSING_POWER);
}
