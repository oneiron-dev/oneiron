//! A retirement is durable across loss of a disk, a permit or the process itself.
#[path = "node_service/jobs.rs"]
mod jobs;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use host_node::forms::Forms;
use host_node::outside::retire::{Mounted, Site, step};
use jobs::frame;
use pack_gpu_jobs::fleet;
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::retire::*;
use pack_gpu_jobs::fleet::snapshot::{Load, Mount, Probe, Reading, Sample, Stamp};
use proofs_host::{Vault, decode, done};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
#[cfg(target_os = "linux")]
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("host.test_retire"), &[name.as_bytes()])
}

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
            let link = fs::read_link(&path).unwrap();
            all.insert(path, link.into_os_string().into_encoded_bytes());
        }
    }
    all
}

struct Disk {
    _all: TempDir,
    lane: PathBuf,
    archive: PathBuf,
}

impl Disk {
    fn empty() -> Disk {
        let all = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(all.path()).unwrap();
        let (lane, archive) = (root.join("lane"), root.join("archive"));
        for folder in [&lane.join("bare"), &archive] {
            fs::create_dir_all(folder).unwrap();
        }
        Disk {
            _all: all,
            lane,
            archive,
        }
    }

    fn populated() -> Disk {
        let disk = Self::empty();
        fs::create_dir_all(disk.lane.join("deep/er")).unwrap();
        for (name, bytes) in [
            ("one", &b"synthetic one"[..]),
            ("twin", b"synthetic one"),
            ("deep/two", &[7; 5000]),
            ("deep/er/none", b""),
        ] {
            fs::write(disk.lane.join(name), bytes).unwrap();
        }
        disk
    }

    // A Linux lease establishes that a file has no writers. macOS refuses
    // when it can't inspect every process, so only an empty lane is portable.
    fn removable() -> Disk {
        if cfg!(target_os = "linux") {
            Self::populated()
        } else {
            Self::empty()
        }
    }

    #[cfg(target_os = "linux")]
    fn large_object(&self) -> PathBuf {
        let mut files = tree(&self.archive)
            .into_iter()
            .filter(|(_, bytes)| bytes.len() == 5000);
        let object = files.next().unwrap().0;
        assert!(files.next().is_none(), "a second copy");
        object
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

// A simulated power loss can interrupt any Site call.
type Event = Box<dyn FnOnce(&mut Fake)>;

struct Fake {
    mounts: BTreeMap<Id, Mounted>,
    generation: Generation,
    work: Option<Vec<Work>>,
    now: Moment,
    asked: usize,
    event: Option<(usize, Event)>,
    #[cfg(target_os = "linux")]
    open: Option<File>,
}

impl Fake {
    fn on(&mut self, at: usize, event: impl FnOnce(&mut Fake) + 'static) {
        assert!(at > self.asked);
        self.event = Some((at, Box::new(event)));
    }

    fn asks(&mut self) {
        self.asked += 1;
        if let Some((_, run)) = self.event.take_if(|(at, _)| *at == self.asked) {
            run(self);
        }
    }

    fn swap(&mut self, name: &str) {
        self.mounts.get_mut(&id(name)).unwrap().volume = id("another disk");
    }
}

impl Site for Fake {
    fn mounted(&mut self, mount: Id) -> Option<Mounted> {
        self.asks();
        self.mounts.get(&mount).cloned()
    }
    fn generation(&mut self) -> Option<Generation> {
        self.asks();
        Some(self.generation)
    }
    fn work(&mut self) -> Option<Vec<Work>> {
        self.asks();
        self.work.clone()
    }
    fn now(&mut self) -> Moment {
        self.now
    }
}

const BOOT: Generation = Generation {
    membership: 1,
    boot: 3,
};

fn lane() -> Place {
    Place::whole_world(id("world"))
}

fn order(files: Files) -> Order {
    let at = |name: &str| Mapped {
        mount: id(name),
        volume: id("disk"),
        lane: lane(),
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

fn fake(disk: &Disk, files: Files) -> Fake {
    Fake {
        mounts: disk.mounts(),
        generation: BOOT,
        work: Some(vec![Work::Archive(order(files))]),
        now: Moment(500),
        asked: 0,
        event: None,
        #[cfg(target_os = "linux")]
        open: None,
    }
}

fn log_of(path: &Path) -> File {
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .unwrap()
}

fn permitted(disk: &Disk, files: Files) -> (Fake, Permit) {
    let mut site = fake(disk, files);
    let word = step(&mut site, &Work::Archive(order(files))).expect("a word");
    let Said::Archived(proof) = &word.said else {
        panic!("a proof: {word:?}");
    };
    let permit = order(files).proved(proof, Moment(500)).expect("it holds");
    site.work = Some(vec![Work::Remove(permit.clone())]);
    site.asked = 0;
    (site, permit)
}

fn why_held(word: Option<Word>) -> Name {
    match word.expect("a word").said {
        Said::Held { why, .. } => why,
        other => panic!("the box holds: {other:?}"),
    }
}

fn archive_holds(disk: &Disk, lane: &BTreeMap<PathBuf, Vec<u8>>) {
    let kept = tree(&disk.archive);
    assert!(
        kept.keys()
            .any(|path| path.extension().is_some_and(|e| e == "files"))
    );
    for (path, bytes) in lane {
        let held = kept
            .iter()
            .any(|(at, b)| at.parent().unwrap().ends_with("objects") && b == bytes);
        assert!(held, "{} is in the archive", path.display());
    }
}

fn at_gate<T: serde::Serialize + serde::de::DeserializeOwned>(
    vault: &mut Vault,
    forms: &Forms,
    verb: Name,
    args: &impl serde::Serialize,
) -> T {
    let input = frame(forms, verb.clone(), args);
    let (output, _) = done(vault.owner_frame(verb.clone(), input, lane()), &verb);
    let decoded = decode(&output);
    assert_eq!(
        forms.output(&verb, &output),
        Some(serde_json::json!(decoded))
    );
    decoded
}

struct Node<'a> {
    vault: &'a mut Vault,
    forms: &'a Forms,
    mounts: BTreeMap<Id, Mounted>,
}

impl Site for Node<'_> {
    fn mounted(&mut self, mount: Id) -> Option<Mounted> {
        self.mounts.get(&mount).cloned()
    }
    fn generation(&mut self) -> Option<Generation> {
        Some(BOOT)
    }
    fn work(&mut self) -> Option<Vec<Work>> {
        Some(at_gate(self.vault, self.forms, WORK, &()))
    }
    fn now(&mut self) -> Moment {
        Moment(self.vault.now())
    }
}

struct Pair {
    forms: Forms,
    home: Vault,
    node: Vault,
    seq: u64,
}

impl Pair {
    fn open() -> Pair {
        let forms = jobs::forms();
        let mut home = jobs::home();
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
        home.put_setting(MAY, Value::Map(may.into()));
        Pair {
            forms,
            home,
            node,
            seq: 0,
        }
    }

    fn beat(&mut self) {
        self.seq += 1;
        let mount = |name: &str, role| Mount {
            id: id(name),
            role,
            volume: id("disk"),
            lane: lane(),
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
        let sent = self.node.owner_frame(fleet::REPORT, sample, lane());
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
        }
    }

    fn tell(&mut self, word: &Word) {
        let word = frame(&self.forms, REPORT, word);
        let (_, receipt) = done(self.node.owner_frame(REPORT, word, lane()), &REPORT);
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
        let [seen]: [Standing; 1] = at_gate::<Vec<_>>(&mut self.home, &self.forms, READ, &page)
            .try_into()
            .expect("one standing");
        seen
    }
}

#[test]
fn adapter_round_trip() {
    let (disk, mut pair) = (Disk::removable(), Pair::open());
    let lane = tree(&disk.lane);
    pair.beat();
    let request: Id = at_gate(&mut pair.home, &pair.forms, RETIRE, &Ask::default());
    pair.beat();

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
    let expected = if cfg!(target_os = "linux") {
        (4, 5026)
    } else {
        (0, 0)
    };
    assert_eq!((proof.source.files, proof.source.bytes), expected);
    assert_eq!(proof.source, proof.archive);
    assert_eq!(tree(&disk.lane), lane);
    archive_holds(&disk, &lane);
    pair.tell(&word);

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
        #[cfg(target_os = "linux")]
        ("other bytes", Some(why::CHANGED), |disk, _| {
            fs::write(disk.lane.join("one"), b"synthetic two").unwrap();
        }),
        #[cfg(target_os = "linux")]
        ("a new file", Some(why::CHANGED), |disk, _| {
            fs::write(disk.lane.join("deep/new"), b"new").unwrap();
        }),
        #[cfg(target_os = "linux")]
        ("a missing file", Some(why::CHANGED), |disk, _| {
            fs::remove_file(disk.lane.join("one")).unwrap();
        }),
        ("a link", Some(why::UNREADABLE), |disk, _| {
            std::os::unix::fs::symlink(&disk.archive, disk.lane.join("link")).unwrap();
        }),
        #[cfg(target_os = "linux")]
        ("a spoiled copy", Some(why::PARTIAL), |disk, _| {
            fs::write(disk.large_object(), [8; 5000]).unwrap();
        }),
        #[cfg(target_os = "linux")]
        ("a lost copy", Some(why::PARTIAL), |disk, _| {
            fs::remove_file(disk.large_object()).unwrap();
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
        ("another archive", None, |_, site| site.swap("kept")),
        ("no archive", None, |_, site| {
            site.mounts.remove(&id("kept"));
        }),
        ("no lane", None, |_, site| {
            site.mounts.remove(&id("data"));
        }),
    ];
    for (name, expected, fault) in faults {
        let disk = Disk::removable();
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

// A simulated fall must not suppress assertion failures or install a process-wide panic hook.
struct PowerLoss;

#[test]
fn a_fall_at_any_moment_leaves_all_or_nothing() {
    for at in 1.. {
        let mut complete = true;
        for (away, go) in [None, Some("kept"), Some("data")]
            .into_iter()
            .flat_map(|away| [(away, true), (away, false)])
        {
            let disk = Disk::removable();
            let lane = tree(&disk.lane);
            let (mut site, permit) = permitted(&disk, Files::All);
            site.on(at, move |site| match away {
                Some(name) => site.swap(name),
                None => resume_unwind(Box::new(PowerLoss)),
            });
            let work = Work::Remove(permit.clone());
            match catch_unwind(AssertUnwindSafe(|| step(&mut site, &work))) {
                Ok(Some(word)) => assert!(
                    matches!(word.said, Said::Removed(_)),
                    "{away:?} at {at}: {word:?}"
                ),
                Ok(None) => {
                    assert!(away.is_some());
                    complete = false;
                }
                Err(stop) if stop.is::<PowerLoss>() => complete = false,
                Err(failure) => resume_unwind(failure),
            }
            archive_holds(&disk, &lane);
            let mut kept = tree(&disk.archive).into_keys();
            let decided = kept.any(|path| path.extension().is_some_and(|e| e == "done"));
            site.event = None;
            site.mounts = disk.mounts();
            let next = if go { work } else { Work::Stop(permit) };
            let word = step(&mut site, &next).expect("a word");
            if go || decided {
                assert!(matches!(word.said, Said::Removed(_)), "{word:?}");
                assert_eq!(tree(&disk.lane), BTreeMap::new());
            } else {
                assert_eq!(why_held(Some(word)), why::WITHDRAWN);
                assert_eq!(tree(&disk.lane), lane);
            }
            archive_holds(&disk, &lane);
        }
        if complete {
            assert!(at > 16, "it was disturbed at every question: {at}");
            return;
        }
    }
}

#[cfg(target_os = "linux")]
fn aside(disk: &Disk, permit: &Permit) -> PathBuf {
    let folder = format!(".retire-{}", permit.id().to_hex());
    disk.lane.join(folder)
}

#[cfg(target_os = "linux")]
#[test]
fn a_decided_removal_is_finished_as_it_was_proved() {
    // Model a crash after the decision but before the last file was removed.
    let fallen = |left: &[u8]| {
        let disk = Disk::removable();
        let (mut site, permit) = permitted(&disk, Files::All);
        let work = Work::Remove(permit.clone());
        let word = step(&mut site, &work).expect("a word");
        let at = aside(&disk, &permit).join("one");
        fs::create_dir(at.parent().unwrap()).unwrap();
        fs::write(&at, left).unwrap();
        (disk, site, permit, word, at)
    };
    let (disk, mut site, permit, word, at) = fallen(b"synthetic one");
    site.work = Some(vec![]);
    site.on(site.asked + 3, |site| site.swap("kept"));
    assert_eq!(step(&mut site, &Work::Stop(permit.clone())), None);
    assert!(at.is_file());
    site.mounts = disk.mounts();
    assert_eq!(step(&mut site, &Work::Stop(permit)), Some(word));
    assert_eq!(tree(&disk.lane), BTreeMap::new());

    let (_disk, mut site, permit, _, at) = fallen(b"synthetic, and more");
    assert_eq!(step(&mut site, &Work::Remove(permit)), None);
    assert!(at.is_file());
    let (disk, mut site, permit, _, at) = fallen(b"synthetic one");
    fs::remove_file(disk.large_object()).unwrap();
    assert_eq!(step(&mut site, &Work::Remove(permit)), None);
    assert!(at.is_file());
}

#[cfg(target_os = "linux")]
#[test]
fn a_taken_name_is_not_written_over() {
    // New files claimed two names during a crash before the decision.
    let disk = Disk::removable();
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

#[cfg(target_os = "linux")]
#[test]
fn a_file_goes_with_both_its_names() {
    let disk = Disk::removable();
    let elsewhere = disk.lane.with_file_name("elsewhere");
    for (name, new) in [
        ("deep/two", disk.lane.join("too")),
        ("one", elsewhere.clone()),
    ] {
        fs::hard_link(disk.lane.join(name), new).unwrap();
    }
    let lane = tree(&disk.lane);
    let (mut site, permit) = permitted(&disk, Files::All);
    let work = Work::Remove(permit);
    site.on(2 + 2 + 4 + 4 + 4, |site| site.work = Some(vec![]));
    assert_eq!(why_held(step(&mut site, &work)), why::WITHDRAWN);
    assert_eq!(tree(&disk.lane), lane);
    site.work = Some(vec![work.clone()]);
    let word = step(&mut site, &work).expect("a word");
    assert!(matches!(word.said, Said::Removed(_)), "{word:?}");
    assert_eq!(tree(&disk.lane), BTreeMap::new());
    assert_eq!(fs::read(elsewhere).unwrap(), b"synthetic one");
    archive_holds(&disk, &lane);
}

#[test]
fn a_copy_stops_where_the_archive_or_the_lane_can_not_be_told() {
    let files = Files::All;
    let work = Work::Archive(order(files));
    let count = if cfg!(target_os = "linux") { 4 } else { 0 };
    // Two questions find the places, and a check asks four: the archive is the second of them, the
    // vault the last. One check goes before the lane is listed and one after.
    for (vault, last_before_a_write) in [(false, 2 + 4 + 2), (true, 2 + 4 + 4)] {
        for at in 1.. {
            let disk = Disk::removable();
            let mut site = fake(&disk, files);
            site.on(at, move |site| {
                if vault {
                    site.work = Some(vec![])
                } else {
                    site.swap("kept")
                }
            });
            let word = step(&mut site, &work);
            assert_eq!(tree(&disk.lane).len(), count);
            if let Said::Archived(proof) = &word.as_ref().expect("a word").said {
                match order(files).proved(proof, Moment(500)) {
                    Err(why) => assert_eq!((why, vault), (why::CHANGED, false)),
                    Ok(_) => {
                        assert!(at > last_before_a_write + 4 * count, "each copy asks again");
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
            assert_eq!(
                objects.count(),
                copies.min(3).min(count),
                "from question {at} on"
            );
        }
    }
    let disk = Disk::removable();
    std::os::unix::fs::symlink("one", disk.lane.join("link")).unwrap();
    let word = step(&mut fake(&disk, files), &work);
    assert_eq!(why_held(word), why::UNREADABLE);
    // An archive inside the lane would be removed with it.
    let disk = Disk::removable();
    let mut site = fake(&disk, files);
    let inside = disk.lane.join("bare");
    site.mounts.get_mut(&id("kept")).unwrap().folder = inside;
    assert_eq!(why_held(step(&mut site, &work)), why::MOUNT_UNKNOWN);
}

fn at_work(disk: &Disk, removes: bool) -> (Fake, Work) {
    let files = Files::All;
    if !removes {
        return (fake(disk, files), Work::Archive(order(files)));
    }
    let (site, permit) = permitted(disk, files);
    (site, Work::Remove(permit))
}

#[test]
fn a_link_in_the_way_leads_nowhere() {
    for (removes, withdrawn) in [(false, false), (true, false), (true, true)] {
        let mut stopped = 0;
        for at in 1.. {
            let disk = Disk::removable();
            let other = disk.lane.with_file_name("other");
            fs::create_dir_all(disk.lane.join("deep/er")).unwrap();
            fs::create_dir_all(other.join("er")).unwrap();
            fs::write(other.join("two"), [7; 5000]).unwrap();
            let lane = tree(&disk.lane);
            let (mut site, work) = at_work(&disk, removes);
            site.on(at, move |site| {
                let lane = &site.mounts[&id("data")].folder;
                let deep = lane.join("deep");
                match fs::rename(&deep, lane.with_file_name("was")) {
                    Ok(()) => {
                        std::os::unix::fs::symlink(lane.with_file_name("other"), &deep).unwrap()
                    }
                    Err(error) => assert_eq!(error.kind(), std::io::ErrorKind::NotFound),
                }
                if withdrawn {
                    site.work = Some(vec![]);
                }
            });
            let word = step(&mut site, &work).expect("a word");
            assert!(
                fs::read(other.join("two")).unwrap() == [7; 5000] && other.join("er").is_dir(),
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

#[test]
fn the_folder_below_a_mount_is_not_taken_for_it() {
    for (name, removes) in [
        ("data", false),
        ("data", true),
        ("kept", false),
        ("kept", true),
    ] {
        for at in 1.. {
            let disk = Disk::removable();
            let (mut site, work) = at_work(&disk, removes);
            site.on(at, move |site| {
                let folder = &site.mounts[&id(name)].folder;
                fs::rename(folder, folder.with_extension("away")).unwrap();
                fs::create_dir(folder).unwrap();
                site.on(at + 1, move |site| site.swap(name));
            });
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
            assert!(!ended || at + 2 > site.asked, "{name} at {at}, {removes}");
        }
    }
}

#[test]
fn nothing_a_process_writes_is_lost() {
    let files = Files::All;
    let disk = Disk::empty();
    let log = disk.lane.join("one");
    let check = |open: File| {
        let lane = tree(&disk.lane);
        let word = step(&mut fake(&disk, files), &Work::Archive(order(files)));
        assert_eq!(why_held(word), why::LEASED);
        assert_eq!(tree(&disk.archive), BTreeMap::new());
        assert_eq!(tree(&disk.lane), lane);
        drop(open);
    };
    check(log_of(&log));
    // The vnode probe cannot distinguish a reader from a writer.
    #[cfg(target_os = "macos")]
    check(File::open(&log).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
fn opening_a_writer_during_removal_preserves_every_append() {
    let files = Files::All;
    let mut removed = 0;
    for opens_at in 1.. {
        let disk = Disk::removable();
        let log = disk.lane.join("one");
        // Linux permits removal while a reader still has the file open.
        let _reader = File::open(&log).unwrap();
        let (mut site, permit) = permitted(&disk, files);
        site.on(opens_at, |site| {
            site.open = Some(log_of(&site.mounts[&id("data")].folder.join("one")))
        });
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
    let disk = Disk::populated();
    let cutoff = SystemTime::now() + Duration::from_secs(60);
    let cold = Moment(cutoff.duration_since(UNIX_EPOCH).unwrap().as_millis() as u64);
    let fresh = disk.lane.join("fresh");
    fs::write(&fresh, b"a service still writes here").unwrap();
    File::options()
        .write(true)
        .open(&fresh)
        .unwrap()
        .set_modified(cutoff + Duration::from_secs(1))
        .unwrap();
    let _silent = log_of(&disk.lane.join("twin"));
    #[cfg(not(target_os = "linux"))]
    let _readers =
        ["one", "deep/two", "deep/er/none"].map(|name| File::open(disk.lane.join(name)).unwrap());
    let prior = tree(&disk.lane);

    let files = Files::AllUnchangedSince(cold);
    let whole = Work::Archive(order(files));
    let word = step(&mut fake(&disk, files), &whole).expect("a word");
    assert!(word.warm.is_some_and(|warm| warm > cold), "{word:?}");
    assert_eq!(why_held(Some(word)), why::WARM);

    let (mut site, permit) = permitted(&disk, Files::UnchangedSince(cold));
    let files = if cfg!(target_os = "linux") { 3 } else { 0 };
    assert_eq!(
        permit.files().files,
        files,
        "what is fresh and what is open stay"
    );
    let word = step(&mut site, &Work::Remove(permit)).expect("a word");
    assert!(matches!(word.said, Said::Removed(_)), "{word:?}");
    assert!(word.warm.is_some_and(|warm| warm > cold));
    let mut left = prior;
    if cfg!(target_os = "linux") {
        left.retain(|path, _| path.ends_with("fresh") || path.ends_with("twin"));
    }
    assert_eq!(tree(&disk.lane), left);
    assert!(
        disk.lane.join("deep/er").is_dir(),
        "the service's folders stay"
    );
}
