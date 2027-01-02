//! A vault's image landed into an empty folder, opened with the home's own keys: what was scheduled is still scheduled,
//! waits for the join, and then fires, a repeating job and a one-time deadline alike.

use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint,
    Pin, Undo, VerbDecl, Version, armed_about,
};
use core_base::register::{Name, Refusal};
use core_decls::schedule::{JobDecl, When};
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
    d.kinds = [ASKED, RAN].map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table)).to_vec();
    d.effects = vec![EffectDecl { name: WROTE, guarded: false }];
    let form = Name::new("chimes.form");
    d.verbs = [ASK, ONCE, BEAT]
        .map(|verb| VerbDecl::write(verb, form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::Unstated, &[WROTE]))
        .to_vec();
    d.jobs = vec![
        JobDecl::new(BEAT, When::Every { period_ms: BEAT_MS }).on_the_home_machine().may_be_taken_again(),
        JobDecl::new(ONCE, When::PerArming).at_its_subject().on_the_home_machine().may_be_taken_again().under_power(ONCE),
    ];
    d.grant_asked = GrantAsked { powers: [ONCE, BEAT].into_iter().collect() };
    d
}

impl CompiledBody for Chimes {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &ASK {
            let key = RowKey::new(ASKED, b"the deadline".to_vec());
            let batch = Batch::new().put(Draft::of(key.clone(), ASKED, cx.place, &()));
            return Ok(Answer { batch, ..Answer::default() }.arming(ONCE, key, Moment(cx.at.0 + AHEAD_MS)));
        }
        if name == &ONCE {
            assert_eq!(armed_about(input)?.key, b"the deadline", "the restored row still says what it is about");
        }
        let key = RowKey::new(RAN, cx.act.to_stored().to_vec());
        Ok(Answer { batch: Batch::new().put(Draft::of(key, RAN, cx.place, name)), ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn due(vault: &mut Vault) -> BTreeMap<DueKey, DueRow> {
    let view = vault.host().gate().store_snapshot();
    let rows: Vec<_> = view.scan(&TABLE_DUE, b"").into_iter().map(|(_, row)| DueRow::from_row(&row).expect("a due row")).collect();
    let mut index: Vec<_> = rows.iter().map(|row| row.key().index_key(row.due_at()).key).collect();
    index.sort();
    let indexed: Vec<_> = view.scan(&TABLE_DUE_INDEX, b"").into_iter().map(|(key, _)| key).collect();
    assert_eq!(indexed, index, "the due index says what the due rows say");
    rows.into_iter().map(|row| (row.key(), row)).collect()
}

/// How often each job ran, in the rows this copy holds.
fn ran(vault: &mut Vault) -> (usize, usize) {
    let rows = vault.host().gate().store_snapshot().scan(&RAN, b"");
    let jobs: Vec<Name> = rows.iter().map(|(_, row)| row.read().expect("a firing")).collect();
    let of = |job: &Name| jobs.iter().filter(|ran| *ran == job).count();
    (of(&BEAT), of(&ONCE))
}

#[test]
fn a_restored_home_keeps_its_schedule_waits_for_the_join_and_then_fires_each_job_once() {
    let declaration = chimes();
    let mut vault = Vault::open(Build::default().with_pack(declaration.clone(), Chimes(declaration.clone())));
    vault.install(&declaration);
    let home = vault.host().gate().machine();
    let owner = vault.owner_person();
    vault.done_by::<_, ()>(None, ASK, &(), crate::open::vault_place());
    let before = due(&mut vault);
    let of_chimes = |rows: &BTreeMap<DueKey, DueRow>| rows.keys().filter(|key| key.job.is_under(&PACK)).count();
    assert_eq!(of_chimes(&before), 2);
    let once = before.values().find(|row| row.key().job == ONCE).expect("the deadline is armed").clone();
    // A repeating job is due at its arming, so the home ran it once before the image.
    assert_eq!(ran(&mut vault), (1, 0));
    let source = vault.host().gate().store_snapshot();
    vault.close();

    // The image, into an empty folder beside a copy of the keys, as `host restore` lands it.
    let restored = Machine::beside(&vault.machine);
    std::fs::create_dir_all(restored.keys()).unwrap();
    for file in std::fs::read_dir(vault.machine.keys()).unwrap() {
        let file = file.unwrap();
        if file.file_type().unwrap().is_file() {
            std::fs::copy(file.path(), restored.keys().join(file.file_name())).unwrap();
        }
    }
    let kinds: Vec<KindDecl> = [crate::tables::core_decl().unwrap().kinds, declaration.kinds.clone()].concat();
    let (key, now) = (FileKey::generate(), Moment(vault.now() + 10 * BEAT_MS));
    let image = copies::seal_image(&source, ImageForm::Backup, &kinds, &key, None, Moment(vault.now())).unwrap();
    let storage = core_base::fingerprint::Id::of(crate::open::PURPOSE_FRESH, &[b"the restored copy"]);
    {
        let (store, mut writer) = restored.closed_store_with_writer();
        let stamp = Stamp { who: owner.0, when: now, basis: image.content, machine: storage };
        let first = Batch::new().put(core_rows::store::storage_id_draft(storage, core_vault::log::log_place()));
        writer.apply(core_rows::store::Change::from_batch(first, &stamp)).unwrap();
        let facts = RestoreFacts { kinds: &kinds, custody: &KeyCustody::default(), now, by: owner.0, zones: &core_schedule::NO_ZONE };
        let landed = copies::land_into_empty(&store.snapshot(), &image, &key, &facts).unwrap();
        writer.apply(landed.into_change(&stamp)).unwrap();
    }
    restored.at(now.0);
    vault.machine = restored;
    vault.reopen();

    // The same schedule, under the home's own name and a storage id of its own; nothing of it starts.
    let back = due(&mut vault);
    assert_eq!(back.keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>());
    assert_eq!(back[&once.key()], once, "the deadline stands whole");
    let gate = vault.host().gate();
    assert_eq!((gate.machine(), gate.copy.storage, gate.copy.joined), (home, storage, false));
    vault.machine.later(2 * AHEAD_MS);
    let _ = vault.tick_reports(3);
    assert_eq!(ran(&mut vault), (1, 0), "nothing that came with the image starts before the join");
    assert_eq!(due(&mut vault), back, "and nothing is armed beside it");

    // The Owner's word joins it, in the same open: each fires once, however many runs were missed.
    vault.done_by::<_, ()>(None, Name::new("replica.no_other_machine_left"), &(), crate::open::vault_place());
    vault.ticks(6);
    assert!(vault.host().gate().copy.joined);
    assert_eq!(ran(&mut vault), (2, 1));
    let after = due(&mut vault);
    assert!(!after.contains_key(&once.key()), "a deadline that fired is done");
    assert_eq!(after.len(), before.len() - 1);
    let beat = |rows: &BTreeMap<DueKey, DueRow>| rows[&DueKey::new(BEAT, None)].due_at();
    assert!(beat(&after).0 > vault.now());

    // It is the home at every later open too.
    vault.reopen();
    assert_eq!(vault.host().gate().machine(), home);
    assert_eq!(due(&mut vault), after);
    vault.machine.at(beat(&after).0);
    vault.ticks(6);
    assert_eq!(ran(&mut vault), (3, 1));
}
