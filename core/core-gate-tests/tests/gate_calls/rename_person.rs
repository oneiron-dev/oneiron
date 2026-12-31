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

/// Runs `checkin.write_mode_row` through the Gate, settling Check-in's `SECURITY_CONTROL_OFF` ask
/// with the Owner's once-approval when held, and returns `Ok(receipt)` when applied or `Err(word)`
/// when refused by `write_mode_row` or the door.
fn run_mode_change<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    change: &core_gate::core_body::part_b::checkin::ModeChange,
    place: core_rows::scope::Place,
) -> Result<core_gate::Receipt, core_base::register::Name> {
    use core_checkin::Reply;
    use core_gate::core_body::part_b::checkin::WRITE_MODE_ROW;
    use core_gate::types::ReceiptEnd;
    match lab.call_at(who, WRITE_MODE_ROW, change, place) {
        CallAnswer::Done { receipt, .. } => Ok(receipt),
        CallAnswer::Refused { refusal, .. } => Err(refusal.word),
        CallAnswer::Held { held, receipt } => {
            done(lab.answer(OWNER, held, Reply::ApproveOnce));
            let report = lab.tick();
            if let Some(found) = report.receipts.into_iter().find(|r| r.call == receipt.call) {
                return match found.end {
                    ReceiptEnd::Applied => Ok(found),
                    ReceiptEnd::Refused => Err(found.word.expect("refused receipt carries word")),
                    other => panic!("unexpected receipt end: {other:?}"),
                };
            }
            if let Some(err) = report.refused.into_iter().next() {
                return Err(err.word);
            }
            panic!("held write_mode_row neither applied nor refused on tick");
        }
    }
}

/// Gate-level end-to-end proof of the mode-row Grant powers (`checkin.loosen_guard` and
/// `checkin.write_policy_row`): without the Grant both are refused, with `checkin.loosen_guard`
/// an agent writes and clears a single-place loosening row (still never the vault), and with
/// `checkin.write_policy_row` a person writes and clears a policy holder's row.
#[test]
fn a_holder_of_the_mode_row_powers_writes_what_was_the_owners_alone() {
    use core_checkin::{
        Author, Mode, ModeRow, Subject, Whom, classes, effects, mode_row_id, read_mode_rows,
        words as checkin_words,
    };
    use core_gate::core_body::part_b::checkin::ModeChange;

    let mut lab = Lab::rooted();
    let (_, proj_place) = lab.start_project("mode-powers", None);
    let bob = lab.let_in("Bob", &[powers::WRITE_MODE_ROW]);
    let cora = lab.let_in_agent("Cora", &[powers::WRITE_MODE_ROW]);

    let loosen_row = ModeRow {
        id: mode_row_id(
            &Subject::Effect(effects::ERASE),
            &Reach::At(proj_place),
            &Whom::Everyone,
            &Author::OwnerLoosening(cora.person),
        ),
        about: Subject::Effect(effects::ERASE),
        at: Reach::At(proj_place),
        whom: Whom::Everyone,
        mode: Mode::AskWhenUnsure,
        author: Author::OwnerLoosening(cora.person),
    };
    assert_eq!(
        run_mode_change(
            &mut lab,
            &cora,
            &ModeChange::Put(loosen_row.clone()),
            proj_place
        )
        .unwrap_err(),
        checkin_words::OWNER_ONLY
    );
    lab.give(cora.holder(), &[core_checkin::powers::LOOSEN_GUARD]);
    run_mode_change(
        &mut lab,
        &cora,
        &ModeChange::Put(loosen_row.clone()),
        proj_place,
    )
    .expect("holder of checkin.loosen_guard writes a single-place loosening row");
    assert!(
        read_mode_rows(&lab.rows())
            .rows
            .iter()
            .any(|r| r.id == loosen_row.id)
    );
    run_mode_change(
        &mut lab,
        &cora,
        &ModeChange::Clear(loosen_row.id),
        proj_place,
    )
    .expect("holder of checkin.loosen_guard clears a single-place loosening row");

    let vault_loosen = ModeRow {
        id: mode_row_id(
            &Subject::Effect(effects::ERASE),
            &Reach::Vault,
            &Whom::Everyone,
            &Author::OwnerLoosening(cora.person),
        ),
        about: Subject::Effect(effects::ERASE),
        at: Reach::Vault,
        whom: Whom::Everyone,
        mode: Mode::AskWhenUnsure,
        author: Author::OwnerLoosening(cora.person),
    };
    assert_eq!(
        run_mode_change(
            &mut lab,
            &cora,
            &ModeChange::Put(vault_loosen),
            vault_place()
        )
        .unwrap_err(),
        checkin_words::NEVER_THE_VAULT
    );

    let policy_row = ModeRow {
        id: mode_row_id(
            &Subject::Class(classes::OUTBOUND_SEND),
            &Reach::At(proj_place),
            &Whom::Everyone,
            &Author::PolicyHolder(bob.person),
        ),
        about: Subject::Class(classes::OUTBOUND_SEND),
        at: Reach::At(proj_place),
        whom: Whom::Everyone,
        mode: Mode::AlwaysAsk,
        author: Author::PolicyHolder(bob.person),
    };
    assert_eq!(
        run_mode_change(
            &mut lab,
            &bob,
            &ModeChange::Put(policy_row.clone()),
            proj_place
        )
        .unwrap_err(),
        checkin_words::NOT_A_POLICY_HOLDER
    );
    lab.give(bob.holder(), &[core_checkin::powers::WRITE_POLICY_ROW]);
    run_mode_change(
        &mut lab,
        &bob,
        &ModeChange::Put(policy_row.clone()),
        proj_place,
    )
    .expect("holder of checkin.write_policy_row writes a policy holder row");
    run_mode_change(
        &mut lab,
        &bob,
        &ModeChange::Clear(policy_row.id),
        proj_place,
    )
    .expect("holder of checkin.write_policy_row clears a policy holder row");
}

/// Finding 1 regression: `caller_holds_power` non-act-power branch MUST enforce S19 agent-grant
/// pause on both directly paused Grants and live Delegate Grants whose Delegate parent Grant is
/// paused, across all four non-act callers (`grant.who_may` / `grant.give`, `line.spend` /
/// `line.billing`, `checkin.write_mode_row` / `checkin.loosen_guard` + `checkin.write_policy_row`,
/// and `people.rename` / `people.rename_others`).
#[test]
fn grant_fix_hold_paused_non_act_grant_and_delegate_parent_are_refused() {
    use core_base::register::Name;
    use core_checkin::{
        Author, Mode, ModeRow, Subject, Whom, classes, effects, mode_row_id, words as checkin_words,
    };
    use core_decls::grant::Holder;
    use core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    use core_decls::setting::Value;
    use core_gate::core_body::part_b::act_switch::{WHO_MAY, WhoMayAnswer, WhoMayArgs};
    use core_gate::core_body::part_b::checkin::ModeChange;
    use core_gate::core_body::part_b::grant::RESUME;
    use core_gate::core_body::part_b::line::{OPEN, SPEND, SpendAsk, SpendPage};
    use core_gate::meter::{Mode as MeterMode, Quote};
    use core_grant::words::PAUSED;
    use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
    use core_people::person::RENAME_OTHERS;
    use core_rows::scope::Moment;

    use core_base::fingerprint::Id;
    use core_gate::meter::{Restriction, Scope as MeterScope};
    use core_pack_api::{ActInput, SigningAct};
    use core_rows::store::{Batch, Draft, View};

    const METER_PACK: Name = Name::new("meter_pause_probe");
    const METER_BUY: Name = Name::new("meter_pause_probe.buy");
    const METER_PLAN: Name = Name::new("meter_pause_probe.plan");
    const METER_POLICY: Name = Name::new("meter_pause_probe.policy");
    const METER_UNIT: Name = Name::new("meter_pause_probe.cents");
    const FROM: Moment = Moment(1_000);
    const UNTIL: Moment = Moment(1_000_000);

    let mut meter_decl = declared(METER_PACK, &[]);
    meter_decl.verbs = vec![
        writes(&METER_PACK, &METER_BUY),
        writes(&METER_PACK, &METER_PLAN),
    ];
    meter_decl.kinds = vec![table(&METER_POLICY)];
    let meter_pack = pack_of(meter_decl, |run| {
        let mut answer = says(&());
        if *run.verb == METER_PLAN {
            let args = decode::<ActInput>(run.input).args;
            let row = Draft::new(item(&METER_POLICY), METER_POLICY, run.cx.place, args);
            answer.batch = Batch::new().put(row);
        }
        Ok(answer)
    });

    let mut lab = Lab::with_packs(vec![meter_pack]);
    let pause_ms: u64 = 10_000;
    lab.set(
        AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
        Value::Int(pause_ms as i64),
    );
    let (_, proj_place) = lab.start_project("pause-proj", None);

    // Seed a budget policy row and record one Owner spend entry on a vault line so `line.spend`
    // distinguishes full-line billing visibility from narrowed self-only visibility.
    let signed = SigningAct {
        act: id("pause-spend-authority"),
        who: Holder::person(lab.owner),
        at: FROM,
    };
    let (any, anyone) = (None::<&str>, None::<Id>);
    let line_tuple = ("recording", lab.owner.0, UnitClass::Cash, METER_UNIT);
    let scope = (line_tuple, vault_place(), any, anyone, anyone, any, any);
    let windows = vec![("window", FROM, UNTIL, 30u64)];
    let price = Some((1_000u64, 1u64));
    let limit = (
        scope,
        Vec::<String>::new(),
        lab.owner.0,
        2u8,
        FROM,
        UNTIL,
        "UTC",
        windows,
        30u64,
        price,
        Some(5u32),
        id("pause-spend-perm"),
    );
    let change = (
        "plan",
        vault_place(),
        3u64,
        None::<Id>,
        "policy",
        FROM,
        vec![limit],
    );
    let plan = vec![(signed, change)];
    done(lab.call_at(OWNER, METER_PLAN, &plan, vault_place()));
    let policy_version = lab.rows().get(&item(&METER_POLICY)).unwrap().version();

    let unit = Unit::new(UnitClass::Cash, METER_UNIT);
    let spec = LineSpec {
        payer: lab.owner.0,
        unit: unit.clone(),
        place: vault_place(),
        issuer: Some(lab.machine()),
    };
    let line: LineId = lab.read(OWNER, OPEN, &spec);
    {
        let frame = lab.frame(&METER_BUY, encode(&()), vault_place());
        let mut req = lab.request(METER_BUY, frame, vault_place());
        let hold = HoldRequest {
            line,
            amount: 10,
            unit,
            held_for: HeldFor::Act(req.call.0),
        };
        let quote = Quote {
            request: IssuerRequest {
                issuer: lab.machine(),
                generation: 1,
                hold,
            },
            effect: id("pause-spend-effect"),
            client: lab.machine(),
            person: lab.owner.0,
            provider: "recording".into(),
            account: "shared".into(),
            parents: Vec::new(),
            mode: MeterMode::Measured,
            quantum_ms: 1_000,
            units: 1,
            restrictions: vec![Restriction {
                scope: MeterScope::Provider,
                row: item(&METER_POLICY),
                version: policy_version,
                cap: 30,
            }],
        };
        let t = lab.next();
        req.presented = lab.proof(OWNER, req.call, t);
        let lease = lab.gate.reserve_metered(&req, &quote, t).unwrap();
        done(lab.gate.call_metered(req, &quote, &lease, t));
    }

    let other = lab.let_in("Other", &[powers::READ]);
    let direct_agent = lab.let_in_agent("DirectAgent", &[]);
    let parent_agent = lab.let_in_agent("ParentAgent", &[]);
    let child_agent = lab.let_in_agent("ChildAgent", &[]);
    let owner_holder = Holder::person(lab.owner);

    let priv_powers = [
        powers::GIVE,
        powers::BILLING,
        core_checkin::powers::LOOSEN_GUARD,
        core_checkin::powers::WRITE_POLICY_ROW,
        RENAME_OTHERS,
    ];
    let verb_powers = [powers::READ, SPEND, powers::WRITE_MODE_ROW, RENAME];

    let sees_owner_in_who_may = |lab: &mut Lab, who: &Device| -> bool {
        let ans: WhoMayAnswer = decode(&done(lab.call(who, WHO_MAY, &WhoMayArgs { verb: None })).0);
        ans.acts
            .iter()
            .any(|a| a.holders.iter().any(|h| h.holder == owner_holder))
    };
    let spend_entries = |lab: &mut Lab, who: &Device| -> usize {
        let ask = SpendAsk {
            line,
            from: FROM,
            to: UNTIL,
            under: None,
            after: None,
            size: 50,
        };
        let page: SpendPage = decode(&done(lab.call(who, SPEND, &ask)).0);
        page.entries.len()
    };
    let make_loosen = |who: PersonId| ModeRow {
        id: mode_row_id(
            &Subject::Effect(effects::ERASE),
            &Reach::At(proj_place),
            &Whom::Everyone,
            &Author::OwnerLoosening(who),
        ),
        about: Subject::Effect(effects::ERASE),
        at: Reach::At(proj_place),
        whom: Whom::Everyone,
        mode: Mode::AskWhenUnsure,
        author: Author::OwnerLoosening(who),
    };
    let make_policy = |who: PersonId| ModeRow {
        id: mode_row_id(
            &Subject::Class(classes::OUTBOUND_SEND),
            &Reach::At(proj_place),
            &Whom::Everyone,
            &Author::PolicyHolder(who),
        ),
        about: Subject::Class(classes::OUTBOUND_SEND),
        at: Reach::At(proj_place),
        whom: Whom::Everyone,
        mode: Mode::AlwaysAsk,
        author: Author::PolicyHolder(who),
    };

    // --- Part A: Directly paused privileged Grants with a separate fresh live verb Grant ---
    let _direct_priv = lab.give(direct_agent.holder(), &priv_powers);
    let direct_verbs_initial = lab.give(direct_agent.holder(), &verb_powers);
    assert!(
        sees_owner_in_who_may(&mut lab, &direct_agent),
        "live grant.give lets direct_agent see every holder in grant.who_may"
    );
    assert!(
        spend_entries(&mut lab, &direct_agent) >= 1,
        "live line.billing lets direct_agent see Owner spend entries"
    );
    let direct_loosen = make_loosen(direct_agent.person);
    let direct_policy = make_policy(direct_agent.person);
    run_mode_change(
        &mut lab,
        &direct_agent,
        &ModeChange::Put(direct_loosen.clone()),
        proj_place,
    )
    .expect("live checkin.loosen_guard lands");
    run_mode_change(
        &mut lab,
        &direct_agent,
        &ModeChange::Clear(direct_loosen.id),
        proj_place,
    )
    .expect("clear after live check");
    run_mode_change(
        &mut lab,
        &direct_agent,
        &ModeChange::Put(direct_policy.clone()),
        proj_place,
    )
    .expect("live checkin.write_policy_row lands");
    run_mode_change(
        &mut lab,
        &direct_agent,
        &ModeChange::Clear(direct_policy.id),
        proj_place,
    )
    .expect("clear policy after live check");
    done(rename(&mut lab, &direct_agent, other.person, "OtherLive"));

    // Advance past pause_ms so direct_agent's privileged Grant pauses, then replace its old
    // verb Grant with a fresh live verb Grant so Gate verb judgement deterministically uses the
    // live verb Grant and reaches each core body's `caller_holds_power` check.
    lab.later(pause_ms + 5_000);
    lab.take_back(direct_verbs_initial);
    let _direct_verbs_fresh = lab.give(direct_agent.holder(), &verb_powers);

    assert!(
        !sees_owner_in_who_may(&mut lab, &direct_agent),
        "paused grant.give MUST NOT grant full-vault grant.who_may visibility"
    );
    assert_eq!(
        spend_entries(&mut lab, &direct_agent),
        0,
        "paused line.billing MUST NOT reveal Owner spend entries on line.spend"
    );
    assert_eq!(
        run_mode_change(
            &mut lab,
            &direct_agent,
            &ModeChange::Put(direct_loosen.clone()),
            proj_place
        )
        .unwrap_err(),
        checkin_words::OWNER_ONLY,
        "paused checkin.loosen_guard MUST be refused on checkin.write_mode_row"
    );
    assert_eq!(
        run_mode_change(
            &mut lab,
            &direct_agent,
            &ModeChange::Put(direct_policy.clone()),
            proj_place
        )
        .unwrap_err(),
        checkin_words::NOT_A_POLICY_HOLDER,
        "paused checkin.write_policy_row MUST be refused on checkin.write_mode_row"
    );
    assert_eq!(
        refused(rename(
            &mut lab,
            &direct_agent,
            other.person,
            "PausedDirect"
        ))
        .word,
        PAUSED,
        "paused people.rename_others MUST be refused on people.rename"
    );

    // --- Part B: Live Delegate Grant whose Delegate parent Grant is paused ---
    // Allow `parent_agent` to execute its one-time delegation at `vault_place()` by explicitly
    // loosening `WORLD_WIDENING` at `Reach::At(vault_place())` and setting `WIDEN_OTHERS_GRANT`
    // to `NeverAsk` for `parent_agent`, then clearing the loosening row once delegated.
    let widen_loosen = ModeRow {
        id: mode_row_id(
            &Subject::Effect(effects::WORLD_WIDENING),
            &Reach::At(vault_place()),
            &Whom::Person(parent_agent.person),
            &Author::OwnerLoosening(lab.owner),
        ),
        about: Subject::Effect(effects::WORLD_WIDENING),
        at: Reach::At(vault_place()),
        whom: Whom::Person(parent_agent.person),
        mode: Mode::NeverAsk,
        author: Author::OwnerLoosening(lab.owner),
    };
    run_mode_change(
        &mut lab,
        OWNER,
        &ModeChange::Put(widen_loosen.clone()),
        vault_place(),
    )
    .expect("Owner loosens WORLD_WIDENING for parent_agent delegation");
    lab.mode(
        Whom::Person(parent_agent.person),
        Subject::Class(classes::WIDEN_OTHERS_GRANT),
        Mode::NeverAsk,
    );
    let parent_priv = lab.give(parent_agent.holder(), &priv_powers);
    let del_give = Give::new(
        child_agent.holder(),
        None,
        priv_powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Delegate {
            ends: Moment(lab.clock + 1_000_000),
        },
    );
    let give_ans = lab.call(&parent_agent, GIVE, &del_give);
    let child_del = granted(&lab.settled(give_ans));
    run_mode_change(
        &mut lab,
        OWNER,
        &ModeChange::Clear(widen_loosen.id),
        vault_place(),
    )
    .expect("clear temporary WORLD_WIDENING loosening");
    assert_eq!(
        lab.gate
            .folded
            .grant
            .grant(&child_del)
            .expect("child delegate grant")
            .0
            .parent,
        Some(parent_priv),
        "child delegate grant must link to parent_priv"
    );

    // Let BOTH parent_priv and child_del go unused past pause_ms.
    lab.later(pause_ms + 5_000);
    // Resume ONLY child_del (leaf is fresh & unpaused, while Delegate parent `parent_priv` stays paused)
    // and give child_agent a fresh live verb Grant.
    lab.owner(RESUME, &child_del);
    let _child_verbs_fresh = lab.give(child_agent.holder(), &verb_powers);

    let child_loosen = make_loosen(child_agent.person);
    let child_policy = make_policy(child_agent.person);
    assert!(
        !sees_owner_in_who_may(&mut lab, &child_agent),
        "Delegate grant with paused parent MUST NOT grant full-vault grant.who_may visibility"
    );
    assert_eq!(
        spend_entries(&mut lab, &child_agent),
        0,
        "Delegate grant with paused parent MUST NOT reveal Owner spend entries"
    );
    assert_eq!(
        run_mode_change(
            &mut lab,
            &child_agent,
            &ModeChange::Put(child_loosen.clone()),
            proj_place
        )
        .unwrap_err(),
        checkin_words::OWNER_ONLY,
        "Delegate checkin.loosen_guard with paused parent MUST be refused"
    );
    assert_eq!(
        run_mode_change(
            &mut lab,
            &child_agent,
            &ModeChange::Put(child_policy.clone()),
            proj_place
        )
        .unwrap_err(),
        checkin_words::NOT_A_POLICY_HOLDER,
        "Delegate checkin.write_policy_row with paused parent MUST be refused"
    );
    assert_eq!(
        refused(rename(&mut lab, &child_agent, other.person, "PausedParent")).word,
        PAUSED,
        "Delegate people.rename_others with paused parent MUST be refused"
    );

    // Resuming `parent_priv` immediately restores child_agent's delegated access across all paths.
    lab.owner(RESUME, &parent_priv);
    assert!(sees_owner_in_who_may(&mut lab, &child_agent));
    assert!(spend_entries(&mut lab, &child_agent) >= 1);
    run_mode_change(
        &mut lab,
        &child_agent,
        &ModeChange::Put(child_loosen.clone()),
        proj_place,
    )
    .expect("resumed parent restores delegated checkin.loosen_guard");
    run_mode_change(
        &mut lab,
        &child_agent,
        &ModeChange::Put(child_policy.clone()),
        proj_place,
    )
    .expect("resumed parent restores delegated checkin.write_policy_row");
    done(rename(
        &mut lab,
        &child_agent,
        other.person,
        "ResumedParent",
    ));
}

/// Finding 2 regression: `checkin.loosen_guard` MUST NOT be conflated with `Changer.is_owner`:
/// a non-Owner holding ONLY `checkin.loosen_guard` can write/clear single-place
/// `Author::OwnerLoosening` rows and is STRICTLY REFUSED writing any `Author::PolicyHolder` row,
/// clearing any `PolicyHolder` / `Parent` / `Itself` / `StopAsking` row, or loosening an
/// `Author::Parent` row, while a holder of `checkin.write_policy_row` still writes & clears
/// `Author::PolicyHolder` rows cleanly.
#[test]
fn grant_fix_hold_loosen_guard_cannot_write_policy_holder_or_clear_other_mode_rows() {
    use core_base::register::Name;
    use core_checkin::{
        Author, Mode, ModeRow, Reply, Subject, Whom, classes, effects, mode_row_id, read_mode_rows,
        words as checkin_words,
    };
    use core_gate::core_body::part_b::checkin::ModeChange;

    const MODE_PROBE: Name = Name::new("mode_probe");
    const MODE_ACT: Name = Name::new("mode_probe.act");
    let mut probe_decl = declared(MODE_PROBE, &[]);
    probe_decl.verbs = vec![writes(&MODE_PROBE, &MODE_ACT)];
    let probe_pack = pack_of(probe_decl, |_| Ok(says(&())));

    let mut lab = Lab::with_packs(vec![probe_pack]);
    let (_, proj_place) = lab.start_project("loosen-isolation", None);

    let loosener = lab.let_in(
        "Loosener",
        &[powers::WRITE_MODE_ROW, core_checkin::powers::LOOSEN_GUARD],
    );
    let loosener_agent = lab.let_in_agent(
        "LoosenerAgent",
        &[powers::WRITE_MODE_ROW, core_checkin::powers::LOOSEN_GUARD],
    );
    let child = lab.let_in_agent("Child", &[]);
    let member = lab.let_in("Member", &[powers::WRITE_MODE_ROW, MODE_ACT]);
    let policy_holder = lab.let_in(
        "PolicyHolder",
        &[
            powers::WRITE_MODE_ROW,
            core_checkin::powers::WRITE_POLICY_ROW,
        ],
    );

    // Make `loosener` the grantor of `child` (`parent_of` contains `child`), then revoke GIVE so
    // `loosener` holds ONLY `WRITE_MODE_ROW` + `LOOSEN_GUARD` (never `policy_holder` or `is_owner`).
    let temp_give = lab.give(loosener.holder(), &[powers::GIVE, powers::READ]);
    let give_ans = lab.call(&loosener, GIVE, &grant_of(child.holder(), &[powers::READ]));
    lab.settled(give_ans);
    lab.take_back(temp_give);

    // Seed one row of each author kind we must guard against `checkin.loosen_guard`:
    // 1. Author::PolicyHolder (Owner)
    let owner_policy = ModeRow {
        id: mode_row_id(
            &Subject::Class(classes::OUTBOUND_SEND),
            &Reach::Vault,
            &Whom::Everyone,
            &Author::PolicyHolder(lab.owner),
        ),
        about: Subject::Class(classes::OUTBOUND_SEND),
        at: Reach::Vault,
        whom: Whom::Everyone,
        mode: Mode::AlwaysAsk,
        author: Author::PolicyHolder(lab.owner),
    };
    run_mode_change(
        &mut lab,
        OWNER,
        &ModeChange::Put(owner_policy.clone()),
        vault_place(),
    )
    .expect("Owner seeds PolicyHolder row");

    // 2. Author::Parent (loosener narrowing child)
    let parent_row = ModeRow {
        id: mode_row_id(
            &Subject::Class(classes::OUTBOUND_SEND),
            &Reach::Vault,
            &Whom::Person(child.person),
            &Author::Parent(loosener.person),
        ),
        about: Subject::Class(classes::OUTBOUND_SEND),
        at: Reach::Vault,
        whom: Whom::Person(child.person),
        mode: Mode::AlwaysAsk,
        author: Author::Parent(loosener.person),
    };
    run_mode_change(
        &mut lab,
        &loosener,
        &ModeChange::Put(parent_row.clone()),
        vault_place(),
    )
    .expect("grantor narrows child row with Author::Parent");

    // 3. Author::Itself (member tightening own row)
    let itself_row = ModeRow {
        id: mode_row_id(
            &Subject::Class(classes::OUTBOUND_SEND),
            &Reach::Vault,
            &Whom::Person(member.person),
            &Author::Itself(member.person),
        ),
        about: Subject::Class(classes::OUTBOUND_SEND),
        at: Reach::Vault,
        whom: Whom::Person(member.person),
        mode: Mode::AlwaysAsk,
        author: Author::Itself(member.person),
    };
    run_mode_change(
        &mut lab,
        &member,
        &ModeChange::Put(itself_row.clone()),
        vault_place(),
    )
    .expect("member seeds Author::Itself row");

    // 4. Author::StopAsking (written by Owner answering a held write with Reply::StopAsking)
    lab.asks_first(member.person, true);
    let stop_held = held(lab.call(&member, MODE_ACT, &())).0;
    done(lab.answer(OWNER, stop_held, Reply::StopAsking));
    assert!(lab.tick().refused.is_empty());
    let stop_asking_row = read_mode_rows(&lab.rows())
        .rows
        .into_iter()
        .find(|r| matches!(r.author, Author::StopAsking(_)))
        .expect("Reply::StopAsking must write an Author::StopAsking mode row");

    // 5. Author::OwnerLoosening (Owner at proj_place) — clearing this IS allowed for `loosener`.
    let owner_loosen = ModeRow {
        id: mode_row_id(
            &Subject::Effect(effects::ERASE),
            &Reach::At(proj_place),
            &Whom::Everyone,
            &Author::OwnerLoosening(lab.owner),
        ),
        about: Subject::Effect(effects::ERASE),
        at: Reach::At(proj_place),
        whom: Whom::Everyone,
        mode: Mode::AskWhenUnsure,
        author: Author::OwnerLoosening(lab.owner),
    };
    run_mode_change(
        &mut lab,
        OWNER,
        &ModeChange::Put(owner_loosen.clone()),
        proj_place,
    )
    .expect("Owner seeds single-place OwnerLoosening row");

    // Allowed for `loosener`: write & clear single-place Author::OwnerLoosening rows.
    let loosener_own = ModeRow {
        id: mode_row_id(
            &Subject::Effect(effects::ERASE),
            &Reach::At(proj_place),
            &Whom::Everyone,
            &Author::OwnerLoosening(loosener.person),
        ),
        about: Subject::Effect(effects::ERASE),
        at: Reach::At(proj_place),
        whom: Whom::Everyone,
        mode: Mode::AskWhenUnsure,
        author: Author::OwnerLoosening(loosener.person),
    };
    run_mode_change(
        &mut lab,
        &loosener,
        &ModeChange::Put(loosener_own.clone()),
        proj_place,
    )
    .expect("loosener writes single-place OwnerLoosening");
    run_mode_change(
        &mut lab,
        &loosener,
        &ModeChange::Clear(loosener_own.id),
        proj_place,
    )
    .expect("loosener clears own OwnerLoosening");
    run_mode_change(
        &mut lab,
        &loosener,
        &ModeChange::Clear(owner_loosen.id),
        proj_place,
    )
    .expect("loosener clears Owner's single-place OwnerLoosening");

    // Refused for `loosener`: writing ANY Author::PolicyHolder row (vault or scoped, non-guarded or guarded).
    for (about, at, mode, call_place) in [
        (
            Subject::Class(classes::OUTBOUND_SEND),
            Reach::Vault,
            Mode::NeverAsk,
            vault_place(),
        ),
        (
            Subject::Class(classes::OUTBOUND_SEND),
            Reach::At(proj_place),
            Mode::NeverAsk,
            proj_place,
        ),
        (
            Subject::Effect(effects::ERASE),
            Reach::Vault,
            Mode::AlwaysAsk,
            vault_place(),
        ),
        (
            Subject::Effect(effects::ERASE),
            Reach::At(proj_place),
            Mode::AlwaysAsk,
            proj_place,
        ),
    ] {
        let ph = ModeRow {
            id: mode_row_id(
                &about,
                &at,
                &Whom::Everyone,
                &Author::PolicyHolder(loosener.person),
            ),
            about,
            at,
            whom: Whom::Everyone,
            mode,
            author: Author::PolicyHolder(loosener.person),
        };
        assert_eq!(
            run_mode_change(&mut lab, &loosener, &ModeChange::Put(ph), call_place).unwrap_err(),
            checkin_words::NOT_A_POLICY_HOLDER,
            "checkin.loosen_guard MUST NOT authorize Author::PolicyHolder writes"
        );
    }

    // Refused for both human `loosener` and agent `loosener_agent`: writing PolicyHolder or
    // clearing PolicyHolder, Parent, Itself, or StopAsking rows.
    let agent_ph = ModeRow {
        id: mode_row_id(
            &Subject::Class(classes::OUTBOUND_SEND),
            &Reach::Vault,
            &Whom::Everyone,
            &Author::PolicyHolder(loosener_agent.person),
        ),
        about: Subject::Class(classes::OUTBOUND_SEND),
        at: Reach::Vault,
        whom: Whom::Everyone,
        mode: Mode::NeverAsk,
        author: Author::PolicyHolder(loosener_agent.person),
    };
    assert_eq!(
        run_mode_change(
            &mut lab,
            &loosener_agent,
            &ModeChange::Put(agent_ph),
            vault_place()
        )
        .unwrap_err(),
        checkin_words::NOT_A_POLICY_HOLDER,
        "agent holding checkin.loosen_guard MUST NOT write Author::PolicyHolder rows"
    );
    for (label, row_id) in [
        ("PolicyHolder", owner_policy.id),
        ("Parent", parent_row.id),
        ("Itself", itself_row.id),
        ("StopAsking", stop_asking_row.id),
    ] {
        for who in [&loosener, &loosener_agent] {
            assert_eq!(
                run_mode_change(&mut lab, who, &ModeChange::Clear(row_id), vault_place())
                    .unwrap_err(),
                checkin_words::LOOSENING_OWN_ROW,
                "checkin.loosen_guard MUST NOT clear {label} rows"
            );
        }
    }

    // Refused for `loosener`: loosening an Author::Parent row.
    let looser_parent = ModeRow {
        mode: Mode::NeverAsk,
        ..parent_row.clone()
    };
    assert_eq!(
        run_mode_change(
            &mut lab,
            &loosener,
            &ModeChange::Put(looser_parent),
            vault_place()
        )
        .unwrap_err(),
        checkin_words::LOOSENING_OWN_ROW,
        "checkin.loosen_guard MUST NOT loosen Author::Parent rows"
    );

    // Holder of `checkin.write_policy_row` still writes & clears Author::PolicyHolder rows cleanly,
    // and cannot write Author::OwnerLoosening rows.
    let ph_row = ModeRow {
        id: mode_row_id(
            &Subject::Class(classes::OUTBOUND_SEND),
            &Reach::Vault,
            &Whom::Everyone,
            &Author::PolicyHolder(policy_holder.person),
        ),
        about: Subject::Class(classes::OUTBOUND_SEND),
        at: Reach::Vault,
        whom: Whom::Everyone,
        mode: Mode::NeverAsk,
        author: Author::PolicyHolder(policy_holder.person),
    };
    run_mode_change(
        &mut lab,
        &policy_holder,
        &ModeChange::Put(ph_row.clone()),
        vault_place(),
    )
    .expect("checkin.write_policy_row writes Author::PolicyHolder");
    run_mode_change(
        &mut lab,
        &policy_holder,
        &ModeChange::Clear(ph_row.id),
        vault_place(),
    )
    .expect("checkin.write_policy_row clears own PolicyHolder row");
    run_mode_change(
        &mut lab,
        &policy_holder,
        &ModeChange::Clear(owner_policy.id),
        vault_place(),
    )
    .expect("checkin.write_policy_row clears Owner PolicyHolder row");

    let ph_loosen = ModeRow {
        id: mode_row_id(
            &Subject::Effect(effects::ERASE),
            &Reach::At(proj_place),
            &Whom::Everyone,
            &Author::OwnerLoosening(policy_holder.person),
        ),
        about: Subject::Effect(effects::ERASE),
        at: Reach::At(proj_place),
        whom: Whom::Everyone,
        mode: Mode::AskWhenUnsure,
        author: Author::OwnerLoosening(policy_holder.person),
    };
    assert_eq!(
        run_mode_change(
            &mut lab,
            &policy_holder,
            &ModeChange::Put(ph_loosen),
            proj_place
        )
        .unwrap_err(),
        checkin_words::OWNER_ONLY
    );
}

/// Finding 3 regression: `people.rename_others` is judged on `Reach::Vault` with the vault chain
/// consistently in `rename::judge_call`, `rename::recheck_at_write`, and `core_body::people`:
/// 1. A scoped `Reach::At(project)` `people.rename_others` Grant is refused immediately at Gate
///    power judgement (`grant.missing_power`) BEFORE any `before` hook or Check-in ask runs.
/// 2. A vault-wide delegated `people.rename_others` Grant invoked at a sub-project with a stricter
///    sub-project `grant.delegation.max_hops = 0` succeeds consistently in Gate judgement, body,
///    and write-time `recheck_at_write`.
#[test]
fn grant_fix_hold_rename_others_requires_vault_reach_and_vault_chain_consistently() {
    use core_base::register::{Name, Refusal};
    use core_checkin::Reply;
    use core_decls::setting::{PlaceKind, SlotValue, Value};
    use core_gate::core_body::part_a::setting::SET as SETTING_SET;
    use core_gate::types::ReceiptEnd;
    use core_pack_api::{
        ActContext, Answer, CompiledBody, CoreCalls, HookAt, HookDecl, HookOutcome, HookPoint,
        OutcomeKind, Pin, VerbPattern, VerbSelector,
    };
    use core_people::person::RENAME_OTHERS;
    use core_rows::scope::Moment;
    use core_rows::store::View;
    use core_setting::SettingPlace;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct RenameAskHook {
        pin: Pin,
        runs: Arc<AtomicUsize>,
    }
    impl CompiledBody for RenameAskHook {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }
        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Err(Refusal::new(
                Name::new("rename_warden.no_verbs"),
                "no verbs",
            ))
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            if point.verb == RENAME {
                self.runs.fetch_add(1, Ordering::SeqCst);
                return Ok(vec![HookOutcome::Ask {
                    question: "Approve rename?".into(),
                }]);
            }
            Ok(vec![HookOutcome::Continue])
        }
    }

    let enable_project_max_hops = |lab: &mut Lab| {
        let old = &lab.gate.tables.keys;
        let mut decls = Vec::new();
        let mut supplied = Vec::new();
        let mut seen_rules = std::collections::BTreeSet::new();
        for decl in old.all() {
            let owner = old.owner_of(&decl.name).expect("key owner").clone();
            let mut decl = decl.clone();
            if decl.name == core_decls::grant::keys::MAX_HOPS {
                decl.places = vec![PlaceKind::Vault, PlaceKind::Project];
            }
            if let Some(rule_name) = &decl.supplied_rule
                && seen_rules.insert((owner.clone(), rule_name.clone()))
                && let Some(rule) = old.supplied(&decl.name)
            {
                supplied.push((owner.clone(), rule_name.clone(), *rule));
            }
            decls.push((owner, decl));
        }
        let mut tables = (*lab.gate.tables).clone();
        tables.keys = core_setting::KeyTable::build_with(decls, supplied)
            .expect("rebuild key table with project max_hops");
        lab.gate.tables = Arc::new(tables);
    };

    let hook_runs = Arc::new(AtomicUsize::new(0));
    let warden_name = Name::new("rename_warden");
    let mut warden_decl = declared(warden_name.clone(), &[]);
    warden_decl.grant_asked.powers.insert(RENAME);
    warden_decl.hooks = vec![HookDecl {
        name: Name::new("rename_warden.before_rename"),
        at: HookAt::Before(VerbSelector {
            verbs: vec![VerbPattern::Exact(RENAME)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Continue, OutcomeKind::Ask],
    }];
    let warden = Pack(
        warden_decl.clone(),
        Arc::new(RenameAskHook {
            pin: warden_decl.pin(),
            runs: hook_runs.clone(),
        }),
    );

    let mut lab = Lab::with_packs(vec![warden]);
    lab.give(
        core_decls::grant::pack_holder(&warden_name),
        &[RENAME_OTHERS],
    );
    enable_project_max_hops(&mut lab);
    let (proj_id, proj_place) = lab.start_project("rename-proj", None);
    let (sub_id, sub_place) = lab.start_project_under("rename-sub", proj_id, None);

    let target = lab.let_in_agent("Target", &[]);
    let scoped = lab.let_in("Scoped", &[RENAME, powers::READ]);
    lab.give_at(scoped.holder(), &[RENAME_OTHERS], proj_place);
    lab.asks_first(scoped.person, true);

    // 1. Scoped Reach::At(proj_place) Grant is refused IMMEDIATELY at Gate power judgement,
    //    BEFORE the `before` hook runs or any Check-in ask is opened.
    let asks_before = lab.asks(OWNER).len();
    let ans = lab.call_at(
        &scoped,
        RENAME,
        &RenameArgs {
            person: target.person,
            label: "ScopedAttempt".into(),
        },
        proj_place,
    );
    assert_eq!(refused(ans).word, MISSING_POWER);
    assert_eq!(
        hook_runs.load(Ordering::SeqCst),
        0,
        "before hook MUST NOT run when scoped people.rename_others fails Gate power judgement"
    );
    assert_eq!(
        lab.asks(OWNER).len(),
        asks_before,
        "no Check-in ask or HeldAct may be opened for scoped people.rename_others"
    );
    assert!(
        who_is_in(&mut lab)
            .labels
            .contains(&(target.person, "Target".to_string()))
    );

    // 2. Vault-wide delegated `people.rename_others` invoked at `sub_place` where sub-project sets
    //    stricter `grant.delegation.max_hops = 0` succeeds consistently in Gate judgement,
    //    held-act resume (`recheck_at_write`), and body (judged against vault chain).
    let set_ans = lab.call_at(
        OWNER,
        SETTING_SET,
        &SlotValue {
            key: core_decls::grant::keys::MAX_HOPS,
            place: SettingPlace::Project(sub_id.0),
            value: Value::Int(0),
        },
        sub_place,
    );
    lab.settled(set_ans);
    let delegator = lab.let_in("Delegator", &[powers::GIVE, RENAME_OTHERS, powers::READ]);
    let delegate = lab.let_in("Delegate", &[]);
    let del_give = Give::new(
        delegate.holder(),
        None,
        [RENAME_OTHERS, powers::READ].into_iter().collect(),
        Reach::Vault,
        GrantKind::Delegate {
            ends: Moment(lab.clock + 1_000_000),
        },
    );
    let del_ans = lab.call(&delegator, GIVE, &del_give);
    lab.settled(del_ans);

    // Confirm sub-project MAX_HOPS = 0 genuinely blocks a normal 1-hop delegated verb at `sub_place`.
    assert_eq!(
        refused(lab.call_at(&delegate, READ, &(), sub_place)).word,
        MISSING_POWER,
        "sub-project MAX_HOPS = 0 must block a 1-hop delegated non-vault verb at sub_place"
    );

    // Now invoke `people.rename` at `sub_place`: Gate passes (vault chain), before-hook asks,
    // Owner approves, and tick resumes + commits (`recheck_at_write` & body both use vault chain).
    let (held_id, held_receipt) = held(lab.call_at(
        &delegate,
        RENAME,
        &RenameArgs {
            person: target.person,
            label: "RenamedViaHook".into(),
        },
        sub_place,
    ));
    assert_eq!(hook_runs.load(Ordering::SeqCst), 1);
    done(lab.answer(OWNER, held_id, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let applied = report
        .receipts
        .into_iter()
        .find(|r| r.call == held_receipt.call)
        .expect("resumed rename receipt");
    assert_eq!(applied.end, ReceiptEnd::Applied);
    assert!(
        who_is_in(&mut lab)
            .labels
            .contains(&(target.person, "RenamedViaHook".to_string()))
    );

    // Also verify the direct (unheld) path in a hook-free vault with sub-project MAX_HOPS = 0.
    let mut direct_lab = Lab::rooted();
    enable_project_max_hops(&mut direct_lab);
    let (p2, _) = direct_lab.start_project("direct-proj", None);
    let (s2, s2_place) = direct_lab.start_project_under("direct-sub", p2, None);
    let set_ans = direct_lab.call_at(
        OWNER,
        SETTING_SET,
        &SlotValue {
            key: core_decls::grant::keys::MAX_HOPS,
            place: SettingPlace::Project(s2.0),
            value: Value::Int(0),
        },
        s2_place,
    );
    direct_lab.settled(set_ans);
    let t2 = direct_lab.let_in_agent("Target2", &[]);
    let d1 = direct_lab.let_in("D1", &[powers::GIVE, RENAME_OTHERS, powers::READ]);
    let d2 = direct_lab.let_in("D2", &[]);
    let g2 = Give::new(
        d2.holder(),
        None,
        [RENAME_OTHERS, powers::READ].into_iter().collect(),
        Reach::Vault,
        GrantKind::Delegate {
            ends: Moment(direct_lab.clock + 1_000_000),
        },
    );
    let g2_ans = direct_lab.call(&d1, GIVE, &g2);
    direct_lab.settled(g2_ans);
    assert_eq!(
        refused(direct_lab.call_at(&d2, READ, &(), s2_place)).word,
        MISSING_POWER
    );
    done(direct_lab.call_at(
        &d2,
        RENAME,
        &RenameArgs {
            person: t2.person,
            label: "RenamedDirectAtSub".into(),
        },
        s2_place,
    ));
    assert!(
        who_is_in(&mut direct_lab)
            .labels
            .contains(&(t2.person, "RenamedDirectAtSub".to_string()))
    );
}

/// Finding 4 regression: `ImportFacts.decides_owners_texts` and `actor_decides_owners_texts`
/// MUST check BOTH `f.actor` and `f.for_whom` on direct host calls (`Origin::Host`) with no
/// unguarded `facts.owners.contains(&writer.id)` fallback:
/// - A holder of `pack.power.accept_upgrade` OR an Owner calling with `for_whom: Some(unpriv)`
///   is refused `TEXT_OWNER_ONLY` on `select_shipped` (and `fork_shipped` does not activate).
/// - A direct call where BOTH `actor` and `for_whom` hold `pack.power.accept_upgrade` (or
///   `for_whom: None`) succeeds.
#[test]
fn grant_fix_hold_decides_owners_texts_checks_for_whom_on_direct_host_call() {
    use core_base::register::Name;
    use core_base::register::Refusal;
    use core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    use core_decls::setting::Value;
    use core_pack::verbs::ACCEPT_UPGRADE;
    use core_pack::words::TEXT_OWNER_ONLY;
    use core_pack_api::{
        ActContext, ActInput, Answer, CompiledBody, CoreCalls, FileDecl, HookOutcome, HookPoint,
        Pin, Version, shipped_texts,
    };
    use core_rows::document::{DocumentId, TextChange, TextCursor};
    use core_rows::memory::{EntityId, Source, WriteContext, Writer, WriterClass};
    use core_rows::shipped::ShippedRef;
    use core_rows::store::View;
    use std::sync::Arc;

    const TPK: Name = Name::new("shipped_text_probe");
    const FORK_VERB: Name = Name::new("shipped_text_probe.fork");
    const SELECT_VERB: Name = Name::new("shipped_text_probe.select");
    const ACTIVE_VERB: Name = Name::new("shipped_text_probe.active");

    struct ShippedTextProbeBody(Pin);
    impl CompiledBody for ShippedTextProbeBody {
        fn pin(&self) -> Pin {
            self.0.clone()
        }
        fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
            vec![("rules.txt", b"v1\n"), ("rules2.txt", b"r2-v1\n")]
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
        fn call(
            &self,
            verb: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame: ActInput = decode(input);
            let wcx = WriteContext {
                writer: Writer {
                    id: cx.actor.id,
                    class: WriterClass::Human,
                },
                at: cx.at,
            };
            if *verb == FORK_VERB {
                let (path, replacement): (String, String) = decode(&frame.args);
                let (branch, batch) = core.memory().fork_shipped(
                    &wcx,
                    ShippedRef::File {
                        pack: &TPK,
                        path: &path,
                    },
                    &|doc| {
                        Ok(vec![TextChange {
                            from: TextCursor { after: None },
                            to: TextCursor {
                                after: doc.places.last().copied(),
                            },
                            insert: replacement.clone(),
                        }])
                    },
                    Source::UserStated,
                    &[],
                )?;
                return Ok(Answer {
                    output: encode(&(branch.entity, branch.line)),
                    batch,
                    ..Answer::default()
                });
            }
            if *verb == SELECT_VERB {
                let (entity, branch): (EntityId, Option<DocumentId>) = decode(&frame.args);
                let batch = core.memory().select_shipped(&wcx, entity, branch)?;
                return Ok(Answer {
                    output: encode(&()),
                    batch,
                    ..Answer::default()
                });
            }
            let path: String = decode(&frame.args);
            let seen = core
                .memory()
                .shipped_text(ShippedRef::File {
                    pack: &TPK,
                    path: &path,
                })?
                .expect("shipped text exists");
            Ok(says(&seen.active))
        }
    }

    let mut d = declared(TPK, &[]);
    d.version = Version::new(1, 0, 0);
    d.grant_asked.powers.insert(powers::READ);
    let (text_kind, text_def) = shipped_texts(Name::new("shipped_text_probe.text"), &[]);
    d.kinds.push(text_kind);
    d.definitions.push(
        text_def
            .for_owners(Name::new("shipped_text_probe.policy.rules"), "rules.txt")
            .for_owners(Name::new("shipped_text_probe.policy.rules2"), "rules2.txt"),
    );
    d.files.push(FileDecl::of("rules.txt", b"v1\n"));
    d.files.push(FileDecl::of("rules2.txt", b"r2-v1\n"));
    d.verbs = vec![
        writes(&TPK, &FORK_VERB),
        writes(&TPK, &SELECT_VERB),
        core_pack_api::VerbDecl::read(ACTIVE_VERB, TPK, TPK),
    ];
    let pin = d.pin();
    let pack = Pack(d, Arc::new(ShippedTextProbeBody(pin)));

    let mut lab = Lab::with_packs(vec![pack]);
    let pause_ms: u64 = 10_000;
    lab.set(
        AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
        Value::Int(pause_ms as i64),
    );

    let verb_set = [FORK_VERB, SELECT_VERB, ACTIVE_VERB, powers::READ];
    let holder_a = lab.let_in("HolderA", &verb_set);
    let holder_b = lab.let_in("HolderB", &verb_set);
    let unpriv = lab.let_in("Unpriv", &verb_set);
    let paused_agent = lab.let_in_agent("PausedAgent", &[]);

    lab.open_to(&holder_a, &ACCEPT_UPGRADE);
    lab.open_to(&holder_b, &ACCEPT_UPGRADE);
    lab.open_to(&paused_agent, &ACCEPT_UPGRADE);
    // Advance past pause_ms so paused_agent's `pack.power.accept_upgrade` Grant pauses, then grant
    // it a fresh live Grant for only the pack's verbs.
    lab.later(pause_ms + 5_000);
    lab.give(paused_agent.holder(), &verb_set);

    // Owner seeds and activates a fork of `rules.txt` with `for_whom: None`.
    let (entity, branch): (EntityId, DocumentId) = decode(
        &done(lab.call(
            OWNER,
            FORK_VERB,
            &("rules.txt".to_string(), "v2\n".to_string()),
        ))
        .0,
    );
    assert_eq!(
        decode::<Option<DocumentId>>(
            &done(lab.call(OWNER, ACTIVE_VERB, &"rules.txt".to_string())).0
        ),
        Some(branch)
    );

    // 1. Non-Owner holding `pack.power.accept_upgrade` calling with `for_whom: Some(unpriv)` -> REFUSED.
    assert_eq!(
        refused(lab.call_for(
            &holder_a,
            unpriv.holder(),
            SELECT_VERB,
            &(entity, None::<DocumentId>)
        ))
        .word,
        TEXT_OWNER_ONLY,
        "holder_a with unprivileged for_whom MUST be refused TEXT_OWNER_ONLY"
    );

    // 2. Owner calling with `for_whom: Some(unpriv)` -> REFUSED (no `facts.owners` fallback bypass!).
    assert_eq!(
        refused(lab.call_for(
            OWNER,
            unpriv.holder(),
            SELECT_VERB,
            &(entity, None::<DocumentId>)
        ))
        .word,
        TEXT_OWNER_ONLY,
        "Owner with unprivileged for_whom MUST be refused TEXT_OWNER_ONLY"
    );

    // 3. Holder calling with `for_whom: Some(paused_agent)` (paused ACCEPT_UPGRADE_POWER) -> REFUSED.
    assert_eq!(
        refused(lab.call_for(
            &holder_a,
            paused_agent.holder(),
            SELECT_VERB,
            &(entity, None::<DocumentId>)
        ))
        .word,
        TEXT_OWNER_ONLY,
        "holder_a with paused for_whom MUST be refused TEXT_OWNER_ONLY"
    );

    // 4. `fork_shipped` on a fresh `owner_only` text (`rules2.txt`) by Owner with
    //    `for_whom: Some(unpriv)` leaves the fork INACTIVE (`active == None`).
    let (_e2, _b2): (EntityId, DocumentId) = decode(
        &done(lab.call_for(
            OWNER,
            unpriv.holder(),
            FORK_VERB,
            &("rules2.txt".to_string(), "r2-v2\n".to_string()),
        ))
        .0,
    );
    assert_eq!(
        decode::<Option<DocumentId>>(
            &done(lab.call(OWNER, ACTIVE_VERB, &"rules2.txt".to_string())).0
        ),
        None,
        "Owner fork_shipped with unprivileged for_whom MUST NOT activate owner_only text"
    );

    // 5. Direct calls where `for_whom: None` or BOTH `actor` and `for_whom` hold
    //    `pack.power.accept_upgrade` SUCCEED.
    done(lab.call(&holder_a, SELECT_VERB, &(entity, None::<DocumentId>)));
    done(lab.call_for(
        &holder_a,
        holder_b.holder(),
        SELECT_VERB,
        &(entity, Some(branch)),
    ));
    done(lab.call_for(
        OWNER,
        holder_a.holder(),
        SELECT_VERB,
        &(entity, None::<DocumentId>),
    ));
    done(lab.call(OWNER, SELECT_VERB, &(entity, Some(branch))));
    assert_eq!(
        decode::<Option<DocumentId>>(
            &done(lab.call(OWNER, ACTIVE_VERB, &"rules.txt".to_string())).0
        ),
        Some(branch)
    );
}
