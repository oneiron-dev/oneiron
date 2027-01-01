//! A person's name may change, by the Owner or by themself: who they are stays, and their former names still lead to
//! them. No name, former or present, is an authority.

use crate::laboratory::*;
use core_base::register::Name;
use core_checkin::{
    Author, Mode, ModeRow, Reply, Subject, Whom, classes, effects,
    powers::{LOOSEN_GUARD, WRITE_POLICY_ROW},
    read_mode_rows, words as checkin_words,
};
use core_decls::grant::{GrantKind, Reach, powers, roles};
use core_gate::CallAnswer;
use core_gate::core_body::part_b::checkin::ModeChange;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{READ, RENAME, RenameArgs, WhoIsIn};
use core_gate::open::vault_place;
use core_gate::types::ReceiptEnd;
use core_grant::fold::Give;
use core_grant::words::MISSING_POWER;
use core_people::PersonId;
use core_people::person::{NameMatch, RENAME_OTHERS};
use core_rows::scope::{Moment, Place};

#[track_caller]
fn missing(answer: CallAnswer) {
    assert_eq!(refused(answer).word, MISSING_POWER);
}

fn machine_denied(lab: &mut Lab, verb: Name, args: &impl serde::Serialize) {
    let mut req = lab.request_at(verb, args, vault_place());
    let t = lab.next();
    req.presented = lab.gate.present_machine_key(req.call, t).unwrap();
    missing(lab.gate.call(req, t));
}

#[test]
fn owner_then_agent_rename_keeps_id_and_maps_former_names() {
    let mut lab = Lab::rooted();
    let pip = lab.let_in_agent("Pip", &[]);
    let vera = lab.let_in("Vera", &[powers::READ]);
    let mut peer = lab.pair();
    let before = lab.people();
    let by_owner = done(lab.rename(OWNER, pip.person, "Scout")).1;
    assert_eq!(by_owner.under, [lab.owner_grant().0]);
    let by_self = done(lab.rename(&pip, pip.person, "Vanguard")).1;
    assert!(by_self.under.is_empty(), "it stands on the person alone");

    let after = lab.people();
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
    assert_eq!(done_as::<WhoIsIn>(there), after);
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
    lab.give_role(pip.holder(), roles::ADMIN);
    missing(lab.rename(&pip, echo.person, "Hijacked"));
    let args = RenameArgs {
        person: echo.person,
        label: "Hijacked".into(),
    };
    missing(lab.call_for(&pip, echo.holder(), RENAME, &args));
    missing(lab.call_for(OWNER, echo.holder(), RENAME, &args));
    machine_denied(&mut lab, RENAME, &args);
    // The Owner's name, former or present, taken by another: two people answer to it, and it gives nothing.
    let owner = lab.owner;
    done(lab.rename(OWNER, owner, "Ann Prime"));
    let mut both = vec![owner, pip.person];
    both.sort();
    for name in ["Ann", "Ann Prime"] {
        done(lab.rename(&pip, pip.person, name));
        missing(lab.rename(&pip, echo.person, "Hijacked"));
        let found = lab.people().find_name(name);
        assert_eq!(found, NameMatch::Many(both.clone()));
    }
}

#[test]
fn aliases_are_set_and_removed_by_exactly_who_may_rename() {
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
    lab.give_role(mika.holder(), roles::ADMIN);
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
        lab.people()
            .aliases
            .into_iter()
            .filter_map(|(id, a)| (id == person).then_some(a))
            .collect()
    };
    let label_of = |lab: &mut Lab, person: PersonId| -> String {
        lab.people()
            .labels
            .into_iter()
            .find_map(|(id, l)| (id == person).then_some(l))
            .unwrap()
    };

    // 1. Person itself directly (human and agent): stands on Basis::Itself (empty `under`), keeps shown name.
    for (who, label, alias) in [(&mika, "Mika", "Mimi"), (&pip, "Pip", "Pippin")] {
        let receipt = done(edit(&mut lab, Some(who), who.person, &[alias], &[])).1;
        assert!(receipt.under.is_empty());
        assert_eq!(label_of(&mut lab, who.person), label);
        assert_eq!(aliases_of(&mut lab, who.person), [alias]);
    }
    done(edit(&mut lab, Some(&mika), mika.person, &[], &["Mimi"]));
    assert!(aliases_of(&mut lab, mika.person).is_empty());
    done(lab.rename(Some(&mika), pip.person, "Scout"));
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
    let before = lab.people();
    for who in [&otto, &mika, &pip] {
        missing(edit(&mut lab, Some(who), echo.person, &["Hijacked"], &[]));
    }
    let alias = |person, text: &str| EditAliasesArgs {
        person,
        add: vec![text.into()],
        remove: vec![],
    };
    let echo_args = alias(echo.person, "Carried");
    let pip_args = alias(pip.person, "Carried");
    for (actor, subject, args) in [
        (Some(&pip), &echo, &echo_args),
        (OWNER, &echo, &echo_args),
        (Some(&mika), &pip, &pip_args),
    ] {
        missing(lab.call_for(actor, subject.holder(), EDIT_ALIASES, args));
    }
    for (actor, args) in [
        (OWNER, &echo_args),
        (Some(&mika), &alias(mika.person, "PackSet")),
        (Some(&pip), &pip_args),
    ] {
        assert_eq!(
            lab.through_a_pack(actor, EDIT_ALIASES, args),
            Inner::Refused(MISSING_POWER)
        );
    }
    let owner_frame = lab.frame(&EDIT_ALIASES, encode(&echo_args), vault_place());
    let via_program: Inner = lab.read(
        OWNER,
        CALLER_VERB,
        &(EDIT_ALIASES.as_str().to_string(), owner_frame),
    );
    assert_eq!(via_program, Inner::Refused(DIRECT_ONLY));

    // 7. Refused for a machine key, and refused for Mika once Pip is unbound.
    machine_denied(&mut lab, EDIT_ALIASES, &echo_args);
    assert_eq!(lab.people(), before);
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
    done(lab.rename(OWNER, pip.person, "Scout"));
    let room: Id = lab.read_at(OWNER, MAKE_ROOM, &Nothing, vault_place());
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
    let before = lab.people();

    // Close and reopen the real on-disk store.
    let mut lab = lab.reopen();
    let after = lab.people();
    assert_eq!(after, before);
    assert!(after.labels.contains(&(pip.person, "Scout".to_string())));
    assert!(after.labels.contains(&(vera.person, "Vera".to_string())));
    assert_eq!(after.aliases, vec![(pip.person, "Pip".to_string())]);

    // `scope.read_roster` with `labels: true` surfaces both shown names and former spellings.
    let roster: Option<ScopeRoster> = lab.read_at(
        &vera,
        READ_ROSTER,
        &ScopeRosterQuery {
            of: room,
            within: Window::ALWAYS,
            labels: true,
        },
        vault_place(),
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
    let mut lab = Lab::rooted();
    let pip = lab.let_in_agent("Pip", &[RENAME]);
    let vera = lab.let_in("Vera", &[powers::READ]);
    let cora = lab.let_in_agent("Cora", &[powers::READ]);
    let mut peer = lab.pair();
    missing(lab.rename(&vera, pip.person, "Scout"));
    missing(lab.rename(&cora, vera.person, "Vee"));

    let for_vera = lab.give(vera.holder(), &[RENAME_OTHERS]);
    let (_, receipt) = done(lab.rename(&vera, pip.person, "Scout"));
    assert_eq!(
        receipt.under,
        [for_vera.0],
        "it stands on the Grant an Owner gave"
    );
    let for_cora = lab.give(cora.holder(), &[RENAME_OTHERS]);
    done(lab.rename(&cora, vera.person, "Vee"));
    let after = lab.people();
    assert!(after.labels.contains(&(pip.person, "Scout".to_string())));
    assert!(after.labels.contains(&(vera.person, "Vee".to_string())));
    lab.exchange(&mut peer);
    let there = call_on(&mut peer, &vera, READ, &(), lab.clock + 1);
    assert_eq!(
        done_as::<WhoIsIn>(there),
        after,
        "the peer takes the renames"
    );

    lab.take_back(for_cora);
    missing(lab.rename(&cora, vera.person, "Vera"));
    assert_eq!(lab.people(), after);
}

fn loosen(person: PersonId, at: Reach) -> ModeRow {
    mode_row(
        Subject::Effect(effects::ERASE),
        at,
        Whom::Everyone,
        Mode::AskWhenUnsure,
        Author::OwnerLoosening(person),
    )
}

fn policy(person: PersonId, at: Reach) -> ModeRow {
    mode_row(
        Subject::Class(classes::OUTBOUND_SEND),
        at,
        Whom::Everyone,
        Mode::AlwaysAsk,
        Author::PolicyHolder(person),
    )
}

fn at_row(row: &ModeRow) -> Place {
    match row.at {
        Reach::At(place) => place,
        Reach::Vault => vault_place(),
    }
}

#[track_caller]
fn write_row<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    row: &ModeRow,
    expected: Result<(), Name>,
) {
    let result = lab.write_policy(who, at_row(row), ModeChange::Put(row.clone()));
    assert_eq!(result, expected);
}

#[track_caller]
fn clear_row<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    row: &ModeRow,
    expected: Result<(), Name>,
) {
    assert!(read_mode_rows(&lab.rows()).rows.contains(row));
    let result = lab.write_policy(who, at_row(row), ModeChange::Clear(row.id));
    assert_eq!(result, expected);
}

#[test]
fn a_holder_of_the_mode_row_powers_writes_what_was_the_owners_alone() {
    let mut lab = Lab::rooted();
    let (_, place) = lab.start_project("mode-powers", None);
    let at = Reach::At(place);
    let bob = lab.let_in("Bob", &[powers::WRITE_MODE_ROW]);
    let cora = lab.let_in_agent("Cora", &[powers::WRITE_MODE_ROW]);
    for (who, row, power, denied) in [
        (
            &cora,
            loosen(cora.person, at),
            LOOSEN_GUARD,
            checkin_words::OWNER_ONLY,
        ),
        (
            &bob,
            policy(bob.person, at),
            WRITE_POLICY_ROW,
            checkin_words::NOT_A_POLICY_HOLDER,
        ),
    ] {
        write_row(&mut lab, who, &row, Err(denied));
        lab.give(who.holder(), &[power]);
        write_row(&mut lab, who, &row, Ok(()));
        clear_row(&mut lab, who, &row, Ok(()));
    }
    write_row(
        &mut lab,
        &cora,
        &loosen(cora.person, Reach::Vault),
        Err(checkin_words::NEVER_THE_VAULT),
    );
}

#[test]
fn grant_fix_hold_paused_non_act_grant_and_delegate_parent_are_refused() {
    use core_decls::grant::Holder;
    use core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    use core_decls::setting::Value;
    use core_gate::core_body::part_b::act_switch::{WHO_MAY, WhoMayAnswer, WhoMayArgs};
    use core_gate::core_body::part_b::grant::RESUME;
    use core_gate::core_body::part_b::line::{SPEND, SpendAsk, SpendPage};
    use core_grant::words::PAUSED;
    use core_line::UnitClass;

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

    let restriction = Restriction {
        scope: MeterScope::Provider,
        row: item(&METER_POLICY),
        version: policy_version,
        cap: 30,
    };
    let buy = lab.reserved_under(METER_BUY, 10, METER_UNIT, vec![restriction]);
    let line = buy.quote.request.hold.line;
    done(lab.tell_reserved(&buy));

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

    // Verb grants stay live. Only the authority for the operation inside each verb varies.
    let probe = |lab: &mut Lab, who: &Device, live: bool, label: &str| {
        let who_may: WhoMayAnswer = lab.read(who, WHO_MAY, &WhoMayArgs { verb: None });
        let sees_owner = who_may
            .acts
            .iter()
            .flat_map(|act| &act.holders)
            .any(|h| h.holder == owner_holder);
        assert_eq!(sees_owner, live, "grant.who_may for {label}");
        let ask = SpendAsk {
            line,
            from: FROM,
            to: UNTIL,
            under: None,
            after: None,
            size: 50,
        };
        let page: SpendPage = lab.read(who, SPEND, &ask);
        assert_eq!(!page.entries.is_empty(), live, "line.spend for {label}");

        let at = Reach::At(proj_place);
        for (row, denied) in [
            (loosen(who.person, at), checkin_words::OWNER_ONLY),
            (policy(who.person, at), checkin_words::NOT_A_POLICY_HOLDER),
        ] {
            write_row(lab, who, &row, live.then_some(()).ok_or(denied));
            if live {
                clear_row(lab, who, &row, Ok(()));
            }
        }
        let before = lab.people();
        let renamed = lab.rename(who, other.person, label);
        if live {
            done(renamed);
            assert!(lab.people().labels.contains(&(other.person, label.into())));
        } else {
            assert_eq!(refused(renamed).word, PAUSED);
            assert_eq!(lab.people(), before);
        }
    };

    lab.give(direct_agent.holder(), &priv_powers);
    let direct_verbs = lab.give(direct_agent.holder(), &verb_powers);
    probe(&mut lab, &direct_agent, true, "OtherLive");
    lab.later(pause_ms + 5_000);
    lab.take_back(direct_verbs);
    lab.give(direct_agent.holder(), &verb_powers);
    probe(&mut lab, &direct_agent, false, "PausedDirect");

    let widen = mode_row(
        Subject::Effect(effects::WORLD_WIDENING),
        Reach::At(vault_place()),
        Whom::Person(parent_agent.person),
        Mode::NeverAsk,
        Author::OwnerLoosening(lab.owner),
    );
    write_row(&mut lab, OWNER, &widen, Ok(()));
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
    clear_row(&mut lab, OWNER, &widen, Ok(()));
    let parent = lab.gate.folded.grant.grant(&child_del).unwrap().0.parent;
    assert_eq!(parent, Some(parent_priv));
    lab.later(pause_ms + 5_000);
    lab.owner(RESUME, &child_del);
    lab.give(child_agent.holder(), &verb_powers);
    probe(&mut lab, &child_agent, false, "PausedParent");
    lab.owner(RESUME, &parent_priv);
    probe(&mut lab, &child_agent, true, "ResumedParent");
}

#[test]
fn grant_fix_hold_loosen_guard_cannot_write_policy_holder_or_clear_other_mode_rows() {
    const PACK: Name = Name::new("mode_probe");
    const ACT: Name = Name::new("mode_probe.act");
    let mut d = declared(PACK, &[]);
    d.verbs.push(writes(&PACK, &ACT));
    let mut lab = Lab::with_packs(vec![pack_of(d, |_| Ok(says(&())))]);
    let (_, place) = lab.start_project("loosen-isolation", None);
    let at = Reach::At(place);
    let powers = [powers::WRITE_MODE_ROW, LOOSEN_GUARD];
    let loosener = lab.let_in("Loosener", &powers);
    let agent = lab.let_in_agent("LoosenerAgent", &powers);
    let child = lab.let_in_agent("Child", &[]);
    let member = lab.let_in("Member", &[powers::WRITE_MODE_ROW, ACT]);
    let holder = lab.let_in("PolicyHolder", &[powers::WRITE_MODE_ROW, WRITE_POLICY_ROW]);

    let temp = lab.give(loosener.holder(), &[powers::GIVE, powers::READ]);
    let grant = lab.call(&loosener, GIVE, &grant_of(child.holder(), &[powers::READ]));
    lab.settled(grant);
    lab.take_back(temp);
    let send = Subject::Class(classes::OUTBOUND_SEND);
    let owner = policy(lab.owner, Reach::Vault);
    let parent = mode_row(
        send.clone(),
        Reach::Vault,
        Whom::Person(child.person),
        Mode::AlwaysAsk,
        Author::Parent(loosener.person),
    );
    let itself = mode_row(
        send.clone(),
        Reach::Vault,
        Whom::Person(member.person),
        Mode::AlwaysAsk,
        Author::Itself(member.person),
    );
    write_row(&mut lab, OWNER, &owner, Ok(()));
    write_row(&mut lab, &loosener, &parent, Ok(()));
    write_row(&mut lab, &member, &itself, Ok(()));
    lab.asks_first(member.person, true);
    let waiting = held(lab.call(&member, ACT, &())).0;
    done(lab.answer(OWNER, waiting, Reply::StopAsking));
    lab.tick_ok();
    let stop = read_mode_rows(&lab.rows())
        .rows
        .into_iter()
        .find(|r| matches!(r.author, Author::StopAsking(_)))
        .unwrap();

    let owner_loosen = loosen(lab.owner, at);
    let own = loosen(loosener.person, at);
    write_row(&mut lab, OWNER, &owner_loosen, Ok(()));
    write_row(&mut lab, &loosener, &own, Ok(()));
    for r in [&own, &owner_loosen] {
        clear_row(&mut lab, &loosener, r, Ok(()));
    }
    for who in [&loosener, &agent] {
        for reach in [Reach::Vault, at] {
            for (about, mode) in [
                (send.clone(), Mode::NeverAsk),
                (Subject::Effect(effects::ERASE), Mode::AlwaysAsk),
            ] {
                let proposed = mode_row(
                    about,
                    reach,
                    Whom::Everyone,
                    mode,
                    Author::PolicyHolder(who.person),
                );
                write_row(
                    &mut lab,
                    who,
                    &proposed,
                    Err(checkin_words::NOT_A_POLICY_HOLDER),
                );
            }
        }
        for protected in [&owner, &parent, &itself, &stop] {
            clear_row(
                &mut lab,
                who,
                protected,
                Err(checkin_words::LOOSENING_OWN_ROW),
            );
        }
    }
    let looser = ModeRow {
        mode: Mode::NeverAsk,
        ..parent
    };
    write_row(
        &mut lab,
        &loosener,
        &looser,
        Err(checkin_words::LOOSENING_OWN_ROW),
    );
    let policy = ModeRow {
        mode: Mode::NeverAsk,
        ..policy(holder.person, Reach::Vault)
    };
    write_row(&mut lab, &holder, &policy, Ok(()));
    for r in [&policy, &owner] {
        clear_row(&mut lab, &holder, r, Ok(()));
    }
    write_row(
        &mut lab,
        &holder,
        &loosen(holder.person, at),
        Err(checkin_words::OWNER_ONLY),
    );
}

#[test]
fn grant_fix_hold_rename_others_requires_vault_reach_and_vault_chain_consistently() {
    use core_decls::setting::{PlaceKind, SlotValue, Value};
    use core_gate::core_body::part_a::setting::SET;
    use core_pack_api::{HookAt, HookOutcome, OutcomeKind};
    use core_setting::SettingPlace;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    // Standard MAX_HOPS is vault-only. Simulate an installation with a project override.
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

    for ask_first in [true, false] {
        let hook_runs = Arc::new(AtomicUsize::new(0));
        let mut lab = if ask_first {
            let warden_name = Name::new("rename_warden");
            let mut warden_decl = declared(warden_name.clone(), &[]);
            warden_decl.grant_asked.powers.insert(RENAME);
            warden_decl.hooks.push(hook_decl(
                "rename_warden.before_rename",
                HookAt::Before(on_verb(RENAME)),
                &[OutcomeKind::Continue, OutcomeKind::Ask],
            ));
            let runs = hook_runs.clone();
            let warden = pack_with_hooks(
                warden_decl,
                |_| unreachable!("no verbs"),
                move |_, _, _, point| {
                    assert_eq!(point.verb, RENAME);
                    runs.fetch_add(1, Ordering::SeqCst);
                    Ok(vec![HookOutcome::Ask {
                        question: "Approve rename?".into(),
                    }])
                },
            );
            let mut lab = Lab::with_packs(vec![warden]);
            lab.give(
                core_decls::grant::pack_holder(&warden_name),
                &[RENAME_OTHERS],
            );
            lab
        } else {
            Lab::rooted()
        };
        enable_project_max_hops(&mut lab);
        let (project, place) = lab.start_project("rename-proj", None);
        let (sub, sub_place) = lab.start_project_under("rename-sub", project, None);
        let target = lab.let_in_agent("Target", &[]);
        let scoped = lab.let_in("Scoped", &[RENAME, powers::READ]);
        lab.give_at(scoped.holder(), &[RENAME_OTHERS], place);
        lab.asks_first(scoped.person, true);
        let asks_before = lab.asks(OWNER).len();
        let before = lab.people();
        let rename = |label: &str| RenameArgs {
            person: target.person,
            label: label.into(),
        };
        missing(lab.call_at(&scoped, RENAME, &rename("ScopedAttempt"), place));
        assert_eq!(hook_runs.load(Ordering::SeqCst), 0);
        assert_eq!(lab.asks(OWNER).len(), asks_before);
        assert_eq!(lab.people(), before);

        let setting = SlotValue {
            key: core_decls::grant::keys::MAX_HOPS,
            place: SettingPlace::Project(sub.0),
            value: Value::Int(0),
        };
        let set = lab.call_at(OWNER, SET, &setting, sub_place);
        lab.settled(set);
        let parent = lab.let_in("Delegator", &[powers::GIVE, RENAME_OTHERS, powers::READ]);
        let delegate = lab.let_in("Delegate", &[]);
        let grant = Give::new(
            delegate.holder(),
            None,
            [RENAME_OTHERS, powers::READ].into(),
            Reach::Vault,
            GrantKind::Delegate {
                ends: Moment(lab.clock + 1_000_000),
            },
        );
        let answer = lab.call(&parent, GIVE, &grant);
        lab.settled(answer);
        missing(lab.call_at(&delegate, READ, &(), sub_place));
        let answer = lab.call_at(&delegate, RENAME, &rename("Renamed"), sub_place);
        assert_eq!(hook_runs.load(Ordering::SeqCst), usize::from(ask_first));
        if ask_first {
            assert!(matches!(answer, CallAnswer::Held { .. }));
            assert_eq!(lab.settled(answer).end, ReceiptEnd::Applied);
        } else {
            done(answer);
        }
        assert!(
            lab.people()
                .labels
                .contains(&(target.person, "Renamed".into()))
        );
    }
}

#[test]
fn grant_fix_hold_decides_owners_texts_checks_for_whom_on_direct_host_call() {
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
    use core_rows::memory::{EntityId, Source};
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
            let wcx = human_writer(cx);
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
    let (entity, branch): (EntityId, DocumentId) =
        lab.read(OWNER, FORK_VERB, &("rules.txt", "v2\n"));
    let active =
        |lab: &mut Lab, path: &str| lab.read::<_, Option<DocumentId>>(OWNER, ACTIVE_VERB, &path);
    assert_eq!(active(&mut lab, "rules.txt"), Some(branch));
    for (actor, subject) in [
        (Some(&holder_a), &unpriv),
        (OWNER, &unpriv),
        (Some(&holder_a), &paused_agent),
    ] {
        let answer = lab.call_for(
            actor,
            subject.holder(),
            SELECT_VERB,
            &(entity, None::<DocumentId>),
        );
        assert_eq!(refused(answer).word, TEXT_OWNER_ONLY);
        assert_eq!(active(&mut lab, "rules.txt"), Some(branch));
    }
    let forked = lab.call_for(
        OWNER,
        unpriv.holder(),
        FORK_VERB,
        &("rules2.txt", "r2-v2\n"),
    );
    let _: (EntityId, DocumentId) = decode(&done(forked).0);
    assert_eq!(active(&mut lab, "rules2.txt"), None);
    for (actor, subject, choice) in [
        (Some(&holder_a), None, None),
        (Some(&holder_a), Some(&holder_b), Some(branch)),
        (OWNER, Some(&holder_a), None),
        (OWNER, None, Some(branch)),
    ] {
        let args = (entity, choice);
        let answer = match subject {
            Some(for_whom) => lab.call_for(actor, for_whom.holder(), SELECT_VERB, &args),
            None => lab.call(actor, SELECT_VERB, &args),
        };
        done(answer);
        assert_eq!(active(&mut lab, "rules.txt"), choice);
    }
}
