//! The box's side of a retirement, against real folders and a real vault. Every file is a synthetic
//! one, in a folder of the test's own.
use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use host_node::forms::Forms;
use host_node::outside::retire::{Mounted, Site, step};
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::retire::*;
use pack_gpu_jobs::fleet::snapshot::{Load, Mount, Probe, Reading, Sample, Stamp};
use pack_gpu_jobs::{body, declaration, fleet};
use proofs_host::{Build, Vault, decode, done};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("host.test_retire"), &[name.as_bytes()])
}

fn frame(forms: &Forms, verb: Name, value: &impl serde::Serialize) -> ActInput {
    let text = serde_json::to_string(value).unwrap();
    let args = forms.args(&verb, &text, None).unwrap().unwrap();
    assert_eq!(args, postcard::to_allocvec(value).unwrap());
    ActInput {
        args,
        ..ActInput::default()
    }
}

/// Every file below, by its path, with its bytes.
fn tree(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        if meta.is_dir() {
            all.extend(tree(&path));
        } else if meta.is_file() {
            all.insert(path.clone(), fs::read(&path).unwrap());
        } else {
            all.insert(path, b"no plain file".to_vec());
        }
    }
    all
}

/// A lane and an archive on disk.
struct Disk {
    _all: TempDir,
    lane: PathBuf,
    archive: PathBuf,
}

impl Disk {
    fn new() -> Disk {
        let all = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(all.path()).unwrap();
        let (lane, archive) = (root.join("lane"), root.join("archive"));
        for folder in [&lane, &lane.join("deep/er"), &lane.join("bare"), &archive] {
            fs::create_dir_all(folder).unwrap();
        }
        for (name, bytes) in [
            ("one", &b"synthetic one"[..]),
            ("twin", b"synthetic one"),
            ("deep/two", &[7; 5000]),
            ("deep/er/none", b""),
        ] {
            fs::write(lane.join(name), bytes).unwrap();
        }
        Disk {
            _all: all,
            lane,
            archive,
        }
    }

    fn mounts(&self) -> BTreeMap<Id, Mounted> {
        [("data", &self.lane), ("kept", &self.archive)]
            .map(|(name, folder)| {
                let (volume, folder) = (id("disk"), folder.clone());
                (id(name), Mounted { volume, folder })
            })
            .into()
    }
}

/// What a process of the box or one of its disks does, given the lane and the archive. It can leave
/// a file open.
type Happens = fn(&Path, &Path) -> Option<File>;

/// A box whose vault answers what the test says. It can fall over at any question.
struct Fake {
    mounts: BTreeMap<Id, Mounted>,
    generation: Generation,
    work: Option<Vec<Work>>,
    now: Moment,
    asked: usize,
    falls_at: usize,
    /// From this question on another disk lies at this mount.
    swapped_at: usize,
    swapped: Id,
    /// From this question on the vault gives nothing.
    taken_at: usize,
    /// At this question something happens on the disk, before the box has its answer.
    happens_at: usize,
    happens: Happens,
    open: Option<File>,
}

impl Fake {
    fn asks(&mut self) {
        self.asked += 1;
        assert!(self.asked != self.falls_at, "the box falls over");
        if self.asked == self.happens_at {
            let [lane, archive] = ["data", "kept"].map(|name| &self.mounts[&id(name)].folder);
            self.open = (self.happens)(lane, archive);
        }
    }
}

impl Site for Fake {
    fn mounted(&mut self, mount: Id) -> Option<Mounted> {
        self.asks();
        let mut there = self.mounts.get(&mount).cloned();
        if mount == self.swapped && self.asked >= self.swapped_at {
            there.as_mut().unwrap().volume = id("another disk");
        }
        there
    }
    fn generation(&mut self) -> Option<Generation> {
        self.asks();
        Some(self.generation)
    }
    fn work(&mut self) -> Option<Vec<Work>> {
        self.asks();
        let given = self.work.clone();
        if self.asked < self.taken_at {
            given
        } else {
            Some(vec![])
        }
    }
    fn now(&mut self) -> Moment {
        self.now
    }
}

const BOOT: Generation = Generation {
    membership: 1,
    boot: 3,
};

fn order(files: Files) -> Order {
    let at = |name: &str| Mapped {
        mount: id(name),
        volume: id("disk"),
        lane: Place::whole_world(id("world")),
    };
    Order {
        request: id("request"),
        machine: id("box"),
        generation: BOOT,
        sources: vec![at("data")],
        archive: at("kept"),
        files,
        until: Moment(1_000),
        round: 0,
    }
}

/// A box that is asked to copy the lane.
fn fake(disk: &Disk, files: Files) -> Fake {
    Fake {
        mounts: disk.mounts(),
        generation: BOOT,
        work: Some(vec![Work::Archive(order(files))]),
        now: Moment(500),
        asked: 0,
        falls_at: usize::MAX,
        swapped_at: usize::MAX,
        swapped: id("kept"),
        taken_at: usize::MAX,
        happens_at: usize::MAX,
        happens: |_, _| None,
        open: None,
    }
}

/// The file as a process has it that writes its log there.
fn log_of(path: &Path) -> File {
    let mut options = OpenOptions::new();
    options.append(true).create(true).open(path).unwrap()
}

/// The lane archived and permitted, at a box that is given exactly that permit.
fn permitted(disk: &Disk, files: Files) -> (Fake, Permit) {
    let mut site = fake(disk, files);
    let word = step(&mut site, &Work::Archive(order(files))).expect("a word");
    let Said::Archived(proof) = &word.said else {
        panic!("a proof: {word:?}");
    };
    let permit = order(files).proved(proof, Moment(500)).expect("it holds");
    site.work = Some(vec![Work::Remove(permit.clone())]);
    (site, permit)
}

fn why_held(word: Option<Word>) -> Name {
    match word.expect("a word").said {
        Said::Held { why, .. } => why,
        other => panic!("the box holds: {other:?}"),
    }
}

/// Every content of the lane can be read back from the archive.
fn archive_holds(disk: &Disk, lane: &BTreeMap<PathBuf, Vec<u8>>) {
    let kept = tree(&disk.archive);
    for (path, bytes) in lane {
        let held = kept
            .iter()
            .any(|(at, b)| at.parent().unwrap().ends_with("objects") && b == bytes);
        assert!(held, "{} is in the archive", path.display());
    }
}

/// The node as a box: its vault says what it may do, its folders are real.
struct Node<'a> {
    vault: &'a mut Vault,
    forms: &'a Forms,
    mounts: BTreeMap<Id, Mounted>,
    lane: Place,
}

impl Site for Node<'_> {
    fn mounted(&mut self, mount: Id) -> Option<Mounted> {
        self.mounts.get(&mount).cloned()
    }
    fn generation(&mut self) -> Option<Generation> {
        Some(BOOT)
    }
    fn work(&mut self) -> Option<Vec<Work>> {
        let asked = frame(self.forms, WORK, &());
        let (output, _) = done(self.vault.owner_frame(WORK, asked, self.lane), &WORK);
        let work: Vec<Work> = decode(&output);
        let shown = self.forms.output(&WORK, &output);
        assert_eq!(shown, Some(serde_json::json!(work)));
        Some(work)
    }
    fn now(&mut self) -> Moment {
        Moment(self.vault.now())
    }
}

struct Pair {
    forms: Forms,
    home: Vault,
    node: Vault,
    lane: Place,
    seq: u64,
}

impl Pair {
    fn open() -> Pair {
        let forms = Forms::of(
            &core_gate::tables::core_decl().unwrap(),
            &[declaration()],
            &[pack_gpu_jobs::forms],
        );
        let mut home = Vault::open(Build::default().with_pack(declaration(), body()));
        home.install(&declaration());
        home.never_ask_for_reversible_work();
        let mut node = home.pair_a_second_machine();
        let powers = [fleet::REPORT, REPORT, WORK];
        home.give(node.this_machine(), None, &powers, Reach::Vault);
        home.give_a_full_copy(&mut node);
        let list = |what: &[&str]| {
            let texts = what.iter().map(|w| Value::Text((*w).into()));
            Value::List(texts.collect())
        };
        let may = [
            (id("data").to_hex(), list(&["read", "destroy"])),
            (id("kept").to_hex(), list(&["archive"])),
        ];
        let change = home.set(None, MAY, Value::Map(may.into()));
        home.done_or_confirmed(change, &Name::new("setting.set"));
        let lane = Place::whole_world(id("world"));
        Pair {
            forms,
            home,
            node,
            lane,
            seq: 0,
        }
    }

    /// The box says what it maps; the home machine hears it and runs what is due.
    fn beat(&mut self) {
        self.seq += 1;
        let mount = |name: &str, role| Mount {
            id: id(name),
            role,
            volume: id("disk"),
            lane: self.lane,
            floor: 0,
            booked: 0,
            quota: None,
        };
        let mounts = [
            mount("data", Name::new("data")),
            mount("kept", ROLE_ARCHIVE),
        ];
        let probe = |mount| Probe {
            mount,
            elapsed_ms: 1,
            result: Some(Reading {
                total: 200_000,
                free: 150_000,
                used: 50_000,
                folders: vec![],
            }),
        };
        let sample = Sample {
            stamp: Stamp {
                machine: self.node.this_machine().id,
                membership: BOOT.membership,
                boot: BOOT.boot,
                seq: self.seq,
                at: Moment(self.node.now()),
            },
            load: Load {
                threads: None,
                ram: None,
                unheld_mib: None,
                load_milli: None,
                pressure: None,
                cards: vec![],
                running: vec![],
                strengths: vec![],
            },
            probes: mounts.into_iter().map(probe).collect(),
        };
        let sample = frame(&self.forms, fleet::REPORT, &sample);
        let sent = self.node.owner_frame(fleet::REPORT, sample, self.lane);
        done(sent, &fleet::REPORT);
        self.home.exchange_with(&mut self.node);
        self.home.tick_after(31_000);
        self.home.exchange_with(&mut self.node);
    }

    fn node(&mut self, disk: &Disk) -> Node<'_> {
        Node {
            vault: &mut self.node,
            forms: &self.forms,
            mounts: disk.mounts(),
            lane: self.lane,
        }
    }

    fn tell(&mut self, word: &Word) {
        let word = frame(&self.forms, REPORT, word);
        let (_, receipt) = done(self.node.owner_frame(REPORT, word, self.lane), &REPORT);
        assert_eq!(receipt.actor, self.node.this_machine());
        for _ in 0..3 {
            self.beat();
        }
    }

    fn standing(&mut self, request: Id) -> Standing {
        let page = Page {
            request: Some(request),
            offset: 0,
            limit: 1,
        };
        let page = frame(&self.forms, READ, &page);
        let (output, _) = done(self.home.owner_frame(READ, page, self.lane), &READ);
        let mut seen: Vec<Standing> = decode(&output);
        let shown = self.forms.output(&READ, &output);
        assert_eq!(shown, Some(serde_json::json!(seen)));
        seen.pop().expect("the request stands")
    }
}

#[test]
fn adapter_round_trip() {
    let (disk, mut pair) = (Disk::new(), Pair::open());
    let lane = tree(&disk.lane);
    pair.beat();
    let asked = frame(&pair.forms, RETIRE, &Ask::default());
    let (output, _) = done(pair.home.owner_frame(RETIRE, asked, pair.lane), &RETIRE);
    let request: Id = decode(&output);
    assert_eq!(
        pair.forms.output(&RETIRE, &output),
        Some(serde_json::json!(request))
    );
    pair.beat();

    // The copy: both sides are proved, and the lane is as it was.
    let mut site = pair.node(&disk);
    let work = site.work().unwrap();
    let [Work::Archive(order)] = &work[..] else {
        panic!("one lane to copy: {work:?}");
    };
    let machine = order.machine;
    let word = step(&mut site, &work[0]).expect("a word");
    let Said::Archived(proof) = &word.said else {
        panic!("a proof: {word:?}");
    };
    assert_eq!((proof.source.files, proof.source.bytes), (4, 5026));
    assert_eq!(proof.source, proof.archive);
    assert_eq!(tree(&disk.lane), lane);
    archive_holds(&disk, &lane);
    pair.tell(&word);

    // The removal: exactly these files, and the empty folder that nobody proved stays.
    let mut site = pair.node(&disk);
    let work = site.work().unwrap();
    let [Work::Remove(permit)] = &work[..] else {
        panic!("one lane to remove: {work:?}");
    };
    let word = step(&mut site, &work[0]).expect("a word");
    let Said::Removed(receipt) = word.said.clone() else {
        panic!("a receipt: {word:?}");
    };
    assert_eq!(receipt.removed, *permit.files());
    assert_eq!(tree(&disk.lane), BTreeMap::new());
    assert!(disk.lane.join("bare").is_dir() && !disk.lane.join("deep").exists());
    archive_holds(&disk, &lane);
    // The word was lost on its way: the box says it again, and does nothing.
    assert_eq!(step(&mut site, &work[0]), Some(word.clone()));
    let permit = permit.clone();
    pair.tell(&word);

    let standing = pair.standing(request);
    let [(at, Some(progress))] = &standing.boxes[..] else {
        panic!("one box: {standing:?}");
    };
    let Step::Retired(retired) = &progress.step else {
        panic!("it is retired: {progress:?}");
    };
    assert_eq!(*at, machine);
    assert_eq!((retired.permit(), retired.receipt()), (&permit, &receipt));
    assert_eq!(pair.node(&disk).work(), Some(vec![]));
    pair.home.reopen();
    assert_eq!(pair.standing(request), standing, "after a restart");
    assert_eq!(pair.node.this_machine(), Holder::machine(machine));
}

#[test]
fn what_is_not_as_it_was_proved_stays() {
    type Fault = fn(&Disk, &mut Fake);
    let faults: Vec<(&str, Option<Name>, Fault)> = vec![
        ("other bytes", Some(why::CHANGED), |disk, _| {
            fs::write(disk.lane.join("one"), b"synthetic two").unwrap();
        }),
        ("a new file", Some(why::CHANGED), |disk, _| {
            fs::write(disk.lane.join("deep/new"), b"new").unwrap();
        }),
        ("a missing file", Some(why::CHANGED), |disk, _| {
            fs::remove_file(disk.lane.join("one")).unwrap();
        }),
        ("a link", Some(why::UNREADABLE), |disk, _| {
            std::os::unix::fs::symlink(&disk.archive, disk.lane.join("link")).unwrap();
        }),
        ("a spoiled copy", Some(why::PARTIAL), |disk, _| {
            let kept = tree(&disk.archive);
            let spoiled = kept.iter().find(|(_, bytes)| bytes.len() == 5000);
            fs::write(spoiled.unwrap().0, [8; 5000]).unwrap();
        }),
        ("a lost copy", Some(why::PARTIAL), |disk, _| {
            let kept = tree(&disk.archive);
            let lost = kept.iter().find(|(_, bytes)| bytes.len() == 5000);
            fs::remove_file(lost.unwrap().0).unwrap();
        }),
        ("a lost list", Some(why::PARTIAL), |disk, _| {
            let kept = tree(&disk.archive).into_keys();
            for list in kept.filter(|p| p.extension().is_some_and(|e| e == "files")) {
                fs::remove_file(list).unwrap();
            }
        }),
        ("a new boot", Some(why::CHANGED), |_, site| {
            site.generation.boot += 1;
        }),
        ("no permit any more", Some(why::WITHDRAWN), |_, site| {
            site.work = Some(vec![]);
        }),
        (
            "a vault that can not be asked",
            Some(why::WITHDRAWN),
            |_, site| {
                site.work = None;
            },
        ),
        ("a time that is over", Some(why::WITHDRAWN), |_, site| {
            site.now = Moment(1_000);
        }),
        // What an earlier try left on a disk that is away can not be known: nothing is said.
        ("another archive", None, |_, site| site.swapped_at = 0),
        ("no archive", None, |_, site| {
            site.mounts.remove(&id("kept"));
        }),
        ("no lane", None, |_, site| {
            site.mounts.remove(&id("data"));
        }),
    ];
    for (name, expected, fault) in faults {
        let disk = Disk::new();
        let (mut site, permit) = permitted(&disk, Files::All);
        fault(&disk, &mut site);
        let lane = tree(&disk.lane);
        let word = step(&mut site, &Work::Remove(permit));
        match expected {
            Some(why) => assert_eq!(why_held(word), why, "{name}"),
            None => assert_eq!(word, None, "{name}"),
        }
        assert_eq!(tree(&disk.lane), lane, "{name}: every file stays");
    }
}

thread_local! {
    static QUIET_PANIC: Cell<bool> = const { Cell::new(false) };
}

/// Silence the simulated fall on this thread, not the failures of other tests.
struct QuietPanic(bool);

impl QuietPanic {
    fn enter() -> Self {
        static INSTALL: Once = Once::new();
        INSTALL.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                if !QUIET_PANIC.with(Cell::get) {
                    previous(info);
                }
            }));
        });
        Self(QUIET_PANIC.replace(true))
    }
}

impl Drop for QuietPanic {
    fn drop(&mut self) {
        QUIET_PANIC.set(self.0);
    }
}

/// The box can fall over between any two questions, or one of its two disks go away: then it says
/// nothing. Whatever it left, the next try ends with all files in place, or with all of them gone
/// and the one receipt.
#[test]
fn a_fall_at_any_moment_leaves_all_or_nothing() {
    let faults = [None, Some("kept"), Some("data")];
    let ways = faults.map(|away| [(away, true), (away, false)]).concat();
    for at in 1.. {
        let mut undisturbed = 0;
        for (away, go) in &ways {
            let disk = Disk::new();
            let lane = tree(&disk.lane);
            let (mut site, permit) = permitted(&disk, Files::All);
            site.asked = 0;
            match away {
                None => site.falls_at = at,
                Some(name) => (site.swapped, site.swapped_at) = (id(name), at),
            }
            let work = Work::Remove(permit.clone());
            let first = {
                let _quiet = QuietPanic::enter();
                catch_unwind(AssertUnwindSafe(|| step(&mut site, &work)))
            };
            if let Ok(Some(word)) = &first {
                assert!(matches!(word.said, Said::Removed(_)), "{away:?}: {word:?}");
                undisturbed += 1;
            }
            archive_holds(&disk, &lane);
            let mut kept = tree(&disk.archive).into_keys();
            let decided = kept.any(|path| path.extension().is_some_and(|e| e == "done"));
            (site.falls_at, site.swapped_at) = (usize::MAX, usize::MAX);
            let next = if *go { work } else { Work::Stop(permit) };
            let word = step(&mut site, &next).expect("a word");
            if *go || decided {
                assert!(matches!(word.said, Said::Removed(_)), "{word:?}");
                assert_eq!(tree(&disk.lane), BTreeMap::new());
            } else {
                assert_eq!(why_held(Some(word)), why::WITHDRAWN);
                assert_eq!(tree(&disk.lane), lane);
            }
            archive_holds(&disk, &lane);
        }
        if undisturbed == ways.len() {
            assert!(at > 16, "it was disturbed at every question: {at}");
            return;
        }
    }
}

fn aside(disk: &Disk, permit: &Permit) -> PathBuf {
    let folder = format!(".retire-{}", permit.id().to_hex());
    disk.lane.join(folder)
}

#[test]
fn a_decided_removal_is_finished_as_it_was_proved() {
    // As after a fall between the decision and the last removal: one file still lies aside.
    let fallen = |left: &[u8]| {
        let disk = Disk::new();
        let (mut site, permit) = permitted(&disk, Files::All);
        let work = Work::Remove(permit.clone());
        let word = step(&mut site, &work).expect("a word");
        let at = aside(&disk, &permit).join("one");
        fs::create_dir(at.parent().unwrap()).unwrap();
        fs::write(&at, left).unwrap();
        (disk, site, permit, word, at)
    };
    // It is finished although the permit is not given any more: it was decided while it was.
    let (disk, mut site, permit, word, at) = fallen(b"synthetic one");
    site.work = Some(vec![]);
    // Not while a disk is away: it went after the first look at both.
    (site.asked, site.swapped_at) = (0, 3);
    assert_eq!(step(&mut site, &Work::Stop(permit.clone())), None);
    assert!(at.is_file());
    site.swapped_at = usize::MAX;
    assert_eq!(step(&mut site, &Work::Stop(permit)), Some(word));
    assert_eq!(tree(&disk.lane), BTreeMap::new());

    // Not when it was written to since, nor when the archive has lost anything.
    let (_disk, mut site, permit, _, at) = fallen(b"synthetic, and more");
    assert_eq!(step(&mut site, &Work::Remove(permit)), None);
    assert!(at.is_file());
    let (disk, mut site, permit, _, at) = fallen(b"synthetic one");
    let mut kept = tree(&disk.archive).into_iter();
    let (object, _) = kept.find(|(_, bytes)| bytes.len() == 5000).unwrap();
    fs::remove_file(object).unwrap();
    assert_eq!(step(&mut site, &Work::Remove(permit)), None);
    assert!(at.is_file());
}

#[test]
fn a_taken_name_is_not_written_over() {
    // As after a fall before the decision, while new files took two of the names that lie aside.
    let disk = Disk::new();
    let (mut site, permit) = permitted(&disk, Files::All);
    let aside = aside(&disk, &permit);
    for name in ["deep/er/none", "deep/two", "one", "twin"] {
        let at = aside.join(name);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::rename(disk.lane.join(name), at).unwrap();
    }
    fs::remove_dir_all(disk.lane.join("deep")).unwrap();
    for name in ["one", "deep"] {
        fs::write(disk.lane.join(name), b"newer").unwrap();
    }
    let word = step(&mut site, &Work::Remove(permit));
    assert_eq!(why_held(word), why::CHANGED);
    let left = tree(&disk.lane);
    let bytes = |at: PathBuf| left.get(&at).map(Vec::as_slice);
    assert_eq!(bytes(disk.lane.join("one")), Some(&b"newer"[..]));
    assert_eq!(bytes(disk.lane.join("deep")), Some(&b"newer"[..]));
    assert_eq!(bytes(disk.lane.join("twin")), Some(&b"synthetic one"[..]));
    assert_eq!(bytes(aside.join("one")), Some(&b"synthetic one"[..]));
    assert_eq!(bytes(aside.join("deep/two")), Some(&[7; 5000][..]));
    assert_eq!(bytes(aside.join("deep/er/none")), Some(&b""[..]));
    assert_eq!(left.len(), 6);

    // The next order takes them all, where they lie.
    let next = Order {
        round: 1,
        ..order(Files::All)
    };
    site.work = Some(vec![Work::Archive(next.clone())]);
    let word = step(&mut site, &Work::Archive(next.clone())).expect("a word");
    let Said::Archived(proof) = &word.said else {
        panic!("a proof: {word:?}");
    };
    assert_eq!(proof.source.files, 6);
    let permit = next.proved(proof, Moment(500)).expect("it holds");
    site.work = Some(vec![Work::Remove(permit.clone())]);
    let word = step(&mut site, &Work::Remove(permit)).expect("a word");
    assert!(matches!(word.said, Said::Removed(_)), "{word:?}");
    assert_eq!(tree(&disk.lane), BTreeMap::new());
    archive_holds(&disk, &left);
}

/// Builds leave files with two names. A move of one changes what the system says of the other too.
#[test]
fn a_file_goes_with_both_its_names() {
    let disk = Disk::new();
    let elsewhere = disk.lane.with_file_name("elsewhere");
    for (name, new) in [
        ("deep/two", disk.lane.join("too")),
        ("one", elsewhere.clone()),
    ] {
        fs::hard_link(disk.lane.join(name), new).unwrap();
    }
    let lane = tree(&disk.lane);
    let (mut site, permit) = permitted(&disk, Files::All);
    // The vault takes its permit back at the last question: both names come back.
    let work = Work::Remove(permit);
    (site.asked, site.taken_at) = (0, 2 + 2 + 4 + 4 + 4);
    assert_eq!(why_held(step(&mut site, &work)), why::WITHDRAWN);
    assert_eq!(tree(&disk.lane), lane);
    site.taken_at = usize::MAX;
    let word = step(&mut site, &work).expect("a word");
    assert!(matches!(word.said, Said::Removed(_)), "{word:?}");
    assert_eq!(tree(&disk.lane), BTreeMap::new());
    assert_eq!(fs::read(elsewhere).unwrap(), b"synthetic one");
    archive_holds(&disk, &lane);
}

/// The disks and the vault are asked before each copy: once one of them says no, nothing more is
/// written to the archive.
#[test]
fn a_copy_stops_where_the_archive_or_the_lane_can_not_be_told() {
    let files = Files::All;
    let work = Work::Archive(order(files));
    // Two questions find the places, and a check asks four: the archive is the second of them, the
    // vault the last. One check goes before the lane is listed and one after.
    for (vault, last_before_a_write) in [(false, 2 + 4 + 2), (true, 2 + 4 + 4)] {
        for at in 1.. {
            let disk = Disk::new();
            let mut site = fake(&disk, files);
            *(if vault {
                &mut site.taken_at
            } else {
                &mut site.swapped_at
            }) = at;
            let word = step(&mut site, &work);
            assert_eq!(tree(&disk.lane).len(), 4);
            if let Said::Archived(proof) = &word.as_ref().expect("a word").said {
                match order(files).proved(proof, Moment(500)) {
                    // Swapped after the last look: the proof names the disk that was there.
                    Err(why) => assert_eq!((why, vault), (why::CHANGED, false)),
                    Ok(_) => {
                        assert!(at > last_before_a_write + 16, "each copy asks again");
                        break;
                    }
                }
                continue;
            }
            let why = if vault { why::WITHDRAWN } else { why::CHANGED };
            assert_eq!(why_held(word), why);
            let made = fs::read_dir(&disk.archive).unwrap().next().is_some();
            assert_eq!(made, at > last_before_a_write, "not even a folder: {at}");
            // Two of the four files are alike, and the archive holds each content once.
            let copies = at.saturating_sub(last_before_a_write + 1) / 4;
            let kept = tree(&disk.archive).into_keys();
            let objects = kept.filter(|path| path.parent().unwrap().ends_with("objects"));
            assert_eq!(objects.count(), copies.min(3), "from question {at} on");
        }
    }
    let disk = Disk::new();
    std::os::unix::fs::symlink("one", disk.lane.join("link")).unwrap();
    let word = step(&mut fake(&disk, files), &work);
    assert_eq!(why_held(word), why::UNREADABLE);
    // An archive inside the lane would be removed with it.
    let disk = Disk::new();
    let mut site = fake(&disk, files);
    let inside = disk.lane.join("deep");
    site.mounts.get_mut(&id("kept")).unwrap().folder = inside;
    assert_eq!(why_held(step(&mut site, &work)), why::MOUNT_UNKNOWN);
}

/// A box that is to remove the lane, or else to copy it.
fn at_work(disk: &Disk, removes: bool) -> (Fake, Work) {
    let files = Files::All;
    if !removes {
        return (fake(disk, files), Work::Archive(order(files)));
    }
    let (site, permit) = permitted(disk, files);
    (site, Work::Remove(permit))
}

/// A process puts a link in the place of a folder at any moment. What it leads to looks just like
/// that folder, but it is not the lane's.
#[test]
fn a_link_in_the_way_leads_nowhere() {
    let links: Happens = |lane, _| {
        let [was, other] = ["was", "other"].map(|name| lane.with_file_name(name));
        if fs::rename(lane.join("deep"), was).is_ok() {
            std::os::unix::fs::symlink(other, lane.join("deep")).unwrap();
        }
        None
    };
    for (removes, withdrawn) in [(false, false), (true, false), (true, true)] {
        let mut stopped = 0;
        for at in 1.. {
            let disk = Disk::new();
            let other = disk.lane.with_file_name("other");
            fs::create_dir_all(other.join("er")).unwrap();
            fs::copy(disk.lane.join("deep/two"), other.join("two")).unwrap();
            let lane = tree(&disk.lane);
            let (mut site, work) = at_work(&disk, removes);
            (site.asked, site.happens_at, site.happens) = (0, at, links);
            if withdrawn {
                site.taken_at = at;
            }
            let word = step(&mut site, &work).expect("a word");
            assert!(
                other.join("two").is_file() && other.join("er").is_dir(),
                "{removes} at {at}: {word:?}"
            );
            if removes {
                archive_holds(&disk, &lane);
            }
            if site.asked < at {
                assert!(1 < stopped && stopped < at, "{stopped} of {at}");
                break;
            }
            stopped += usize::from(matches!(word.said, Said::Held { .. }));
        }
    }
}

/// A disk goes away right after the box was told that it is there. Its path leads to the empty
/// folder then that it was mounted over: nothing is written there, and it passes for no lane that
/// is removed.
#[test]
fn the_folder_below_a_mount_is_not_taken_for_it() {
    fn away(folder: &Path) -> Option<File> {
        fs::rename(folder, folder.with_extension("away")).unwrap();
        fs::create_dir(folder).unwrap();
        None
    }
    let lane_goes: Happens = |lane, _| away(lane);
    let archive_goes: Happens = |_, archive| away(archive);
    let ways = [("data", lane_goes), ("kept", archive_goes)];
    for (name, goes, removes) in ways.map(|(n, g)| [(n, g, false), (n, g, true)]).concat() {
        for at in 1.. {
            let disk = Disk::new();
            let (mut site, work) = at_work(&disk, removes);
            (site.asked, site.happens_at, site.happens) = (0, at, goes);
            (site.swapped, site.swapped_at) = (id(name), at + 1);
            let word = step(&mut site, &work);
            if site.asked < at {
                assert!(at > 16, "it was asked at every step: {at}");
                break;
            }
            let below = &site.mounts[&id(name)].folder;
            let made = fs::read_dir(below).unwrap().next();
            assert!(made.is_none(), "{name} at {at}: {made:?}");
            let ended = match word.map(|word| word.said) {
                None => !removes,
                Some(Said::Held { why, .. }) => removes || why != why::CHANGED,
                Some(Said::Archived(proof)) => {
                    let proved = order(Files::All).proved(&proof, Moment(500));
                    proved.is_ok()
                }
                Some(Said::Removed(_)) => true,
            };
            // Only after the last look at that disk.
            assert!(!ended || at + 2 > site.asked, "{name} at {at}, {removes}");
        }
    }
}

/// A process opens its log at any moment of a removal and writes to it when that is over.
#[test]
fn nothing_a_process_writes_is_lost() {
    let files = Files::All;
    let disk = Disk::new();
    let log = disk.lane.join("one");
    let (mut site, open) = (fake(&disk, files), log_of(&log));
    let word = step(&mut site, &Work::Archive(order(files)));
    assert_eq!(why_held(word), why::LEASED, "old and silent, and in use");
    assert_eq!(tree(&disk.archive), BTreeMap::new());
    drop(open);

    let mut removed = 0;
    for opens_at in 1.. {
        let disk = Disk::new();
        let log = disk.lane.join("one");
        // Who only reads a file loses nothing with its name.
        let _reader = File::open(&log).unwrap();
        let (mut site, permit) = permitted(&disk, files);
        (site.asked, site.happens_at) = (0, opens_at);
        site.happens = |lane, _| Some(log_of(&lane.join("one")));
        let word = step(&mut site, &Work::Remove(permit)).expect("a word");
        match word.said {
            Said::Removed(_) => removed += 1,
            said => assert!(matches!(said, Said::Held { why, .. } if why == why::LEASED)),
        }
        let Some(mut open) = site.open.take() else {
            assert!(
                1 < removed && removed < opens_at,
                "it opened its log on both sides"
            );
            break;
        };
        open.write_all(b", and more").unwrap();
        let now = fs::read(&log).unwrap();
        assert!(
            now.ends_with(b", and more"),
            "opened at question {opens_at}"
        );
    }
}

#[test]
fn only_what_is_cold_goes_unasked() {
    let disk = Disk::new();
    let pause = || std::thread::sleep(Duration::from_millis(30));
    pause();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let cold = Moment(now.as_millis() as u64);
    pause();
    fs::write(disk.lane.join("fresh"), b"a service still writes here").unwrap();
    let _silent = log_of(&disk.lane.join("twin"));

    let files = Files::AllUnchangedSince(cold);
    let whole = Work::Archive(order(files));
    let word = step(&mut fake(&disk, files), &whole).expect("a word");
    assert!(word.warm.is_some_and(|warm| warm > cold), "{word:?}");
    assert_eq!(why_held(Some(word)), why::WARM);

    let (mut site, permit) = permitted(&disk, Files::UnchangedSince(cold));
    assert_eq!(
        permit.files().files,
        3,
        "what is fresh and what is open stay"
    );
    let word = step(&mut site, &Work::Remove(permit)).expect("a word");
    assert!(matches!(word.said, Said::Removed(_)), "{word:?}");
    assert!(word.warm.is_some_and(|warm| warm > cold));
    let left: Vec<PathBuf> = tree(&disk.lane).into_keys().collect();
    assert_eq!(left, ["fresh", "twin"].map(|name| disk.lane.join(name)));
    assert!(
        disk.lane.join("deep/er").is_dir(),
        "the service's folders stay"
    );
}
