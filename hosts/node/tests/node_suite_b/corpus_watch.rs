//! A watched folder fed to a real vault with the real import pack, through its door. What the watcher says went, went
//! in the vault, and what stands there is read back with the vault's own verbs.

use core_base::fingerprint::Id;
use host_node::corpus_watch::{
    DELTA_BYTES, DELTA_WRITTEN_SINCE_MS, Profile, ProgramSink, Sink, State, Ticked, Watch,
    delta_ingest, memory_mirror, tick,
};
use pack_source_import::forms::{DocumentSeen, FolderDelta, ItemSeen, ItemState};
use pack_source_import::normalized::sha256;
use proofs_host::output_of;
use proofs_host::seats::Served;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};
use tempfile::TempDir;

/// After the delta ingest's cut-over, so that its profile reads the proof's files.
const NOW: i64 = DELTA_WRITTEN_SINCE_MS + 86_400_000;

/// A vault that serves the import pack, a source attached by the command line, and the folder it is fed from.
struct Fed {
    vault: Served,
    desk: TempDir,
    watch: Watch,
}

fn program(door: &Path, words: &[&str]) -> (i32, String, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_host-node"));
    let out = output_of(
        command
            .args(words)
            .env("ONEIRON_DOOR", door)
            .env_remove("ONEIRON_AS"),
    );
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (
        out.status.code().unwrap(),
        text(out.stdout),
        text(out.stderr),
    )
}

impl Fed {
    fn new(profile: Profile) -> Fed {
        let vault = Served::opening_bare(|opening| {
            opening
                .compiled
                .extend([pack_talk::declaration(), pack_source_import::declaration()]);
            opening.bodies.push(Arc::new(pack_talk::body()));
            opening.bodies.push(Arc::new(pack_source_import::body()));
            opening.forms.extend([
                pack_talk::forms as host_node::forms::WalkForms,
                pack_source_import::forms,
            ]);
        });
        for pack in ["talk", "import"] {
            let (code, _, err) = program(&vault.door, &["install", pack]);
            assert_eq!(code, 0, "{err}");
        }
        vault.passes(3);
        let (code, out, err) = program(
            &vault.door,
            &[
                "corpus-watch",
                "attach",
                "--profile",
                profile.name,
                "--place",
                &vault.place.to_string(),
            ],
        );
        assert_eq!((code, err.as_str()), (0, ""));
        let desk = tempfile::tempdir().unwrap();
        fs::create_dir(desk.path().join("folder")).unwrap();
        let watch = Watch {
            profile,
            root: desk.path().join("folder"),
            source: serde_json::from_value(json!(out.trim())).unwrap(),
            state: desk.path().join("state.json"),
            off_file: desk.path().join("off"),
            dry_run: false,
        };
        Fed { vault, desk, watch }
    }

    /// A page of the folder, written a minute before `NOW`.
    fn write(&self, name: &str, text: &str) {
        let path = self.watch.root.join(name);
        fs::write(&path, text).unwrap();
        let at = UNIX_EPOCH + Duration::from_millis(NOW as u64) - Duration::from_secs(60);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    fn remove(&self, name: &str) {
        fs::remove_file(self.watch.root.join(name)).unwrap();
    }

    /// Three pages of which no two go in one delta.
    fn write_large_pages(&self) {
        let page = "word ".repeat(DELTA_BYTES / 5 / 2);
        for n in 0..3 {
            self.write(&format!("x-page-{n}.md"), &format!("# {n}\n\n{page}"));
        }
    }

    /// One tick whose deltas go through the door, until `takes` of them went: the next finds the vault busy.
    fn tick(&self, at: i64, takes: usize) -> (Ticked, Vec<FolderDelta>) {
        let mut door = ProgramSink {
            program: PathBuf::from(env!("CARGO_BIN_EXE_host-node")),
            door: self.vault.door.clone(),
            as_key: None,
            place: serde_json::from_value(self.vault.place.clone()).unwrap(),
        };
        let mut sent = Vec::new();
        let mut sink = |delta: &FolderDelta| {
            if sent.len() == takes {
                return Err("gate.busy".to_owned());
            }
            let ran = door.send(delta)?;
            sent.push(delta.clone());
            Ok(ran)
        };
        let ticked = tick(&self.watch, &mut sink, at).unwrap();
        (ticked, sent)
    }

    fn kept(&self, name: &str) -> bool {
        State::load(&self.watch.state, self.watch.source)
            .files
            .contains_key(name)
    }

    fn read(&self, what: Value) -> Value {
        self.vault.owner("import.read", what)
    }

    /// What the vault says of each text that ever landed from the source, by the last batch that speaks of it.
    fn items(&self) -> BTreeMap<[u8; 32], ItemSeen> {
        let batches =
            self.read(json!({"Batches": {"source": self.watch.source}}))["Batches"].take();
        let mut batches: Vec<(u64, Value)> = batches
            .as_array()
            .unwrap()
            .iter()
            .map(|batch| (batch["at"].as_u64().unwrap(), batch["batch"].clone()))
            .collect();
        batches.sort_by_key(|(at, _)| *at);
        let mut items = BTreeMap::new();
        for (_, batch) in batches {
            let seen: Vec<ItemSeen> = serde_json::from_value(
                self.read(json!({"Items": {"batch": batch}}))["Items"].take(),
            )
            .unwrap();
            items.extend(
                seen.into_iter()
                    .filter_map(|item| Some((item.sha256?, item))),
            );
        }
        items
    }

    fn item(&self, text: &str) -> ItemSeen {
        self.items()
            .remove(&sha256(text.as_bytes()))
            .expect("the text landed")
    }

    fn document(&self, item: &ItemSeen) -> DocumentSeen {
        serde_json::from_value(
            self.read(json!({"Document": {"document": item.document.unwrap()}}))["Document"].take(),
        )
        .unwrap()
    }

    /// The documents a search of the vault finds for a word.
    fn found(&self, word: &str) -> Vec<Id> {
        let hits = self.vault.owner(
            "import.search",
            json!({"query": word, "project": null, "tag": null, "limit": 20}),
        )["hits"]
            .take();
        hits.as_array()
            .unwrap()
            .iter()
            .map(|hit| serde_json::from_value(hit["document"].clone()).unwrap())
            .collect()
    }
}

fn said(sent: &[FolderDelta]) -> Vec<&str> {
    sent.iter()
        .flat_map(|delta| &delta.deleted)
        .map(String::as_str)
        .collect()
}

const GONE: &str = "# Gone\n\nThe zanzibar page.\n";

#[test]
fn a_page_deleted_before_a_split_update_that_stopped_is_retracted_in_the_vault_at_the_next_tick() {
    let fed = Fed::new(memory_mirror());
    fed.write("gone.md", GONE);
    assert_eq!(fed.tick(NOW, 9).0.landed, 1);
    let landed = fed.item(GONE);
    assert_eq!(landed.state, ItemState::Landed);
    assert!(fed.found("zanzibar").contains(&landed.document.unwrap()));

    fed.remove("gone.md");
    fed.write_large_pages();
    let (stopped, sent) = fed.tick(NOW + 1_000, 1);
    assert!(
        stopped.refused.is_some() && sent.len() == 1 && said(&sent).is_empty(),
        "{stopped:?}"
    );
    assert!(fed.kept("gone.md"), "the vault was not told yet");
    assert_eq!(fed.item(GONE).state, ItemState::Landed);

    let (healthy, sent) = fed.tick(NOW + 2_000, 9);
    assert_eq!(
        (healthy.refused, healthy.retracted, said(&sent)),
        (None, 1, vec!["gone.md"])
    );
    assert!(!fed.kept("gone.md"));
    let gone = fed.item(GONE);
    assert_eq!(
        (gone.state, gone.document),
        (ItemState::Retracted, landed.document)
    );
    assert!(gone.retracted_at.is_some() && gone.gone_hash.is_some());
    // The profile keeps what left its folder (`RetractMode::Keep`): the item says that it is gone, its text stays.
    assert!(
        fed.document(&gone).text.contains("zanzibar")
            && fed.found("zanzibar").contains(&gone.document.unwrap())
    );
    assert_eq!(fed.tick(NOW + 3_000, 9).0.deltas, 0);
}

#[test]
fn a_draft_rides_with_the_word_that_the_one_it_replaces_is_gone_and_stands_in_the_vault() {
    let fed = Fed::new(delta_ingest());
    let (three, four) = (
        "research-brief-benchmark-hits-DRAFT-003.md",
        "research-brief-benchmark-hits-DRAFT-004.md",
    );
    let (text_three, text_four, old) = (
        "# Brief\n\nThe quokka draft.\n",
        "# Brief\n\nThe axolotl draft.\n",
        "# Old\n\nThe narwhal page.\n",
    );
    fed.write(three, text_three);
    fed.write(four, text_four);
    fed.write("old.md", old);
    fed.tick(NOW, 9);
    assert_eq!(
        (fed.item(text_four).state, fed.item(old).state),
        (ItemState::Landed, ItemState::Landed)
    );
    assert!(
        !fed.items().contains_key(&sha256(text_three.as_bytes())),
        "a lower draft waits"
    );
    assert_eq!(
        fed.found("axolotl"),
        [fed.item(text_four).document.unwrap()]
    );

    fed.remove(four);
    fed.remove("old.md");
    fed.write_large_pages();
    let (stopped, sent) = fed.tick(NOW + 1_000, 1);
    assert!(stopped.refused.is_some(), "{stopped:?}");
    assert!(
        sent[0].items.iter().any(|item| item.id == three),
        "the draft is in the first delta"
    );
    assert_eq!(
        said(&sent),
        [four],
        "with the word that the other is gone, and no other page"
    );
    assert!(fed.kept("old.md") && !fed.kept(four));

    let (healthy, sent) = fed.tick(NOW + 2_000, 9);
    assert_eq!((healthy.refused, said(&sent)), (None, vec!["old.md"]));
    assert!(
        sent.iter()
            .flat_map(|delta| &delta.items)
            .all(|item| item.id != three)
    );
    let stands = fed.item(text_three);
    assert_eq!(
        (stands.state, stands.retracted_at),
        (ItemState::Landed, None)
    );
    assert!(fed.document(&stands).text.contains("quokka"));
    assert!(fed.found("quokka").contains(&stands.document.unwrap()));
    assert_eq!(
        fed.found("axolotl"),
        [],
        "the draft it replaces is found no more"
    );
    assert_eq!(fed.item(old).state, ItemState::Retracted);
    assert_eq!(fed.tick(NOW + 3_000, 9).0.deltas, 0);
}

#[test]
fn the_command_line_feeds_a_folder_to_the_vault_behind_the_door() {
    let fed = Fed::new(memory_mirror());
    fed.write("gone.md", GONE);
    let (place, source) = (fed.vault.place.to_string(), fed.watch.source.to_hex());
    let path = |path: &Path| path.to_str().unwrap().to_owned();
    let (folder, state, now) = (
        path(&fed.watch.root),
        path(&fed.watch.state),
        NOW.to_string(),
    );
    let flags = [
        "--profile",
        "memory-mirror",
        "--folder",
        &folder,
        "--source",
        &source,
        "--state",
        &state,
        "--place",
        &place,
    ];
    let ticked = |more: &[&str], code: i32| -> Ticked {
        let (ended, out, err) = program(
            &fed.vault.door,
            &[&["corpus-watch", "tick"], &flags[..], more].concat(),
        );
        assert_eq!(ended, code, "{out}{err}");
        serde_json::from_str(&out).unwrap()
    };
    // A dry run asked for where a value is missing is no run at all.
    let full = [
        "--folder",
        &folder,
        "--source",
        &source,
        "--place",
        &place,
        "--profile",
        "memory-mirror",
    ];
    for (verb, more) in [
        ("tick", &["--state", "--dry-run"][..]),
        ("run", &["--state", "--dry-run"]),
        ("tick", &["--state", &state, "--off", "--dry-run"]),
        ("tick", &["--state", &state, "--as", "--dry-run"]),
        ("tick", &["--state", &state, "--now-ms", "--dry-run"]),
    ] {
        let (code, out, err) = program(
            &fed.vault.door,
            &[&["corpus-watch", verb], &full[..], more].concat(),
        );
        assert_eq!((code, out.as_str()), (2, ""), "{verb} {more:?}: {err}");
        assert!(err.contains("takes a value"), "{err}");
    }
    assert!(
        !fed.watch.state.exists() && fed.items().is_empty() && !Path::new("--dry-run").exists(),
        "the vault was told nothing"
    );
    let dry = ticked(&["--dry-run"], 0);
    assert_eq!(
        (dry.deltas, fed.watch.state.exists()),
        (1, false),
        "a dry run tells the vault nothing"
    );
    let first = ticked(&["--now-ms", &now], 0);
    assert_eq!((first.deltas, first.landed), (1, 1), "{first:?}");
    assert!(
        fed.found("zanzibar")
            .contains(&fed.item(GONE).document.unwrap())
    );
    assert_eq!(ticked(&[], 0).deltas, 0, "nothing is new");

    // A vault that does not take the delta makes the exit code 1, and the page waits for the next tick.
    fed.write("later.md", "# Later\n");
    let nobody = path(&fed.desk.path().join("nobody"));
    assert!(ticked(&["--door", &nobody], 1).refused.is_some());
    assert_eq!(ticked(&[], 0).landed, 1);

    let (code, unit, err) = program(
        &fed.vault.door,
        &[&["corpus-watch", "print-units"], &flags[..]].concat(),
    );
    assert_eq!(code, 0, "{err}");
    let exec = unit
        .lines()
        .find(|line| line.starts_with("ExecStart="))
        .expect("the unit's command");
    assert!(
        exec.contains("corpus-watch") && exec.contains(&source) && exec.contains(&folder),
        "{exec}"
    );
    for words in [
        &["corpus-watch"][..],
        &["corpus-watch", "nothing"],
        &["corpus-watch", "tick", "--profile", "memory-mirror"],
    ] {
        assert_eq!(program(&fed.vault.door, words).0, 2, "{words:?}");
    }
}
