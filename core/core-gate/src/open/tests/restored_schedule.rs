//! A vault's image landed into an empty folder, opened with the home's own keys: what was scheduled is still scheduled,
//! waits for the join, and then fires, a repeating job and a one-time deadline alike. Until the join the copy acts
//! under a name of its own; from the join on it is the home machine again, whichever machine is the home later, and a
//! reconnect fence it saved stands.

use crate::core_body::part_b::machine::MachineSeen;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::schedule::{JobDecl, When};
use core_machine::MachineId;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, armed_about,
};
use core_replica::copies::{self, ImageForm, KeyCustody, RestoreFacts};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, Stamp, View};
use core_schedule::{DueKey, DueRow, TABLE_DUE, TABLE_DUE_INDEX};
use core_secret::FileKey;
use proofs_host::{Build, Machine, Vault};
use std::collections::BTreeMap;

const PACK: Name = Name::new("chimes");
/// Arms [`ONCE`] for the row it writes, [`AHEAD_MS`] from now.
const ASK: Name = Name::new("chimes.ask");
const ONCE: Name = Name::new("chimes.once");
const BEAT: Name = Name::new("chimes.beat");
const ASKED: Name = Name::new("chimes.asked");
/// One row for each firing: its act, and the job that fired.
const RAN: Name = Name::new("chimes.ran");
const WROTE: Name = Name::new("chimes.wrote");
const BEAT_MS: u64 = 60_000;
const AHEAD_MS: u64 = 3_600_000;

struct Chimes(Declaration);

fn chimes() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = [ASKED, RAN]
        .map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table))
        .to_vec();
    d.effects = vec![EffectDecl {
        name: WROTE,
        guarded: false,
    }];
    let form = Name::new("chimes.form");
    d.verbs = [ASK, ONCE, BEAT]
        .map(|verb| {
            VerbDecl::write(
                verb,
                form.clone(),
                form.clone(),
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[WROTE],
            )
        })
        .to_vec();
    d.jobs = vec![
        JobDecl::new(BEAT, When::Every { period_ms: BEAT_MS })
            .on_the_home_machine()
            .may_be_taken_again(),
        JobDecl::new(ONCE, When::PerArming)
            .at_its_subject()
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(ONCE),
    ];
    d.grant_asked = GrantAsked {
        powers: [ONCE, BEAT].into_iter().collect(),
    };
    d
}

impl CompiledBody for Chimes {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &ASK {
            let key = RowKey::new(ASKED, b"the deadline".to_vec());
            let batch = Batch::new().put(Draft::of(key.clone(), ASKED, cx.place, &()));
            return Ok(Answer {
                batch,
                ..Answer::default()
            }
            .arming(ONCE, key, Moment(cx.at.0 + AHEAD_MS)));
        }
        if name == &ONCE {
            assert_eq!(
                armed_about(input)?.key,
                b"the deadline",
                "the restored row still says what it is about"
            );
        }
        let key = RowKey::new(RAN, cx.act.to_stored().to_vec());
        Ok(Answer {
            batch: Batch::new().put(Draft::of(key, RAN, cx.place, name)),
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

fn due(vault: &mut Vault) -> BTreeMap<DueKey, DueRow> {
    let view = vault.host().gate().store_snapshot();
    let rows: Vec<_> = view
        .scan(&TABLE_DUE, b"")
        .into_iter()
        .map(|(_, row)| DueRow::from_row(&row).expect("a due row"))
        .collect();
    let mut index: Vec<_> = rows
        .iter()
        .map(|row| row.key().index_key(row.due_at()).key)
        .collect();
    index.sort();
    let indexed: Vec<_> = view
        .scan(&TABLE_DUE_INDEX, b"")
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    assert_eq!(indexed, index, "the due index says what the due rows say");
    rows.into_iter().map(|row| (row.key(), row)).collect()
}

/// How often each job ran, in the rows this copy holds.
fn ran(vault: &mut Vault) -> (usize, usize) {
    let rows = vault.host().gate().store_snapshot().scan(&RAN, b"");
    let jobs: Vec<Name> = rows
        .iter()
        .map(|(_, row)| row.read().expect("a firing"))
        .collect();
    let of = |job: &Name| jobs.iter().filter(|ran| *ran == job).count();
    (of(&BEAT), of(&ONCE))
}

const JOIN: Name = Name::new("replica.no_other_machine_left");

/// A vault with the jobs of [`chimes`] armed, each on the machine that made the vault.
fn home() -> Vault {
    let declaration = chimes();
    let mut vault =
        Vault::open(Build::default().with_pack(declaration.clone(), Chimes(declaration.clone())));
    vault.install(&declaration);
    vault.done_by::<_, ()>(None, ASK, &(), crate::open::vault_place());
    vault
}

/// The vault's image landed in an empty folder beside a copy of the keys, as `host restore` lands it, and opened in
/// the place of the vault, ten beats later. Gives the storage id of the new copy.
fn restore(vault: &mut Vault) -> Id {
    let owner = vault.owner_person();
    let source = vault.host().gate().store_snapshot();
    vault.close();
    let restored = Machine::beside(&vault.machine);
    std::fs::create_dir_all(restored.keys()).unwrap();
    for file in std::fs::read_dir(vault.machine.keys()).unwrap() {
        let file = file.unwrap();
        if file.file_type().unwrap().is_file() {
            std::fs::copy(file.path(), restored.keys().join(file.file_name())).unwrap();
        }
    }
    let kinds: Vec<KindDecl> = [crate::tables::core_decl().unwrap().kinds, chimes().kinds].concat();
    let (key, now) = (FileKey::generate(), Moment(vault.now() + 10 * BEAT_MS));
    let image = copies::seal_image(
        &source,
        ImageForm::Backup,
        &kinds,
        &key,
        None,
        Moment(vault.now()),
    )
    .unwrap();
    let storage = Id::of(crate::open::PURPOSE_FRESH, &[b"the restored copy"]);
    {
        let (store, mut writer) = restored.closed_store_with_writer();
        let stamp = Stamp {
            who: owner.0,
            when: now,
            basis: image.content,
            machine: storage,
        };
        let first = Batch::new().put(core_rows::store::storage_id_draft(
            storage,
            core_vault::log::log_place(),
        ));
        writer
            .apply(core_rows::store::Change::from_batch(first, &stamp))
            .unwrap();
        let facts = RestoreFacts {
            kinds: &kinds,
            custody: &KeyCustody::default(),
            now,
            by: owner.0,
            zones: &core_schedule::NO_ZONE,
        };
        let landed = copies::land_into_empty(&store.snapshot(), &image, &key, &facts).unwrap();
        writer.apply(landed.into_change(&stamp)).unwrap();
    }
    restored.at(now.0);
    vault.machine = restored;
    vault.reopen();
    storage
}

/// The Owner says that no other machine is left, and the copy takes its join in.
fn join(vault: &mut Vault) {
    vault.done_by::<_, ()>(None, JOIN, &(), crate::open::vault_place());
    vault.ticks(6);
}

/// Who this copy is: the machine it acts as, its storage id, and whether it has joined.
fn stands(vault: &mut Vault) -> (Id, Id, bool) {
    let gate = vault.host().gate();
    (gate.machine(), gate.copy.storage, gate.copy.joined)
}

/// The machine of each receipt this copy holds.
fn receipts(vault: &mut Vault) -> BTreeMap<Id, Id> {
    let view = vault.host().gate().store_snapshot();
    crate::commit::every_receipt(&view)
        .into_iter()
        .map(|receipt| (receipt.id.0, receipt.machine))
        .collect()
}

fn phase(vault: &mut Vault) -> String {
    format!("{:?}", vault.host().gate().reconnect_state().phase)
}

#[test]
fn a_restored_home_keeps_its_schedule_waits_for_the_join_and_then_fires_each_job_once() {
    let mut vault = home();
    let machine = vault.host().gate().machine();
    let before = due(&mut vault);
    let of_chimes =
        |rows: &BTreeMap<DueKey, DueRow>| rows.keys().filter(|key| key.job.is_under(&PACK)).count();
    assert_eq!(of_chimes(&before), 2);
    let once = before
        .values()
        .find(|row| row.key().job == ONCE)
        .expect("the deadline is armed")
        .clone();
    // A repeating job is due at its arming, so the home ran it once before the image.
    assert_eq!(ran(&mut vault), (1, 0));
    let of_the_home = receipts(&mut vault);
    assert!(of_the_home.values().all(|by| *by == machine));
    let storage = restore(&mut vault);
    assert_ne!(storage, machine);

    // The same schedule, under a name and a storage id of its own; nothing of it starts.
    let back = due(&mut vault);
    assert_eq!(
        back.keys().collect::<Vec<_>>(),
        before.keys().collect::<Vec<_>>()
    );
    assert_eq!(back[&once.key()], once, "the deadline stands whole");
    assert_eq!(stands(&mut vault), (storage, storage, false));
    vault.machine.later(2 * AHEAD_MS);
    let _ = vault.tick_reports(3);
    vault.reopen();
    let _ = vault.tick_reports(3);
    assert_eq!(stands(&mut vault), (storage, storage, false));
    assert_eq!(
        ran(&mut vault),
        (1, 0),
        "nothing that came with the image starts before the join"
    );
    assert_eq!(due(&mut vault), back, "and nothing is armed beside it");
    let unjoined: Vec<Id> = receipts(&mut vault)
        .into_iter()
        .filter(|(id, _)| !of_the_home.contains_key(id))
        .map(|(_, by)| by)
        .collect();
    assert!(
        !unjoined.is_empty() && unjoined.iter().all(|by| *by == storage),
        "what it did before the join is not the home's: {unjoined:?}"
    );

    // The Owner's word joins it, in the same open: each fires once, however many runs were missed.
    join(&mut vault);
    assert_eq!(stands(&mut vault), (machine, storage, true));
    assert_eq!(phase(&mut vault), "Ready");
    assert_eq!(ran(&mut vault), (2, 1));
    let after = due(&mut vault);
    assert!(
        !after.contains_key(&once.key()),
        "a deadline that fired is done"
    );
    assert_eq!(after.len(), before.len() - 1);
    let beat = |rows: &BTreeMap<DueKey, DueRow>| rows[&DueKey::new(BEAT, None)].due_at();
    assert!(beat(&after).0 > vault.now());

    // It is the home at every later open too.
    vault.reopen();
    assert_eq!(stands(&mut vault), (machine, storage, true));
    assert_eq!(due(&mut vault), after);
    vault.machine.at(beat(&after).0);
    vault.ticks(6);
    assert_eq!(ran(&mut vault), (3, 1));
}

#[test]
fn a_join_that_an_end_of_the_process_cut_short_is_taken_in_at_the_next_open() {
    let mut vault = home();
    let machine = vault.host().gate().machine();
    let storage = restore(&mut vault);
    vault.done_by::<_, ()>(None, JOIN, &(), crate::open::vault_place());
    // No tick took the join in.
    vault.reopen();
    assert_eq!(stands(&mut vault), (storage, storage, true));
    vault.machine.later(2 * BEAT_MS);
    vault.ticks(6);
    assert_eq!(stands(&mut vault), (machine, storage, true));
    assert_eq!(
        (phase(&mut vault).as_str(), ran(&mut vault)),
        ("Ready", (2, 0))
    );
}

#[test]
fn a_restored_home_that_gives_the_home_to_another_machine_keeps_its_own_name() {
    let mut vault = home();
    let machine = vault.host().gate().machine();
    let storage = restore(&mut vault);
    join(&mut vault);
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let other = MachineId(second.host().gate().machine());
    vault.done_by::<_, ()>(
        None,
        Name::new("machine.pick_home"),
        &other,
        crate::open::vault_place(),
    );
    vault.exchange_with(&mut second);

    for _ in 0..2 {
        vault.reopen();
        assert_eq!(stands(&mut vault), (machine, storage, true));
        let machines = &vault.host().gate().folded.machine;
        assert_eq!(machines.effective_home(), Some(other));
        assert!(machines.is_in(&MachineId(machine)) && !machines.is_in(&MachineId(storage)));
        let seen: Vec<MachineSeen> = vault.done_by(
            None,
            Name::new("machine.read"),
            &(),
            crate::open::vault_place(),
        );
        let seen: Vec<(Id, bool)> = seen.iter().map(|one| (one.machine.0, one.home)).collect();
        assert!(
            seen.len() == 2 && seen.contains(&(machine, false)) && seen.contains(&(other.0, true)),
            "{seen:?}"
        );
    }
    assert_eq!(second.host().gate().machine(), other.0);
}

#[test]
fn a_join_lifts_no_reconnect_fence_that_the_restored_copy_saved() {
    for paired in [false, true] {
        for fenced in [false, true] {
            let mut vault = home();
            if paired {
                vault.agents_act_only_where_named();
            }
            let machine = vault.host().gate().machine();
            let storage = restore(&mut vault);
            assert_eq!(phase(&mut vault), "Fenced");
            if fenced {
                vault.with_subscriber(None, |gate, _, _| {
                    let why = gate.reconnect_state().reason.expect("a fence says why");
                    gate.rotate_reconnect_fence(why);
                });
            }
            let at_rest = ran(&mut vault);
            vault.machine.later(2 * AHEAD_MS);
            join(&mut vault);
            // The name is the join's to give; the fence is not its to lift.
            let (stood, fired) = if fenced {
                ("Fenced", at_rest)
            } else {
                ("Ready", (at_rest.0 + 1, at_rest.1 + 1))
            };
            let case = format!("paired {paired}, fenced {fenced}");
            assert_eq!(stands(&mut vault), (machine, storage, true), "{case}");
            assert_eq!(
                (phase(&mut vault).as_str(), ran(&mut vault)),
                (stood, fired),
                "{case}"
            );
            vault.reopen();
            vault.ticks(3);
            assert_eq!(
                (phase(&mut vault).as_str(), ran(&mut vault)),
                (stood, fired),
                "{case}, opened again"
            );
        }
    }
}
