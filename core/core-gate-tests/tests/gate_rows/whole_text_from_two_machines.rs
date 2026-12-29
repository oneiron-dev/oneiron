//! Row a-text-rewritten-on-two-machines-is-kept: one task's brief rewritten on two machines before they met. Both
//! machines then read one of the two whole, the other stands at the pin it was read at, and the brief is written on.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::fingerprint::Id;
use core_decls::grant::powers;
use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_gate::core_body::part_b::machine::{ResidenceArgs, SET_RESIDENCE};
use core_gate::core_body::part_b::replica_versions::{VersionsBesideArgs, read_versions_beside};
use core_gate::view::Reader;
use core_gate::{Gate, Ports};
use core_machine::{MachineId, ResidenceLevel};
use core_memory::text_ops::read_at;
use core_rows::document::{DocumentId, Version};
use core_rows::memory::{EntityId, TABLE_ENTITY};
use core_rows::scope::Place;
use core_rows::store::RowKey;
use laboratory::*;
use pack_tasks::forms::{
    Brief, BriefRef, BriefSeen, CreateArgs, Created, ReviseArgs, SteerArgs, SteerChange,
};
use pack_tasks::verbs;

/// The laptop (the laboratory's own vault) and the Mac, one Owner's, each with Tasks and a full copy.
struct Two {
    laptop: Lab,
    mac: Gate,
    owner: Device,
    maker: Device,
    place: Place,
}

/// A document's text and the pin it was read at.
type Pinned = (Version, String);

fn text_at(gate: &Gate, task: Id, at: Option<&Version>) -> Pinned {
    let head = DocumentId::head(EntityId(task));
    let read = read_at(&gate.store.snapshot(), head, at).expect("the brief's document reads");
    assert!(read.waiting.is_empty() && read.skipped.is_empty());
    (read.version, read.text)
}

fn objective(task: Id, words: &str) -> ReviseArgs {
    ReviseArgs {
        objective: Some(words.into()),
        ..ReviseArgs::of(task)
    }
}

impl Two {
    fn new() -> Two {
        let tasks = Pack(
            pack_tasks::declaration(),
            std::sync::Arc::new(pack_tasks::body()),
        );
        let mut laptop = Lab::with_packs(vec![tasks]);
        let owner = laptop.next_owner_device();
        let powers = [powers::READ, verbs::CREATE, verbs::REVISE, verbs::BRIEF];
        let maker = laptop.let_in_agent("Scout", &powers);
        let (_, place) = laptop.start_project("Library", None);
        let mac = laptop.pair_shallow(core_decls::grant::Reach::Vault, Ports::default());
        let (machine, level) = (MachineId(mac.machine()), ResidenceLevel::FullCopy);
        laptop.owner(SET_RESIDENCE, &ResidenceArgs { machine, level });
        Two {
            laptop,
            mac,
            owner,
            maker,
            place,
        }
    }

    /// A task of `who` with a brief, on both machines.
    fn task(&mut self, by_the_maker: bool) -> Id {
        let args = CreateArgs {
            brief: Brief {
                objective: "the first words".into(),
                ..Brief::default()
            },
            ..CreateArgs::line("Write the brief")
        };
        let who = by_the_maker.then_some(&self.maker);
        let made = self.laptop.call_at(who, verbs::CREATE, &args, self.place);
        let made: Created = decode(&done(made).0);
        self.laptop.exchange(&mut self.mac);
        made.task
    }

    fn on_the_laptop(&mut self, by_the_maker: bool, args: &ReviseArgs) {
        let who = by_the_maker.then_some(&self.maker);
        done(self.laptop.call_at(who, verbs::REVISE, args, self.place));
    }

    fn on_the_mac(
        &mut self,
        verb: core_base::register::Name,
        args: &impl serde::Serialize,
    ) -> Vec<u8> {
        let ms = self.laptop.next().recording.0;
        done(call_on_at(
            &mut self.mac,
            &self.owner,
            verb,
            args,
            self.place,
            ms,
        ))
        .0
    }

    /// The newest brief as each machine reads it: one and the same.
    fn brief(&mut self, task: Id) -> BriefSeen {
        let newest = BriefRef { task, revision: 0 };
        let here = self
            .laptop
            .call_at(OWNER, verbs::BRIEF, &newest, self.place);
        let here: BriefSeen = decode(&done(here).0);
        let there: BriefSeen = decode(&self.on_the_mac(verbs::BRIEF, &newest));
        assert_eq!(here, there, "both machines give the same brief");
        here
    }

    /// Whether a search by `word` finds the task: alike on both machines.
    fn finds(&mut self, task: Id, word: &str) -> bool {
        let query = SearchQuery {
            words: Some(word.into()),
            vector: None,
            tables: vec![TABLE_ENTITY],
            limit: 0,
            inside: Vec::new(),
        };
        let here = self.laptop.call_at(OWNER, SEARCH, &query, self.place);
        let found = [done(here).0, self.on_the_mac(SEARCH, &query)].map(|hits| {
            let hits: Vec<SearchHit> = decode(&hits);
            let task = RowKey::by_id(TABLE_ENTITY, task);
            hits.iter().any(|hit| hit.key == task)
        });
        assert_eq!(found[0], found[1], "both machines find alike by {word:?}");
        found[0]
    }

    /// The machines meet after each wrote a text apart, one that ends in a word of its own: one of the two reads on
    /// both, whole, and a search finds the task by its word and not by the other's; each stands at its pin on both,
    /// and a further revise of each machine is taken.
    fn meet(&mut self, task: Id, words: [&str; 2], by_the_maker: bool) {
        let apart = [&self.laptop.gate, &self.mac].map(|gate| text_at(gate, task, None));
        assert_ne!(apart[0], apart[1]);
        self.laptop.exchange(&mut self.mac);
        let seen = self.brief(task);
        assert!(words.contains(&seen.brief.objective.as_str()), "{seen:?}");
        assert_eq!((seen.revision, seen.newest), (2, 2));
        for text in words {
            let own = text.split(' ').next_back().expect("a last word");
            let reads = text == seen.brief.objective;
            assert_eq!(self.finds(task, own), reads, "{own:?}, of {text:?}");
        }
        for gate in [&self.laptop.gate, &self.mac] {
            assert!(
                apart.contains(&text_at(gate, task, None)),
                "one text, whole"
            );
            for (pin, text) in &apart {
                assert_eq!(&text_at(gate, task, Some(pin)).1, text, "each at its pin");
            }
        }
        self.on_the_laptop(by_the_maker, &objective(task, "written on, here"));
        self.laptop.exchange(&mut self.mac);
        self.on_the_mac(verbs::STEER, &steered(task, "written on, there"));
        self.laptop.exchange(&mut self.mac);
        let seen = self.brief(task);
        assert_eq!(seen.brief.objective, "written on, there");
        assert_eq!(seen.newest, 4);
    }
}

fn steered(task: Id, words: &str) -> SteerArgs {
    SteerArgs::Change(SteerChange {
        task,
        line: None,
        objective: Some(words.into()),
        done_means: None,
        waits_on: None,
        open_to_take: None,
        short_name: None,
    })
}

#[test]
fn whole_text_from_two_machines() {
    let mut two = Two::new();

    // 1. One person, two machines in step: both write a second revision, each its own.
    let task = two.task(false);
    let words = [
        "rewritten on the laptop",
        "rewritten on the Mac, and longer",
    ];
    two.on_the_laptop(false, &objective(task, words[0]));
    two.on_the_mac(verbs::REVISE, &objective(task, words[1]));
    two.meet(task, words, false);

    // 2. Two writers: the agent that made the task revises it, the Owner steers it.
    let task = two.task(true);
    let words = [
        "the words of the maker, at some length",
        "the words of the Owner",
    ];
    two.on_the_mac(verbs::STEER, &steered(task, words[1]));
    two.on_the_laptop(true, &objective(task, words[0]));
    two.meet(task, words, true);

    // 3. The brief is revised on the Mac; the Owner then changes the line alone on the laptop, whose row is the later.
    let task = two.task(false);
    two.on_the_mac(verbs::REVISE, &objective(task, "the newer brief"));
    let line = ReviseArgs {
        line: Some("Write the brief, soon".into()),
        ..ReviseArgs::of(task)
    };
    two.on_the_laptop(false, &line);
    two.laptop.exchange(&mut two.mac);
    let seen = two.brief(task);
    assert_eq!(
        (seen.brief.objective.as_str(), seen.newest),
        ("the newer brief", 2)
    );
}

/// Row what-people-write-keeps-both-versions: whoever is not given every edit of the brief is told that two versions of
/// the task stand, and gets the words of neither.
#[test]
fn a_sight_that_cuts_one_edit_lists_both_versions_without_their_words() {
    let mut two = Two::new();
    let task = two.task(false);
    two.on_the_laptop(false, &objective(task, "written on the laptop"));
    two.on_the_mac(verbs::REVISE, &objective(task, "written on the Mac"));
    two.laptop.exchange(&mut two.mac);

    let (reader, at) = (two.laptop.owner.0, two.laptop.next().recording);
    let readers = [Reader::Everything { reader, at }];
    let (gate, place) = (&two.laptop.gate, two.place);
    let words_without = |cut: Option<&RowKey>| -> Vec<Option<String>> {
        let seen = read_versions_beside(
            &gate.store.snapshot(),
            &gate.tables,
            &readers,
            place,
            &VersionsBesideArgs::default(),
            |key, _| Some(key) != cut,
        );
        let [row] = &seen.rows[..] else {
            panic!("the task alone: {seen:?}")
        };
        let versions = row.versions.iter();
        versions.map(|version| version.text.clone()).collect()
    };
    assert_eq!(words_without(None).iter().flatten().count(), 2);
    let edits = core_memory::document_rows(&gate.store.snapshot(), EntityId(task));
    let (first, _) = edits.first().expect("the brief's first edit");
    assert_eq!(words_without(Some(first)), [None, None]);
}
