//! Real folders below temporary template roots, a real paired vault, and the carrier between them.

#[path = "../support/lock.rs"]
mod lock;
#[path = "../../../../packs/pack-gpu-jobs/tests/laboratory/order.rs"]
mod orders;

use core_gate::types::CallAnswer;
use core_grant::{GrantId, Reach};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_vault::log::log_place;
use host_node::forms::Forms;
use host_node::outside::cache::{Cache, Config, Error, Hold, Mapped, Vault as Asked};
use pack_gpu_jobs::fleet::cache::{self, *};
use pack_gpu_jobs::forms::WarmInput;
use pack_gpu_jobs::{body, declaration, keys};
use proofs_host::{Build, Vault, decode, done, output_of};
use std::cell::Cell;
use std::fs::{self, File, Permissions};
use std::io::Write;
use std::os::unix::fs::{FileExt, PermissionsExt, symlink};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("host.test_cache"), &[name.as_bytes()])
}

fn lane(name: &str) -> Place {
    Place::whole_world(id(name))
}

/// The paired machine's own key, at the place of the call.
struct Line<'a> {
    node: &'a mut Vault,
    is_whole: bool,
}

fn answered(answer: CallAnswer) -> Result<Vec<u8>, Refusal> {
    match answer {
        CallAnswer::Done { output, .. } => Ok(output),
        CallAnswer::Refused { refusal, .. } => Err(refusal),
        other => panic!("done or refused: {other:?}"),
    }
}

impl Asked for Line<'_> {
    fn is_whole(&self) -> bool {
        self.is_whole
    }

    fn report(&mut self, sample: &Sample) -> Result<(), Refusal> {
        answered(self.node.as_this_machine(REPORT, sample, log_place())).map(|_| ())
    }

    fn inventory(&mut self, lane: Place) -> Result<Option<Inventory>, Refusal> {
        let whole = (self.node.this_machine().id, 0u32, u32::MAX);
        answered(self.node.as_this_machine(INVENTORY, &whole, lane)).map(|bytes| decode(&bytes))
    }
}

/// A folder of files, each of the bytes given, as `du` counts it.
fn write_tree(at: &Path, files: &[(&str, usize)]) {
    for (name, bytes) in files {
        let file = at.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, vec![7u8; *bytes]).unwrap();
    }
}

// Delayed allocation can change a directory's block count when its parent is synced.
fn settle(top: &Path) {
    let meta = fs::symlink_metadata(top).unwrap();
    if meta.is_dir() {
        for entry in fs::read_dir(top).unwrap() {
            settle(&entry.unwrap().path());
        }
    }
    if !meta.is_symlink() {
        File::open(top).unwrap().sync_all().unwrap();
    }
}

fn du(path: &Path) -> u64 {
    settle(path);
    let said = output_of(
        Command::new("du")
            .env("POSIXLY_CORRECT", "1")
            .env("BLOCKSIZE", "512")
            .arg("-s")
            .arg(path),
    );
    assert!(
        said.status.success(),
        "du failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&said.stderr)
    );
    let said = String::from_utf8(said.stdout).unwrap();
    let blocks: u64 = said.split_whitespace().next().unwrap().parse().unwrap();
    blocks * 512
}

struct Rig {
    home: Vault,
    node: Vault,
    is_whole: bool,
    folder: PathBuf,
    config: Config,
    _folder: tempfile::TempDir,
    reads_b: GrantId,
}

impl Rig {
    fn open() -> Rig {
        let mut home = Vault::open(Build::default().with_pack(declaration(), body()));
        home.machine.at(10 * DAY);
        home.install(&declaration());
        home.never_ask_for_reversible_work();
        home.put_setting(CAP_MIB, Value::Int(0));
        home.put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
        let mut node = home.pair_a_second_machine();
        let machine = node.this_machine();
        home.give(machine, None, &[REPORT], Reach::Vault);
        home.give(machine, None, &[INVENTORY], Reach::At(lane("a")));
        let reads_b = home.grant(machine, None, &[INVENTORY], Reach::At(lane("b")));
        home.give_a_full_copy(&mut node);
        let held = tempfile::tempdir().unwrap();
        let folder = held.path().canonicalize().unwrap();
        for name in ["state", "one", "two", "models/llama", "outside"] {
            fs::create_dir_all(folder.join(name)).unwrap();
        }
        write_tree(&folder.join("models/llama"), &[("weights.bin", 90_000)]);
        write_tree(&folder.join("outside"), &[("precious", 5_000)]);
        let mapped = |name: &str, place: &str| Mapped {
            id: id(name),
            lane: lane(place),
            path: folder.join(name),
        };
        let config = Config {
            machine: machine.id,
            state: folder.join("state"),
            roots: vec![mapped("one", "a"), mapped("two", "b")],
            models: vec![folder.join("models")],
        };
        Rig {
            home,
            node,
            is_whole: true,
            folder,
            config,
            _folder: held,
            reads_b,
        }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.folder.join(path)
    }

    fn now(&self) -> Moment {
        Moment(self.home.now())
    }

    fn sync(&mut self) {
        self.home.exchange_after_an_erase_with(&mut self.node);
    }

    /// One tick of the carrier that is stopped when `stop` says so.
    fn tick(&mut self, carrier: &mut host_node::outside::cache::Carrier, stop: &dyn Fn() -> bool) {
        let now = self.now();
        let mut line = Line {
            node: &mut self.node,
            is_whole: self.is_whole,
        };
        carrier.turn(now, 1, &mut line, stop).unwrap();
        self.sync();
    }

    fn list(&mut self) -> Inventory {
        let whole = (self.config.machine, 0u32, u32::MAX);
        let list: Option<Inventory> = self.home.owner(INVENTORY, &whole, log_place());
        list.expect("the machine reported")
    }

    /// The Owner asks for room, and the machine hears of it.
    fn ask(&mut self) -> Vec<Pick> {
        let machine = self.config.machine;
        let ask = Prune {
            machine,
            ask: Ask::MakeRoom,
        };
        let pruned: Option<Pruned> = self.home.owner(PRUNE, &ask, log_place());
        self.sync();
        pruned.unwrap().plan.picks
    }

    /// What the home machine was told of the picks of the last request.
    fn ends(&mut self) -> Vec<(Id, End)> {
        let served = self.list().served.expect("a request was served");
        let ended = served.ended.into_iter();
        ended.map(|ended| (ended.key, ended.end)).collect()
    }
}

fn order(home: &mut Vault, place: Place, name: &str) {
    let mut pin = orders::pin("");
    pin.scope_form = Name::new("test.scope");
    orders::order(home, &pin, place, |order| {
        order.wishes.warm.push(WarmInput {
            name: name.into(),
            is_cache: true,
        });
    });
}

fn listed<'a>(list: &'a Inventory, name: &str) -> &'a Listed {
    let key = cache::key(name);
    let found = list.trees.iter().find(|listed| listed.tree.key == key);
    found.unwrap_or_else(|| panic!("{name} is listed"))
}

const GO: &dyn Fn() -> bool = &|| false;

#[test]
fn adapter_round_trip() {
    let mut rig = Rig::open();
    let one = rig.at("one");
    let mirror = one.join("toolchain");
    write_tree(&mirror, &[("bin/cc", 70_000), ("lib/libc.a", 300_000)]);
    File::create(mirror.join("lib/cores"))
        .unwrap()
        .set_len(1 << 40)
        .unwrap();
    fs::set_permissions(mirror.join("bin/cc"), Permissions::from_mode(0o400)).unwrap();
    fs::set_permissions(mirror.join("lib"), Permissions::from_mode(0o500)).unwrap();
    fs::set_permissions(&mirror, Permissions::from_mode(0o500)).unwrap();
    let links = one.join("links");
    write_tree(&links, &[("own", 9_000)]);
    symlink(rig.at("outside"), links.join("out")).unwrap();
    symlink(rig.at("outside/precious"), links.join("file")).unwrap();
    symlink(rig.at("models/llama"), links.join("model")).unwrap();
    symlink("../..", links.join("up")).unwrap();
    let weights = one.join("weights");
    write_tree(&weights, &[("notes", 100)]);
    let model = rig.at("models/llama/weights.bin");
    fs::hard_link(&model, weights.join("weights.bin")).unwrap();
    symlink(rig.at("outside"), one.join("linked")).unwrap();
    fs::write(one.join("loose"), b"no tree").unwrap();
    write_tree(&rig.at("two/deps"), &[("index", 40_000)]);
    let sizes = [&mirror, &links, &weights, &rig.at("two/deps")].map(|path| du(path));
    let outside = du(&rig.at("outside")) + du(&rig.at("models"));
    // Work of the second lane waits for its tree.
    order(&mut rig.home, lane("b"), "deps");

    let cache = Cache::init(rig.config.clone()).unwrap();
    let mut carrier = cache.carrier(rig.now()).unwrap();
    rig.tick(&mut carrier, GO);
    let list = rig.list();
    let names = ["toolchain", "links", "weights", "deps"];
    assert_eq!(list.count, 4);
    for (name, size) in names.into_iter().zip(sizes) {
        assert_eq!(listed(&list, name).tree.charge, Some(size), "{name}");
    }
    assert!(sizes[0] < 1 << 30, "the bytes on the disk: {}", sizes[0]);
    let [volume] = list.volumes.as_slice() else {
        panic!("one volume: {:?}", list.volumes);
    };
    assert_eq!((volume.charge, volume.whole), (sizes.iter().sum(), true));
    // What was just found counts as used now.
    assert_eq!(rig.ask(), []);

    // A day later the machine reports again when it is due, and the Schedule asks for what is free.
    rig.home.machine.later(DAY);
    rig.tick(&mut carrier, GO);
    let list = rig.list();
    let fates = names.map(|name| listed(&list, name).fate);
    let (goes, stays) = (Fate::Goes(Why::Pressure), Fate::Stays);
    let kept = [stays(Keep::Protected), stays(Keep::Wanted)];
    assert_eq!(fates, [goes, goes, kept[0], kept[1]]);
    rig.home.tick_after(1_000);
    let request = rig.list().request.expect("the Schedule asked");
    assert_eq!(request.picks.len(), 2);
    assert_eq!(rig.list().served, None);
    rig.sync();
    rig.tick(&mut carrier, GO);

    let mut ends = rig.ends();
    let mut freed = [0, 1].map(|n| (cache::key(names[n]), End::Freed { bytes: sizes[n] }));
    ends.sort_by_key(|(key, _)| *key);
    freed.sort_by_key(|(key, _)| *key);
    assert_eq!(ends, freed);
    assert!(!mirror.exists() && !links.exists());
    assert_eq!(du(&rig.at("outside")) + du(&rig.at("models")), outside);
    assert_eq!(fs::read(&model).unwrap().len(), 90_000);
    assert!(weights.join("weights.bin").exists() && rig.at("two/deps/index").exists());
    assert!(one.join("linked").exists() && one.join("loose").exists());
    let list = rig.list();
    let held = sizes[2] + sizes[3];
    let volume = &list.volumes[0];
    assert_eq!((list.count, volume.charge), (2, held));
    assert_eq!((volume.goes, volume.shortfall), (0, held));

    // A link or another folder in the place of a root is not the root, and not an empty one either.
    let moved = rig.at("one.moved");
    fs::rename(&one, &moved).unwrap();
    for other in ["link", "folder"] {
        match other {
            "link" => symlink(rig.at("outside"), &one).unwrap(),
            _ => write_tree(&one, &[("stranger/file", 10)]),
        }
        rig.home.machine.later(HOUR);
        rig.tick(&mut carrier, GO);
        let list = rig.list();
        assert!(!list.volumes[0].whole && list.count == 1, "{other}");
        let job = cache.take(id("one"), "weights", id("job"), Hold::Uses, rig.now());
        assert!(matches!(job, Err(Error::Absent)), "{other}");
        match other {
            "link" => fs::remove_file(&one).unwrap(),
            _ => fs::rename(&one, rig.at("stranger")).unwrap(),
        }
    }
    fs::rename(&moved, &one).unwrap();

    let filled = cache.take(id("one"), "big", id("filler"), Hold::Fills, rig.now());
    let filled = filled.unwrap();
    write_tree(&filled, &[("a", 9_000), ("b", 9_000), ("c/d", 9_000)]);
    // Its charge is compared below with what is left of it and with what its removal gives back.
    settle(&filled);
    fs::set_permissions(&filled, Permissions::from_mode(0o500)).unwrap();
    assert!(!one.join("big").exists(), "no job finds it half full");
    cache
        .ready(id("one"), "big", id("filler"), rig.now())
        .unwrap();
    rig.home.machine.later(DAY);
    rig.tick(&mut carrier, GO);
    let picks = rig.ask();
    assert_eq!(picks.len(), 1);
    let asked = Cell::new(0);
    let dies = || {
        asked.set(asked.get() + 1);
        assert!(asked.get() < 5, "the machine goes down");
        false
    };
    let died = catch_unwind(AssertUnwindSafe(|| rig.tick(&mut carrier, &dies)));
    assert!(died.is_err() && !one.join("big").exists());
    drop(carrier);
    drop(cache);
    let cache = Cache::open(rig.config.clone()).unwrap();
    let mut carrier = cache.carrier(rig.now()).unwrap();
    let key = cache::key("big");
    for _ in 0..2 {
        rig.tick(&mut carrier, GO);
        assert_eq!(rig.ends(), [(key, End::Unknown(Found::Left))]);
    }
    let left = listed(&rig.list(), "big").clone();
    assert_eq!(
        (left.tree.stage, left.fate),
        (Stage::Left, Fate::Goes(Why::Left))
    );
    assert!(left.tree.charge.unwrap() < picks[0].charge);
    // A new request finishes it.
    assert_eq!(rig.ask().len(), 1);
    rig.tick(&mut carrier, GO);
    let bytes = left.tree.charge.unwrap();
    assert_eq!(rig.ends(), [(key, End::Freed { bytes })]);
    assert_eq!(rig.list().count, 2);

    // The vault was told no name and no path.
    for word in ["toolchain", "weights.bin", rig.folder.to_str().unwrap()] {
        assert_eq!(
            rig.home.tables_holding(word.as_bytes()),
            Vec::<String>::new()
        );
        rig.home.reopen();
    }
}

#[test]
fn a_trees_charge_equals_its_bytes_on_the_disk_once_written() {
    let mut rig = Rig::open();
    let tree = rig.at("one/pieces");
    fs::create_dir_all(tree.join("deep")).unwrap();
    for _ in 0..100 {
        for name in ["a", "b", "deep/c"] {
            let at = tree.join(name);
            let file = File::options().create(true).append(true).open(at);
            file.unwrap().write_all(&[7; 700]).unwrap();
        }
    }
    let sparse = File::create(tree.join("deep/sparse")).unwrap();
    sparse.set_len(1 << 40).unwrap();
    sparse.write_all_at(&[7; 5_000], 1 << 30).unwrap();
    drop(sparse);
    let size = du(&tree);

    let cache = Cache::init(rig.config.clone()).unwrap();
    let mut carrier = cache.carrier(rig.now()).unwrap();
    rig.tick(&mut carrier, GO);
    let charge = listed(&rig.list(), "pieces").tree.charge;
    assert_eq!(charge, Some(size));
}

#[test]
fn of_the_trees_a_job_fills_only_the_one_it_names_is_ready() {
    let mut rig = Rig::open();
    let cache = Cache::init(rig.config.clone()).unwrap();
    let mut carrier = cache.carrier(rig.now()).unwrap();
    let (root, filler, other, now) = (id("one"), id("filler"), id("other"), rig.now());
    for name in ["a", "b", "c"] {
        let filled = cache.take(root, name, filler, Hold::Fills, now).unwrap();
        write_tree(&filled, &[("file", 9_000)]);
    }
    let mut stages = |rig: &mut Rig| {
        rig.home.machine.later(HOUR);
        rig.tick(&mut carrier, GO);
        let list = rig.list();
        ["a", "b", "c"].map(|name| listed(&list, name).tree.stage)
    };
    let (filling, ready, left) = (Stage::Filling, Stage::Ready, Stage::Left);

    let moved = cache.ready(root, "b", filler, now).unwrap();
    assert_eq!(moved, rig.at("one/b"));
    let used = cache.take(root, "b", other, Hold::Uses, now).unwrap();
    assert!(used.join("file").exists());
    for refused in [
        cache.take(root, "a", other, Hold::Uses, now),
        cache.ready(root, "a", other, now),
        cache.ready(id("two"), "a", filler, now),
    ] {
        assert!(matches!(refused, Err(Error::Absent)), "{refused:?}");
    }
    assert!(!rig.at("one/a").exists());
    assert_eq!(stages(&mut rig), [filling, ready, filling]);

    let moved = cache.ready(root, "a", filler, now).unwrap();
    assert_eq!(moved, rig.at("one/a"));
    cache.let_go(filler, now).unwrap();
    assert_eq!(stages(&mut rig), [ready, ready, left]);
}

/// One tree of the first root and one like it of the second, free to go and asked for.
fn asked() -> (Rig, Cache, Vec<Pick>) {
    let mut rig = Rig::open();
    for tree in ["one/tree", "two/other"] {
        write_tree(&rig.at(tree), &[("a", 9_000), ("b", 9_000), ("c/d", 9_000)]);
        settle(&rig.at(tree));
    }
    let cache = Cache::init(rig.config.clone()).unwrap();
    let mut carrier = cache.carrier(rig.now()).unwrap();
    rig.tick(&mut carrier, GO);
    rig.home.machine.later(DAY);
    rig.tick(&mut carrier, GO);
    drop(carrier);
    let picks = rig.ask();
    assert_eq!(picks.len(), 2);
    (rig, cache, picks)
}

/// What the carrier told of the pick of the first root, after one tick with `stop`.
fn end_of_tree(rig: &mut Rig, cache: &Cache, stop: &dyn Fn() -> bool) -> End {
    let mut carrier = cache.carrier(rig.now()).unwrap();
    rig.tick(&mut carrier, stop);
    let ends = rig.ends();
    // Each pick is tried once.
    rig.tick(&mut carrier, GO);
    assert_eq!(rig.ends(), ends);
    let key = cache::key("tree");
    ends.iter().find(|(tree, _)| *tree == key).unwrap().1
}

#[test]
fn what_the_vault_says_now_keeps_a_tree() {
    let check = |why: Skip, before: fn(&mut Rig, &Cache)| {
        let (mut rig, cache, _) = asked();
        before(&mut rig, &cache);
        assert_eq!(end_of_tree(&mut rig, &cache, GO), End::Skipped(why));
        assert!(rig.at("one/tree/c/d").exists());
    };
    check(Skip::Held(Keep::Wanted), |rig, _| {
        order(&mut rig.home, lane("b"), "tree");
        rig.sync();
    });
    check(Skip::Paused, |rig, _| {
        rig.home
            .put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new("paused")));
        rig.sync();
    });
    check(Skip::Held(Keep::Unseen), |rig, _| rig.is_whole = false);
    check(Skip::Changed, |rig, cache| {
        let used = cache.take(id("one"), "tree", id("job"), Hold::Uses, rig.now());
        assert_eq!(used.unwrap(), rig.at("one/tree"));
    });
    check(Skip::Held(Keep::Booked), |rig, cache| {
        cache
            .take(id("one"), "tree", id("job"), Hold::Booked, rig.now())
            .unwrap();
    });
    let (mut rig, cache, _) = asked();
    rig.home.take_back(rig.reads_b);
    rig.sync();
    let first = end_of_tree(&mut rig, &cache, GO);
    assert!(matches!(first, End::Freed { .. }) && !rig.at("one/tree").exists());
    let other = (cache::key("other"), End::Skipped(Skip::Authority));
    assert!(rig.ends().contains(&other) && rig.at("two/other/a").exists());
}

// Change the disk after the report, before the carrier asks the vault to clear the pick.
fn race(why: Skip, change: impl FnOnce(&Cache, &Path, Moment)) {
    let (mut rig, cache, _) = asked();
    let (at, now) = (rig.folder.clone(), rig.now());
    let pending = Cell::new(Some(change));
    let stop = || {
        if let Some(change) = pending.take() {
            change(&cache, &at, now);
        }
        false
    };
    assert_eq!(end_of_tree(&mut rig, &cache, &stop), End::Skipped(why));
    assert!(rig.at("one/tree/c/d").exists());
}

#[test]
fn what_happens_after_the_vault_answered_keeps_a_tree() {
    for (hold, release, why) in [
        (Hold::Booked, false, Skip::Held(Keep::Booked)),
        (Hold::Uses, false, Skip::Changed),
        (Hold::Uses, true, Skip::Changed),
    ] {
        race(why, |cache, _, now| {
            cache.take(id("one"), "tree", id("job"), hold, now).unwrap();
            if release {
                cache.let_go(id("job"), now).unwrap();
            }
        });
    }
    for (moved, why) in [("one/tree", Skip::Changed), ("one", Skip::Root)] {
        race(why, |_, at, _| {
            fs::rename(at.join(moved), at.join("before")).unwrap();
            write_tree(&at.join("one/tree"), &[("c/d", 9000)]);
        });
    }
    race(Skip::Held(Keep::Protected), |_, at, _| {
        fs::hard_link(
            at.join("models/llama/weights.bin"),
            at.join("one/tree/model"),
        )
        .unwrap();
    });
    race(Skip::Held(Keep::Unmeasured), |_, at, _| {
        fs::rename(at.join("models"), at.join("elsewhere")).unwrap();
    });

    let (mut rig, cache, _) = asked();
    let state = rig.at("state");
    // Each result is recorded under the same fence, so hold it anew before each pick.
    let end = thread::scope(|scope| {
        let stop = || {
            let dir = File::open(&state).unwrap();
            dir.lock().unwrap();
            scope.spawn(move || {
                proofs_host::program::wait_within(
                    Duration::from_secs(5),
                    "recording the skipped cache pick",
                    lock::waiter(&dir, Duration::from_millis(150)),
                )
            });
            false
        };
        end_of_tree(&mut rig, &cache, &stop)
    });
    assert_eq!(end, End::Skipped(Skip::Fenced));
    assert!(rig.ends().contains(&(cache::key("other"), end)));
    assert!(rig.at("one/tree/c/d").exists() && rig.at("two/other/a").exists());
}

#[test]
fn a_pause_in_the_middle_leaves_the_rest_to_the_next_request() {
    let (mut rig, cache, picks) = asked();
    let mut carrier = cache.carrier(rig.now()).unwrap();
    let asked = Cell::new(0);
    let paused = || {
        asked.set(asked.get() + 1);
        asked.get() > 3
    };
    rig.tick(&mut carrier, &paused);
    let ends = rig.ends();
    let End::Cut { bytes } = ends[0].1 else {
        panic!("cut short: {ends:?}");
    };
    assert_eq!(ends[1].1, End::Skipped(Skip::Paused));
    let list = rig.list();
    let first = list.trees.iter().find(|t| t.tree.key == ends[0].0).unwrap();
    assert_eq!(first.tree.stage, Stage::Left);
    let whole = picks.iter().find(|pick| pick.key == ends[0].0).unwrap();
    assert_eq!(first.tree.charge, Some(whole.charge - bytes));
    assert_eq!(rig.ask().len(), 2);
    rig.tick(&mut carrier, GO);
    assert_eq!(rig.list().count, 0);
}

#[test]
fn a_link_put_in_the_way_of_a_reclaim_leads_nowhere() {
    let (mut rig, cache, picks) = asked();
    let pick = picks.iter().find(|pick| pick.root == id("one")).unwrap();
    let own = rig
        .at("one/.oneiron-cache")
        .join(pick.generation.to_string());
    for file in ["a", "b"] {
        fs::remove_file(rig.at("one/tree").join(file)).unwrap();
    }
    write_tree(&rig.at("outside"), &[("d", 5_000)]);
    let (kept, outside, asked) = (rig.at("kept"), rig.at("outside"), Cell::new(0));
    // The tree, the folder in it, the file in that: when the file's turn comes, its folder is a link that leads out.
    let swaps = || {
        asked.set(asked.get() + u32::from(own.exists()));
        if own.exists() && asked.get() == 3 {
            fs::rename(own.join("c"), &kept).unwrap();
            symlink(&outside, own.join("c")).unwrap();
        }
        false
    };
    let end = end_of_tree(&mut rig, &cache, &swaps);
    assert!(matches!(end, End::Cut { bytes: 1.. }), "{end:?}");
    assert!(kept.exists() && !kept.join("d").exists());
    for (file, bytes) in [("d", 5_000), ("precious", 5_000)] {
        assert_eq!(fs::read(outside.join(file)).unwrap().len(), bytes);
    }
}

#[test]
fn an_unfinished_reclaim_is_looked_up() {
    for (found, tree_is_back) in [(Found::Gone, false), (Found::Untouched, true)] {
        let (mut rig, cache, picks) = asked();
        let pick = picks.iter().find(|pick| pick.root == id("one")).unwrap();
        let mut carrier = cache.carrier(rig.now()).unwrap();
        assert!(matches!(cache.carrier(rig.now()), Err(Error::Busy)));
        // It dies on the first file of whichever tree comes first, so both are tried that way.
        let own = rig
            .at("one/.oneiron-cache")
            .join(pick.generation.to_string());
        let dies = || {
            assert!(!own.exists(), "the machine goes down");
            false
        };
        let died = catch_unwind(AssertUnwindSafe(|| rig.tick(&mut carrier, &dies)));
        assert!(died.is_err() && own.exists());
        drop(carrier);
        // The disk as it would stand had the machine stopped a moment later, or a moment before.
        if tree_is_back {
            fs::rename(&own, rig.at("one/tree")).unwrap();
        } else {
            fs::remove_dir_all(&own).unwrap();
        }
        let mut carrier = cache.carrier(rig.now()).unwrap();
        rig.tick(&mut carrier, GO);
        let ends = rig.ends();
        assert!(
            ends.contains(&(cache::key("tree"), End::Unknown(found))),
            "{ends:?}"
        );
        assert_eq!(rig.at("one/tree/c/d").exists(), tree_is_back);
        let still = rig
            .list()
            .trees
            .iter()
            .any(|t| t.tree.stage == Stage::Ready);
        assert_eq!(still, tree_is_back);
    }
}

#[test]
fn only_plain_folders_apart_from_each_other_are_mapped() {
    let rig = Rig::open();
    symlink(rig.at("one"), rig.at("link")).unwrap();
    let bad = [
        "models/llama",
        "models",
        "two",
        "state",
        "link",
        "gone",
        "link/../one",
        "",
    ];
    for path in bad
        .map(|name| rig.at(name))
        .into_iter()
        .chain([PathBuf::from("one")])
    {
        let mut config = rig.config.clone();
        config.roots[0].path = path.clone();
        assert!(
            matches!(Cache::init(config), Err(Error::Invalid)),
            "{path:?}"
        );
    }
    let mut twice = rig.config.clone();
    twice.roots[1].id = twice.roots[0].id;
    assert!(matches!(Cache::init(twice), Err(Error::Invalid)));

    let cache = Cache::init(rig.config.clone()).unwrap();
    assert!(matches!(
        Cache::init(rig.config.clone()),
        Err(Error::Invalid)
    ));
    for name in ["..", "../two", "a/b", "/", "", ".", ".oneiron-cache"] {
        let filled = cache.take(id("one"), name, id("job"), Hold::Fills, rig.now());
        assert!(matches!(filled, Err(Error::Absent)), "{name:?}");
    }
    let mut other = rig.config.clone();
    other.machine = id("another machine");
    assert!(matches!(Cache::open(other), Err(Error::Invalid)));
    let mut fewer = rig.config.clone();
    fewer.roots.pop();
    assert!(matches!(Cache::open(fewer), Err(Error::Invalid)));
    let book = rig.at("state/book");
    let mut bytes = fs::read(&book).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(book, bytes).unwrap();
    assert!(matches!(
        Cache::open(rig.config.clone()),
        Err(Error::Invalid)
    ));
}

#[test]
fn the_door_reads_the_forms() {
    let forms = Forms::of(
        &core_gate::tables::core_decl().unwrap(),
        &[declaration()],
        &[pack_gpu_jobs::forms],
    );
    let mut rig = Rig::open();
    let cache = Cache::init(rig.config.clone()).unwrap();
    let mut carrier = cache.carrier(rig.now()).unwrap();
    rig.tick(&mut carrier, GO);
    let machine = rig.config.machine;
    let ask = Prune {
        machine,
        ask: Ask::DryRun,
    };
    let mut call = |verb: Name, text: String| {
        let args = forms.args(&verb, &text, None).unwrap().unwrap();
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        let output = done(
            rig.home.owner_frame(verb.clone(), frame, log_place()),
            &verb,
        )
        .0;
        (forms.output(&verb, &output).unwrap(), output)
    };
    let (shown, output) = call(PRUNE, serde_json::to_string(&ask).unwrap());
    let pruned: Option<Pruned> = decode(&output);
    assert!(pruned.is_some() && shown == serde_json::json!(pruned));
    let page = serde_json::to_string(&(machine, 0u32, 10u32)).unwrap();
    let (shown, output) = call(INVENTORY, page);
    let list: Option<Inventory> = decode(&output);
    assert!(list.is_some() && shown == serde_json::json!(list));
}
