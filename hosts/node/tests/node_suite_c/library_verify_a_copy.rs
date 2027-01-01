//! A paired machine verifies real files. Only its evidence crosses the Gate.
use core_base::{Id, Purpose};
use core_gate::types::{Clock, Times};
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use host_node::outside::weights::{CopyAsked, NoEvidence, Shelf, Volume, manifest};
use pack_local_inference::forms::{Licence, ModelPin, PinnedFile, WeightsSource};
use pack_model_library::copy::{
    BuildName, COPY, Copies, DUE, Evidence, Failure, Filed, Found, INVALID_COPY, NOT_IN_PLAN,
    OLD_RUN, REPORT, Reason, Standing, VERIFY, VERIFY_EVERY, WHERE, WRONG_CALLER, Where,
};
use pack_model_library::forms::{Build, Entry, Hub, Put, PutResult};
use pack_model_library::{PUT, body, declaration};
use proofs_host::{Vault, decode, done, refused};
use proptest::prelude::*;
use ring::digest::{SHA256, digest};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::{MetadataExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

const WEIGHTS: &str = "model.safetensors";
const POOLING: &str = "1_Pooling/config.json";
const RECORD: &str = "oneiron-artifact.json";
const FOLDER: &str = "models/first";

fn id(of: &str) -> Id {
    Id::of(Purpose::new("test.weights"), &[of.as_bytes()])
}

fn sha256(bytes: &[u8]) -> String {
    core_base::hex::encode(digest(&SHA256, bytes).as_ref())
}

// More than two reader chunks so a run can be interrupted inside the weights.
static BYTES: LazyLock<Vec<u8>> =
    LazyLock::new(|| (0..2_500_000u32).map(|n| (n % 251) as u8).collect());
const CONFIG: &[u8] = br#"{"pooling":"mean"}"#;
const FILES: [&str; 5] = [RECORD, "LICENSE", POOLING, "tokenizer.json", WEIGHTS];

fn contents() -> [(&'static str, &'static [u8]); 4] {
    [
        ("LICENSE", b"the licence"),
        (POOLING, CONFIG),
        ("tokenizer.json", CONFIG),
        (WEIGHTS, &BYTES),
    ]
}

static PIN: LazyLock<ModelPin> = LazyLock::new(|| ModelPin {
    model: "first".into(),
    source: WeightsSource {
        repo: "example/first".into(),
        revision: "a1".repeat(20),
    },
    files: contents()
        .into_iter()
        .map(|(path, bytes)| PinnedFile {
            path: path.into(),
            sha256: sha256(bytes),
            bytes: bytes.len() as u64,
        })
        .collect(),
    licence: Licence {
        id: "apache-2.0".into(),
        file: "LICENSE".into(),
    },
});

fn build() -> Build {
    let source = &PIN.source;
    Build {
        repo: source.repo.clone(),
        revision: source.revision.clone(),
        format: "safetensors".into(),
        size_bytes: None,
    }
}

fn plan(expected: Option<Id>, original: Build) -> Put {
    let entry = Entry {
        choice_id: Some("first".into()),
        hub: Hub::Public,
        original,
        smaller: None,
        alternative: None,
        classification: "embed".into(),
        evidence: "public model card".into(),
        rationale: "search".into(),
        held_description: None,
        owner_take: None,
        protected: false,
        proposed: false,
        proposal_rank: None,
        destination: Some(FOLDER.into()),
    };
    Put {
        expected,
        source: "catalogue".into(),
        floor_bytes: 0,
        entries: vec![entry],
    }
}

/// A copy laid out whole in a folder of its own.
fn lay(folder: &Path) {
    fs::create_dir_all(folder.join("1_Pooling")).unwrap();
    for (path, bytes) in contents() {
        fs::write(folder.join(path), bytes).unwrap();
    }
    fs::write(folder.join(RECORD), manifest(&PIN)).unwrap();
}

/// Waits until the disk says how many blocks each file takes: it may place them after the write.
fn settle(folder: &Path) {
    for path in FILES {
        File::open(folder.join(path)).unwrap().sync_all().unwrap();
    }
}

struct At(u64);

impl Clock for At {
    fn now(&self) -> Times {
        let now = Moment(self.0);
        Times {
            recording: now,
            authority: now,
        }
    }
}

/// One machine's disk: a folder for each volume, and what the process keeps of its readings.
struct Disk {
    dir: proofs_host::Machine,
    machine: Id,
    shelf: Shelf,
}

impl Disk {
    fn new(machine: Id) -> Disk {
        Disk {
            dir: proofs_host::Machine::new(),
            machine,
            shelf: Shelf::default(),
        }
    }

    fn root(&self, volume: &str) -> PathBuf {
        let root = self.dir.folder().join(volume);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn install(&self) -> (PathBuf, CopyAsked) {
        let folder = self.root("one").join(FOLDER);
        lay(&folder);
        (folder, self.asked("one", FOLDER))
    }

    fn asked(&self, volume: &str, folder: &str) -> CopyAsked {
        CopyAsked {
            machine: self.machine,
            place: place(),
            volume: Volume::at(id(volume), &self.root(volume)).unwrap(),
            folder: folder.into(),
            build: BuildName::from(&build()),
            pin: PIN.clone(),
        }
    }

    fn verify(&self, asked: &CopyAsked, at: u64) -> Evidence {
        self.shelf.verify(asked, &At(at), &mut || true).unwrap()
    }
}

fn place() -> Place {
    Place::whole_world(id("world"))
}

struct Pair {
    home: Vault,
    node: Vault,
    disk: Disk,
}

impl Pair {
    /// A vault with the plan in force and one more machine, which holds the plan too and may report
    /// and look at the place.
    fn new() -> Pair {
        let mut pair = Pair::shallow();
        pair.home.give_a_full_copy(&mut pair.node);
        pair
    }

    /// The same at the level a machine is paired at: it is sent no row of a pack, so no plan.
    fn shallow() -> Pair {
        let build_of = proofs_host::Build::default().with_pack(declaration(), body());
        let mut home = Vault::open(build_of);
        home.install(&declaration());
        home.never_ask_for_reversible_work();
        let mut node = home.pair_a_second_machine();
        let machine = node.this_machine();
        home.give(machine, None, &[REPORT, WHERE], Reach::At(place()));
        let _: PutResult = home.owner(PUT, &plan(None, build()), place());
        home.exchange_with(&mut node);
        let disk = Disk::new(machine.id);
        Pair { home, node, disk }
    }

    fn report(&mut self, evidence: &Evidence) -> Filed {
        let answer = self.node.as_this_machine(REPORT, evidence, place());
        decode(&done(answer, &REPORT).0)
    }

    fn refusal(&mut self, evidence: &Evidence) -> Name {
        refused(self.node.as_this_machine(REPORT, evidence, place())).word
    }

    /// Where the copies stand, asked on the machine that keeps them.
    fn here(&mut self) -> Copies {
        let answer = self.node.as_this_machine(WHERE, &Where {}, place());
        decode(&done(answer, &WHERE).0)
    }

    /// The same, asked by the Owner on the first machine once the two exchanged.
    fn there(&mut self) -> Copies {
        self.home.exchange_with(&mut self.node);
        self.home.owner(WHERE, &Where {}, place())
    }

    fn hints(&mut self) -> Vec<String> {
        let shown = self.here();
        self.disk.shelf.warm_hints(self.disk.machine, &shown)
    }

    fn rows(&mut self) -> Vec<(RowKey, Row)> {
        self.node
            .rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| key.table == COPY || key.table == DUE)
            .collect()
    }

    /// Whether the Schedule fired on the machine that keeps the copies within `ms`.
    fn asked_within(&mut self, ms: u64) -> bool {
        let tick = self.node.tick_after(ms);
        tick.receipts.iter().any(|receipt| receipt.verb == VERIFY)
    }

    fn now(&self) -> u64 {
        self.node.now()
    }
}

fn only(copies: &Copies) -> &Found {
    let [found] = &copies.copies[..] else {
        panic!("one copy: {copies:?}")
    };
    found
}

fn reason(evidence: &Evidence) -> (Option<&str>, Reason) {
    let failure = evidence.failed.as_ref().expect("the copy is not proved");
    (failure.file.as_deref(), failure.reason)
}

// Hard-linked files share one physical charge, independent of their names.
fn allocated(folder: &Path) -> u64 {
    let mut blocks = BTreeMap::new();
    for path in FILES {
        let meta = fs::metadata(folder.join(path)).unwrap();
        blocks.insert((meta.dev(), meta.ino()), meta.blocks());
    }
    blocks.values().sum::<u64>() * 512
}

#[test]
fn verified_manifest_and_charge() {
    let mut pair = Pair::new();
    let wanted = [BuildName::from(&build())];
    let before = pair.there();
    assert_eq!(before.wanted, wanted);
    assert!(before.copies.is_empty());
    assert_eq!(before.verify_every, "not set");

    let (folder, asked) = pair.disk.install();
    // Two pinned files of the same bytes are one file on this disk: it is charged once.
    fs::remove_file(folder.join("tokenizer.json")).unwrap();
    fs::hard_link(folder.join(POOLING), folder.join("tokenizer.json")).unwrap();
    settle(&folder);
    let at = pair.now();
    let evidence = pair.disk.verify(&asked, at);
    assert_eq!(evidence.failed, None);
    let text = fs::read(folder.join(RECORD)).unwrap();
    assert_eq!(evidence.manifest_sha256, Some(sha256(&text)));
    let lengths: usize = contents().iter().map(|(_, bytes)| bytes.len()).sum();
    assert_eq!(evidence.logical_bytes, (lengths + text.len()) as u64);
    let blocks = allocated(&folder);
    assert_eq!(evidence.measured_bytes, blocks);
    assert_eq!(
        (evidence.machine, evidence.volume),
        (pair.disk.machine, id("one"))
    );
    assert_eq!((evidence.began, evidence.ended), (at, at));

    let owner = pair.home.owner_answer(REPORT, &evidence, place());
    assert_eq!(refused(owner).word, WRONG_CALLER);
    let elsewhere = Evidence {
        at_place: Place::whole_world(id("elsewhere")),
        ..evidence.clone()
    };
    assert_eq!(pair.refusal(&elsewhere), WRONG_CALLER);
    let mut told = evidence.clone();
    told.build.repo = folder.to_str().unwrap().into();
    told.failed = Some(Failure {
        file: None,
        reason: Reason::Unreadable,
    });
    assert_eq!(pair.refusal(&told), INVALID_COPY);
    assert!(pair.there().copies.is_empty());

    assert!(pair.report(&evidence).changed);
    let there = pair.there();
    let found = only(&there);
    assert_eq!(
        (&found.evidence, found.standing),
        (&evidence, Standing::Verified)
    );
    assert!(found.planned && !found.due && there.wanted.is_empty());
    assert_eq!(pair.hints(), [evidence.pin.to_hex()]);
    let shown = serde_json::to_string(&there).unwrap();
    assert!(!shown.contains(folder.to_str().unwrap()) && !shown.contains(FOLDER));

    let rows = pair.rows();
    assert_eq!(pair.disk.verify(&asked, pair.now()), evidence);
    assert!(!pair.report(&evidence).changed);
    assert_eq!(pair.rows(), rows);

    let served = Evidence {
        served: true,
        ..evidence.clone()
    };
    assert!(pair.report(&served).changed);
    assert_eq!(only(&pair.there()).standing, Standing::Served);

    assert_eq!(pair.disk.shelf.charge(), blocks);
    let linked = pair.disk.root("one").join("linked");
    fs::create_dir_all(linked.join("1_Pooling")).unwrap();
    for path in FILES {
        fs::hard_link(folder.join(path), linked.join(path)).unwrap();
    }
    let second = pair.disk.root("two").join(FOLDER);
    lay(&second);
    settle(&second);
    let now = pair.now();
    // A new name moved the change time of every file, so the first copy is read again.
    let again = pair.disk.verify(&asked, now);
    assert_ne!(again.run, evidence.run);
    let link = pair.disk.verify(&pair.disk.asked("one", "linked"), now);
    assert_eq!((link.failed, link.measured_bytes), (None, blocks));
    assert_eq!(pair.disk.shelf.charge(), blocks);
    let other = pair.disk.verify(&pair.disk.asked("two", FOLDER), now);
    assert_eq!((other.pin, other.failed), (evidence.pin, None));
    assert_ne!(other.copy, evidence.copy);
    assert_eq!(pair.disk.shelf.charge(), blocks + other.measured_bytes);

    let mut bytes = BYTES.clone();
    bytes[2_000_000] ^= 1;
    fs::write(folder.join(WEIGHTS), bytes).unwrap();
    let broken = pair.disk.verify(&asked, pair.now());
    assert_eq!(reason(&broken), (Some(WEIGHTS), Reason::OtherBytes));
    assert!(pair.report(&broken).changed);
    let there = pair.there();
    assert_eq!(only(&there).standing, Standing::Held);
    assert_eq!(there.wanted, wanted);
    assert!(pair.hints().is_empty());

    // A plan that moved on names this copy's build no more: it is shown, and proves nothing new.
    lay(&folder);
    let mut next = build();
    next.revision = "b2".repeat(20);
    let head = there.plan;
    let _: PutResult = pair.home.owner(PUT, &plan(head, next.clone()), place());
    let there = pair.there();
    assert!(!only(&there).planned && !only(&there).eligible());
    assert_eq!(there.wanted, [BuildName::from(&next)]);
    let mended = pair.disk.verify(&asked, pair.now());
    assert_eq!(mended.failed, None);
    assert_eq!(pair.refusal(&mended), NOT_IN_PLAN);
    fs::remove_dir_all(&folder).unwrap();
    let gone = pair.disk.verify(&asked, pair.now());
    assert!(pair.report(&gone).changed);
    assert_eq!(only(&pair.there()).standing, Standing::Missing);
}

#[test]
fn a_machine_that_is_sent_no_plan_reports_and_is_judged_where_the_plan_is() {
    let mut pair = Pair::shallow();
    let (_, asked) = pair.disk.install();
    let evidence = pair.disk.verify(&asked, pair.now());
    assert!(pair.report(&evidence).changed);
    let here = pair.here();
    assert_eq!(here.plan, None);
    assert!(!only(&here).planned, "with no plan here nothing is in it");
    assert!(pair.hints().is_empty());

    let there = pair.there();
    assert!(only(&there).eligible() && there.wanted.is_empty());
    let hints = pair.disk.shelf.warm_hints(pair.disk.machine, &there);
    assert_eq!(hints, [evidence.pin.to_hex()]);
}

#[test]
fn interrupted_scan_is_not_present() {
    let mut pair = Pair::new();
    let (folder, asked) = pair.disk.install();

    // Cut at any piece, the run says nothing, and the next one starts from the first byte.
    let at = pair.now();
    let mut pieces = 0;
    let whole = Shelf::default()
        .verify(&asked, &At(at), &mut || {
            pieces += 1;
            true
        })
        .unwrap();
    assert_eq!(whole.failed, None);
    assert!(pieces >= 7);
    for cut in 0..pieces {
        let mut allowed = 0..cut;
        let read = pair
            .disk
            .shelf
            .verify(&asked, &At(at), &mut || allowed.next().is_some());
        assert_eq!(read, Err(NoEvidence::Cut), "cut at piece {cut} of {pieces}");
        assert_eq!(pair.disk.shelf.charge(), 0);
    }
    let there = pair.there();
    assert!(there.copies.is_empty() && there.wanted.len() == 1);

    // A run cut over a changed copy takes the earlier reading with it: the vault still shows what
    // it was told, and this machine offers nothing on the strength of it.
    let first = pair.disk.verify(&asked, at);
    pair.report(&first);
    assert_eq!(pair.hints().len(), 1);
    fs::write(folder.join("LICENSE"), b"another one").unwrap();
    assert!(pair.hints().is_empty(), "the disk moved on");
    let now = pair.now();
    let cut = pair.disk.shelf.verify(&asked, &At(now), &mut || false);
    assert_eq!(cut, Err(NoEvidence::Cut));
    fs::write(folder.join("LICENSE"), &contents()[0].1).unwrap();
    assert!(
        pair.hints().is_empty(),
        "the reading before the cut is not trusted again"
    );
    assert_eq!(only(&pair.here()).evidence, first);

    // A run overtaken by a newer one of the same copy gives nothing, however well it ended.
    let now = pair.now();
    let mut newer = None;
    let mut overtake = || {
        newer.get_or_insert_with(|| pair.disk.shelf.read_again(&asked, &At(now), &mut || true));
        true
    };
    let older = pair.disk.shelf.read_again(&asked, &At(now), &mut overtake);
    assert_eq!(older, Err(NoEvidence::Cut));
    let second = newer.unwrap().unwrap();
    assert!(pair.report(&second).changed);
    assert_eq!(pair.refusal(&first), OLD_RUN);
    let ahead = Evidence {
        run: id("ahead"),
        ended: now + 1_000_000,
        ..second.clone()
    };
    assert_eq!(pair.refusal(&ahead), OLD_RUN);
    let retold = Evidence {
        measured_bytes: 1,
        ..second.clone()
    };
    assert_eq!(pair.refusal(&retold), OLD_RUN);
    assert_eq!(only(&pair.there()).evidence, second);
    assert_eq!(pair.hints(), [second.pin.to_hex()]);

    // A restart holds no reading, so it offers nothing until it has read the copy whole again.
    pair.disk.shelf = Shelf::default();
    assert!(pair.hints().is_empty());
    let now = pair.now();
    let third = pair.disk.verify(&asked, now);
    assert_ne!(third.run, second.run);
    assert!(pair.report(&third).changed);
    assert_eq!(pair.hints().len(), 1);

    // A volume that is not there says nothing. A copy that is not there is evidence of that.
    let root = pair.disk.root("one");
    let away = root.with_file_name("away");
    fs::rename(&root, &away).unwrap();
    let gone = pair.disk.shelf.verify(&asked, &At(now), &mut || true);
    assert_eq!(gone, Err(NoEvidence::NoVolume));
    assert!(pair.hints().is_empty());
    fs::rename(&away, &root).unwrap();
    fs::remove_dir_all(&folder).unwrap();
    let missing = pair.disk.verify(&asked, pair.now());
    assert_eq!(reason(&missing), (None, Reason::NotThere));
    assert_eq!((missing.logical_bytes, missing.measured_bytes), (0, 0));
    pair.report(&missing);
    let there = pair.there();
    assert_eq!(only(&there).standing, Standing::Missing);
    assert_eq!(there.wanted.len(), 1);
}

#[test]
fn the_schedule_asks_once_and_a_new_run_answers() {
    let mut pair = Pair::new();
    let (_, asked) = pair.disk.install();
    let at = pair.now();
    let first = pair.disk.verify(&asked, at);
    pair.report(&first);

    let day = 86_400_000;
    assert!(!pair.asked_within(day));
    let here = pair.here();
    assert_eq!((&*here.verify_every, only(&here).due), ("not set", false));

    pair.home
        .put_setting(VERIFY_EVERY, Value::Int(7 * day as i64));
    assert!(!only(&pair.there()).due);
    // The next report, a repeat of the evidence that stands, brings the Schedule in line.
    assert!(!pair.report(&first).changed);
    assert!(!only(&pair.here()).due);
    let rows = pair.rows();
    assert!(pair.asked_within(7 * day));
    assert_eq!(
        pair.rows().len(),
        rows.len() + 1,
        "the Schedule marked the run"
    );
    assert!(only(&pair.there()).due);
    assert!(pair.hints().is_empty(), "a copy that is due is not offered");
    // It asks once: the same evidence again arms nothing, and the evidence itself is untouched.
    let rows = pair.rows();
    assert!(!pair.report(&first).changed);
    assert!(!pair.asked_within(day));
    assert_eq!(pair.rows(), rows);
    let by_hand = pair.home.owner_answer(VERIFY, &(), place());
    assert_eq!(refused(by_hand).word, WRONG_CALLER);

    let now = pair.now();
    let second = pair.disk.shelf.read_again(&asked, &At(now), &mut || true);
    let second = second.unwrap();
    assert_ne!(second.run, first.run);
    assert!(pair.report(&second).changed);
    assert!(!only(&pair.there()).due);
    assert_eq!(pair.hints().len(), 1);
    // A machine that is off asks nothing, and its copy is due by its time all the same.
    pair.home.tick_after(8 * day);
    let there: Copies = pair.home.owner(WHERE, &Where {}, place());
    assert!(only(&there).due);
}

#[test]
fn what_leads_out_of_the_folder_or_into_it_is_no_copy() {
    let disk = Disk::new(id("machine"));
    let folder = disk.root("one").join(FOLDER);
    let outside = disk.root("outside");
    let asked = disk.asked("one", FOLDER);
    let check = |file: Option<&str>, why, change: &dyn Fn()| {
        let models = folder.parent().unwrap();
        if models.try_exists().unwrap() {
            fs::remove_dir_all(models).unwrap();
        }
        lay(&folder);
        change();
        let evidence = Shelf::default()
            .verify(&asked, &At(1), &mut || true)
            .unwrap();
        assert_eq!(reason(&evidence), (file, why));
    };
    let weights = folder.join(WEIGHTS);
    for (source, target, file) in [
        (&weights, WEIGHTS, WEIGHTS),
        (&folder.join("1_Pooling"), "1_Pooling", POOLING),
        (&folder, "copy", RECORD),
    ] {
        check(Some(file), Reason::NotPlain, &|| {
            fs::rename(source, outside.join(target)).unwrap();
            symlink(outside.join(target), source).unwrap();
        });
    }
    for more in [
        "modeling.py",
        "1_Pooling/more.json",
        "model.safetensors.partial",
    ] {
        check(None, Reason::NotPinned, &|| {
            fs::write(folder.join(more), b"more").unwrap()
        });
    }
    check(None, Reason::NotPinned, &|| {
        fs::create_dir(folder.join("empty")).unwrap()
    });
    for file in [RECORD, "LICENSE", POOLING] {
        check(Some(file), Reason::NotThere, &|| {
            fs::remove_file(folder.join(file)).unwrap()
        });
    }
    for socket in [false, true] {
        check(Some(WEIGHTS), Reason::NotPlain, &|| {
            fs::remove_file(&weights).unwrap();
            if socket {
                drop(UnixListener::bind(&weights).unwrap());
            } else {
                fs::create_dir(&weights).unwrap();
            }
        });
    }
    let mut other = PIN.clone();
    other.source.revision = "b2".repeat(20);
    check(Some(RECORD), Reason::OtherBytes, &|| {
        fs::write(folder.join(RECORD), manifest(&other)).unwrap()
    });
    check(Some(WEIGHTS), Reason::OtherBytes, &|| {
        fs::write(&weights, b"short").unwrap()
    });

    // A request that names another commit than the pin, or a folder out of the volume, reads
    // nothing.
    let mut wrong = asked.clone();
    wrong.build.revision = "b2".repeat(20);
    let refused = |asked: &CopyAsked| disk.shelf.verify(asked, &At(1), &mut || true);
    assert_eq!(refused(&wrong), Err(NoEvidence::NotThisCopy));
    for folder in ["../outside/copy", "/etc", "", "models//first", "models/."] {
        let wrong = CopyAsked {
            folder: folder.into(),
            ..asked.clone()
        };
        assert_eq!(refused(&wrong), Err(NoEvidence::NotThisCopy), "{folder:?}");
    }
    let mut wrong = asked;
    wrong.pin.files[0].path = "../LICENSE".into();
    assert!(matches!(refused(&wrong), Err(NoEvidence::Pin(_))));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Whatever is done to one file at whatever piece of the run, the run does not call the copy
    /// proved, and the next reading says what stands there then.
    #[test]
    fn no_change_during_a_run_is_called_proved(
        which in 0usize..5,
        how in 0u8..4,
        when in 0usize..7,
    ) {
        let disk = Disk::new(id("machine"));
        let (folder,asked)=disk.install();
        // Separate creation and mutation even on coarse filesystem clocks.
        std::thread::sleep(Duration::from_millis(20));
        let file=folder.join(FILES[which]);
        let bytes = fs::read(&file).unwrap();
        let change = || match how {
            // Written over with the same bytes, or with others.
            0 => fs::write(&file, &bytes).unwrap(),
            1 => fs::write(&file, vec![0; bytes.len()]).unwrap(),
            // Replaced by another file of the same bytes, or taken away.
            2 => {
                fs::write(folder.with_extension("new"), &bytes).unwrap();
                fs::rename(folder.with_extension("new"), &file).unwrap();
            }
            _ => fs::remove_file(&file).unwrap(),
        };
        let mut piece = 0;
        let mut go_on = || {
            if piece == when {
                change();
            }
            piece += 1;
            true
        };
        let during = disk.shelf.verify(&asked, &At(1), &mut go_on).unwrap();
        prop_assert!(piece > when, "the change fell inside the run");
        prop_assert!(during.failed.is_some());
        let after = disk.verify(&asked, 2);
        prop_assert_eq!(after.failed.is_none(), how == 0 || how == 2);
        prop_assert_ne!(after.run, during.run);
    }
}
