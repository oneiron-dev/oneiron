//! The law of the Owner's words, over a simulated room that the module reads as it reads the vault's.
use super::*;
use proptest::prelude::*;
use std::cell::{Cell, RefCell};

const ROOM: &str = "0a";
/// These tests measure a start by its characters.
const SIZE: Size = view::Opening::chars;

/// A room as its vault gives it to the lead: pages of a few turns, so that a start has to read back.
#[derive(Default)]
struct Room {
    /// Whole turns, in the order they landed; `word` marks the Owner's words to the lead.
    turns: RefCell<Vec<Value>>,
    head: RefCell<Value>,
    now: u64,
    /// How many reads are answered before one is refused.
    refuses: Cell<Option<usize>>,
}

impl Room {
    /// A turn of `author` at `at`. Ids are in no order, as a vault's are.
    fn lands(&self, author: &str, at: u64, text: &str, end: &str, moves_head: bool) -> String {
        let mut turns = self.turns.borrow_mut();
        let turn = format!(
            "{:08x}",
            (turns.len() as u32 + 1).wrapping_mul(2_654_435_761)
        );
        let follows = self.head.borrow().clone();
        turns.push(json!({
            "turn": turn, "end": end, "word": author == "owner",
            "row": {"author": author, "at": at, "follows": follows},
            "messages": [{"text": text, "bytes": text.len()}]
        }));
        if moves_head {
            *self.head.borrow_mut() = json!(turn);
        }
        turn
    }

    /// The turns as the room is read: by time, then id.
    fn ordered(&self) -> Vec<Value> {
        let mut turns = self.turns.borrow().clone();
        turns.sort_by_key(|t| Spot::of(t).unwrap());
        turns
    }

    fn words(&self) -> Vec<String> {
        let words = self.ordered().into_iter().filter(|t| named(t));
        words.map(|t| text_of(&t["turn"])).collect()
    }

    fn has_ended(&self, turn: &str) -> bool {
        let turns = self.turns.borrow();
        turns
            .iter()
            .any(|t| t["turn"] == *turn && t["end"] == "Complete")
    }

    /// One of `turns` that has not ended ends.
    fn ends<'a>(&self, turns: impl Iterator<Item = &'a String>, which: usize) {
        let open: Vec<&String> = turns.filter(|turn| !self.has_ended(turn)).collect();
        if let Some(turn) = open.get(which % open.len().max(1)) {
            let mut turns = self.turns.borrow_mut();
            let turn = turns.iter_mut().find(|t| t["turn"] == ***turn).unwrap();
            turn["end"] = json!("Complete");
        }
    }

    fn asked(&self) -> Result<(), String> {
        let left = self.refuses.get();
        self.refuses.set(left.and_then(|n| n.checked_sub(1)));
        if left == Some(0) {
            return Err("refused".into());
        }
        Ok(())
    }
}

/// Whether the vault names a turn one of the Owner's words: it does so once the turn has ended.
fn named(t: &Value) -> bool {
    t["word"] == true && t["end"] == "Complete"
}

impl Reads for Room {
    fn page(&self, after: &Value, rows: usize, order: &str) -> Result<Value, String> {
        self.asked()?;
        let mut turns = self.ordered();
        let mut rows = rows;
        if order == "NewestFirst" {
            turns.reverse();
            rows = rows.min(4);
        }
        let after = after.get("turn").unwrap_or(after);
        let from = turns.iter().position(|t| t["turn"] == *after);
        let mut rest = turns.split_off(from.map_or(0, |i| i + 1));
        let more = rest.len() > rows;
        rest.truncate(rows);
        let sources: Vec<_> = rest
            .iter()
            .filter(|t| named(t))
            .map(|t| json!({"turn": t["turn"], "relayed": false}))
            .collect();
        let next = rest.last().filter(|_| more);
        let next = next.map(|t| json!({"at": t["row"]["at"], "turn": t["turn"]}));
        // A header gives the first 60 characters.
        for t in &mut rest {
            let text = text_of(&t["messages"][0]["text"]);
            t["messages"][0]["text"] = json!(text.chars().take(60).collect::<String>());
        }
        Ok(json!({"turns": rest, "next_after": next, "word_sources": sources}))
    }
    fn whole(&self, turns: &[Value]) -> Result<Vec<Value>, String> {
        if turns.is_empty() {
            return Ok(Vec::new());
        }
        self.asked()?;
        let all = self.turns.borrow();
        let find = |id: &Value| all.iter().find(|t| t["turn"] == *id).cloned();
        Ok(turns.iter().filter_map(find).collect())
    }
}

#[derive(Clone, Debug)]
enum Step {
    /// The Owner says something. It may not become the room's head (it was told after an older one), and the Owner may
    /// not have ended it yet.
    Says {
        head: bool,
        ended: bool,
        bytes: usize,
    },
    /// The Owner ends one of those.
    Finishes { which: usize },
    /// An ordinary turn of the lead's own.
    Posts,
    /// Something the Owner said on another machine a while ago comes in, or a turn of the lead's own there, that ended:
    /// it showed one of the words and left others.
    ComesIn { ago: u64, shows: Option<usize> },
    /// A start that has room for `most` characters.
    Starts { most: usize, meets: Meets },
    /// One of the open turns ends.
    Ends { which: usize },
    /// The next start is made with another key folder.
    Moves,
}

/// What a start may meet.
#[derive(Clone, Debug)]
struct Meets {
    /// A word lands just before its turn is opened.
    raced: bool,
    /// Something comes in from another machine between its page of the room and what it is told came in.
    between: bool,
    /// Nothing tells it what came in.
    cut: bool,
    /// After so many reads one is refused.
    refused: Option<usize>,
}

fn steps() -> impl Strategy<Value = Vec<(bool, Step)>> {
    let meets = (
        any::<bool>(),
        prop::bool::weighted(0.1),
        prop::bool::weighted(0.1),
        prop::option::weighted(0.2, 0..6usize),
    )
        .prop_map(|(raced, between, cut, refused)| Meets {
            raced,
            between,
            cut,
            refused,
        });
    let bytes = prop_oneof![9 => 1..400usize, 1 => 3_000..9_000usize];
    let most = prop_oneof![3 => 0..900usize, 1 => 0..40_000usize];
    let says = (any::<bool>(), prop::bool::weighted(0.8), bytes);
    let came = (0..6u64, prop::option::weighted(0.3, any::<usize>()));
    let step = prop_oneof![
        4 => says.prop_map(|(head, ended, bytes)| Step::Says { head, ended, bytes }),
        1 => any::<usize>().prop_map(|which| Step::Finishes { which }),
        1 => Just(Step::Posts),
        1 => came.prop_map(|(ago, shows)| Step::ComesIn { ago, shows }),
        4 => (most, meets).prop_map(|(most, meets)| Step::Starts { most, meets }),
        3 => any::<usize>().prop_map(|which| Step::Ends { which }),
        1 => Just(Step::Moves),
    ];
    // The clock may stand: turns of one moment are ordered by their ids alone.
    prop::collection::vec((any::<bool>(), step), 1..40)
}

type Turns = BTreeSet<String>;
type Checked = Result<(), TestCaseError>;

/// The lead, its room and the key folder of its starts, with what the law says of them.
struct Lead {
    room: Room,
    folder: tempfile::TempDir,
    /// Each opening, with the words it showed.
    opened: Vec<(String, Vec<String>)>,
    /// What is owed.
    owes: Turns,
    /// What landed since the last start that read the room, and what had not ended on the pages it read.
    fresh: Turns,
    open: Turns,
    /// The words that came in late, those of them no start has been told of, and what the last start could not look at
    /// by its own reads.
    late: Turns,
    untold: Turns,
    waits: Turns,
    /// The words the Owner did not end at once.
    slow: Turns,
    /// Those that a turn on another machine showed, of which a start was told that could not read all: they may be
    /// shown once more.
    again: Turns,
    /// Whether the next start has another key folder, and whether it has the room alone to go by.
    moved: bool,
    alone: bool,
}

impl Lead {
    fn new() -> Self {
        Self {
            room: Room::default(),
            folder: tempfile::tempdir().unwrap(),
            opened: Vec::new(),
            owes: Turns::new(),
            fresh: Turns::new(),
            open: Turns::new(),
            late: Turns::new(),
            untold: Turns::new(),
            waits: Turns::new(),
            slow: Turns::new(),
            again: Turns::new(),
            moved: true,
            alone: true,
        }
    }

    fn step(&mut self, step: Step) -> Checked {
        let now = self.now();
        match step {
            Step::Says { head, ended, bytes } => {
                let end = if ended { "Complete" } else { "Incomplete" };
                let word = self.room.lands("owner", now, &"w".repeat(bytes), end, head);
                if !ended {
                    self.slow.insert(word.clone());
                }
                self.fresh.insert(word);
            }
            Step::Finishes { which } => self.room.ends(self.slow.iter(), which),
            Step::Posts => {
                let text = "a plain turn";
                self.room.lands("lead", now, text, "Complete", true);
            }
            Step::ComesIn { ago, shows } => {
                let words = self.room.words();
                let shown = shows.and_then(|n| words.get(n % words.len().max(1)));
                let turn = match shown {
                    None => self.from_afar(now - ago),
                    Some(word) => {
                        let refs = [format!("{WORDS_OWED}0"), format!("{SHOWN}{word}")];
                        let text = opening_text(1, &refs, Some("far"), "h / m", "", "task");
                        let turn = self.room.lands("lead", now - ago, &text, "Complete", false);
                        self.opened.push((turn.clone(), vec![word.clone()]));
                        turn
                    }
                };
                self.untold.insert(turn);
            }
            Step::Ends { which } => {
                let openings = self.opened.iter().map(|(turn, _)| turn);
                self.room.ends(openings, which);
            }
            Step::Moves => {
                let _ = std::fs::remove_dir_all(self.folder.path().join(ROOMS_OWNER_WORDS));
                self.owes.clear();
                self.waits.clear();
                (self.moved, self.alone) = (true, true);
            }
            Step::Starts { most, meets } => self.starts(most, &meets)?,
        }
        Ok(())
    }

    fn now(&self) -> u64 {
        self.room.now + 10
    }

    fn from_afar(&self, at: u64) -> String {
        self.room.lands("owner", at, "from afar", "Complete", false)
    }

    fn starts(&mut self, most: usize, meets: &Meets) -> Checked {
        let newest = self.room.page(&Value::Null, 4, "NewestFirst").unwrap();
        let between = meets.between.then(|| self.from_afar(self.now()));
        self.untold.extend(between.clone());
        self.late.extend(self.untold.iter().cloned());
        let lost = meets.cut || self.moved;
        self.alone |= lost;
        let came = if lost {
            Turns::new()
        } else {
            self.untold.clone()
        };
        let arrived = Arrived {
            turns: came.iter().map(|turn| json!(turn)).collect(),
            lost,
            ..Arrived::default()
        };
        let (mut pages, mut unread) = (Pages::new(&newest, &self.room), Vec::new());
        let (folder, me) = (Some(self.folder.path()), json!("lead"));
        self.room.refuses.set(meets.refused);
        let mut words = Words::find(folder, ROOM, &me, &mut pages, &arrived, &mut unread);
        let first = words.next(ROOM, most, SIZE);
        if let Ok(read) = self.room.whole(&first) {
            words.take(&first, &read, &|_| false);
        }
        let all = words.read_on(&self.room, ROOM, most, SIZE).is_ok();
        words.keep();
        self.room.refuses.set(None);
        let read: Turns = pages.turns().map(|t| text_of(&t["turn"])).collect();
        prop_assert!(!words.again);
        self.untold.clear();
        self.moved = false;

        let owed: Vec<String> = words.owed.iter().map(|w| w.spot.turn.clone()).collect();
        // What could not be looked at waits for the next start, and what waited has been.
        let file = Kept::file(self.folder.path(), ROOM).unwrap();
        let kept = Kept::read(&file, &me).unwrap();
        prop_assert!(kept.late.is_empty() || !unread.is_empty());
        let told: Turns = self.waits.union(&came).cloned().collect();
        let looked: Turns = told.difference(&kept.late).cloned().collect();
        self.waits = kept.late;
        let said = self.room.words().into_iter();
        self.owes.extend(said.filter(|word| told.contains(word)));
        if unread.iter().any(|u| !u.part.contains("came in late")) {
            self.by_what_it_leaves(kept.words)?;
            let had = self.had(|turn| told.contains(turn));
            self.again.extend(had);
        } else {
            if self.alone {
                self.by_the_room_alone(&owed, |turn| read.contains(turn) || looked.contains(turn))?;
            } else {
                let mut new = &self.fresh | &self.open;
                new.append(&mut told.clone());
                let looks = |turn: &String| {
                    read.contains(turn) && new.contains(turn) || looked.contains(turn)
                };
                self.by_what_is_kept(&owed, looks)?;
            }
            self.alone = false;
            self.fresh = between.into_iter().collect();
            let has_not_ended = |turn: &String| !self.room.has_ended(turn);
            self.open = read.into_iter().filter(has_not_ended).collect();
        }
        // It cannot know of a turn that came in after its page when it was not told of it, or not given it.
        if !meets.between || unread.is_empty() && !lost {
            self.calls_read_what_they_say(&words, &owed)?;
        }

        let count = words.whole.len();
        // It reads whole as many as it has room for.
        let used = chars_of(&words.said(ROOM).concat());
        prop_assert!(!all || used > most || count == owed.len());
        let refs = words.refs(count);
        let mut text = opening_text(count, &refs, Some("s"), "h / m", "", "task");
        let now = self.now();
        if meets.raced {
            let word = self
                .room
                .lands("owner", now, "just before", "Complete", true);
            self.fresh.insert(word);
            text = raced(&text, words.read_to);
        }
        let turn = self.room.lands("lead", now, &text, "Incomplete", true);
        self.fresh.insert(turn.clone());
        self.opened.push((turn, owed[..count].to_vec()));
        Ok(())
    }

    /// The words shown by the turns that have ended, of those that `counts` takes.
    fn had(&self, counts: impl Fn(&String) -> bool) -> Turns {
        let ended = |turn: &String| self.room.has_ended(turn) && counts(turn);
        let openings = self.opened.iter().filter(|(turn, _)| ended(turn));
        openings.flat_map(|(_, shown)| shown.clone()).collect()
    }

    /// Nothing is settled by a start that could not read all: the next one is held to all of it. This one keeps what
    /// was owed, but for what an ended turn showed.
    fn by_what_it_leaves(&mut self, words: Vec<Word>) -> Checked {
        let left: Turns = words.into_iter().map(|word| word.spot.turn).collect();
        let had = self.had(|_| true);
        for word in &self.owes {
            let told = self.waits.contains(word) || had.contains(word);
            prop_assert!(told || left.contains(word), "{word}");
        }
        prop_assert!(left.is_subset(&self.owes));
        let waits = |word: &String| self.waits.contains(word);
        self.owes.retain(|word| waits(word) || left.contains(word));
        Ok(())
    }

    /// What is owed is what was and what has landed, ended or come in since, where this start `looks`, but for what a
    /// turn showed there that has ended since. What waits is owed and not shown yet.
    fn by_what_is_kept(&mut self, owed: &[String], looks: impl Fn(&String) -> bool) -> Checked {
        let said = self.room.words();
        let had = self.had(&looks);
        let new: Turns = said.iter().filter(|word| looks(word)).cloned().collect();
        self.owes.extend(new);
        self.owes.retain(|word| !had.contains(word));
        let again = std::mem::take(&mut self.again);
        self.owes.retain(|word| !again.contains(word));
        let once_more = owed.iter().filter(|word| again.contains(*word));
        self.owes.extend(once_more.cloned());
        let shows = |word: &String| self.owes.contains(word) && !self.waits.contains(word);
        let left = said.into_iter().filter(shows);
        prop_assert_eq!(owed, left.collect::<Vec<_>>());
        Ok(())
    }

    /// No word is lost, but one that came in late or was ended late. None is owed that an ended turn there showed.
    fn by_the_room_alone(&mut self, owed: &[String], looks: impl Fn(&String) -> bool) -> Checked {
        let had = self.had(|_| true);
        for word in self.room.words() {
            let told = self.late.contains(&word) || self.slow.contains(&word);
            prop_assert!(
                told || had.contains(&word) || owed.contains(&word),
                "{word}"
            );
        }
        for word in &self.owes {
            let told = self.waits.contains(word) || had.contains(word);
            prop_assert!(told || owed.contains(word), "{word}");
        }
        let had = self.had(looks);
        prop_assert!(!owed.iter().any(|word| had.contains(word)));
        self.again.clear();
        self.owes.retain(|word| self.waits.contains(word));
        self.owes.extend(owed.iter().cloned());
        Ok(())
    }

    /// The calls a start names read what they say, in order, to its last word: the block's own the words it shows, its
    /// last line's those after them.
    fn calls_read_what_they_say(&self, words: &Words, owed: &[String]) -> Checked {
        let count = words.whole.len();
        for (from, to) in [(0, count), (count, owed.len())] {
            if from == to {
                continue;
            }
            let args: Value = serde_json::from_str(&words.args(ROOM, from, to)).unwrap();
            let rows = args["rows"].as_u64().unwrap() as usize;
            let page = self.room.page(&args["after"], rows, "OldestFirst").unwrap();
            let turns: Vec<String> = turns_of(&page).map(|t| text_of(&t["turn"])).collect();
            if rows < READ_ROOM_ROWS {
                prop_assert_eq!(turns.last(), owed[..to].last());
            }
            let ours = turns.into_iter().filter(|turn| owed.contains(turn));
            prop_assert_eq!(ours.take(to - from).collect::<Vec<_>>(), &owed[from..to]);
        }
        Ok(())
    }
}

proptest! {
    /// A word is owed at every start until a turn whose opening showed it has ended, and at none after that, whatever
    /// lands between a start's read and its post, comes in late, is left unshown, ends out of order or is refused.
    /// Only what a start still has on its pages can end for it: words shown by a turn that ends later than that are
    /// shown again, and a word the Owner ends later than that is not told of. From the room alone no word is lost
    /// either, and none is shown again that an ended turn there showed.
    #[test]
    fn a_word_is_owed_until_a_turn_that_showed_it_has_ended(steps in steps()) {
        let mut lead = Lead::new();
        for (moves, step) in steps {
            lead.room.now += u64::from(moves);
            lead.step(step)?;
        }
    }
}

/// Every turn of the room gets a number, as the door gives it with the turn's id, and the Owner a name.
fn numbered(room: &Room) {
    let ids: Vec<Value> = room.ordered().iter().map(|t| t["turn"].clone()).collect();
    let numbers: Vec<String> = (1..=ids.len()).map(|n| format!("tn{n}")).collect();
    let result = json!({"output": ids, "model_output": numbers});
    view::heard(READ_TURN, &json!({"result": result}));
    let labels = json!({"output": {"labels": [["owner", "Ann"]]}});
    view::heard("people.read", &json!({"result": labels}));
}

proptest! {
    /// A start that shows a page of them is no longer than a harness shows whole, whatever it shows besides, and one
    /// word more would make it so. Where not even one word leaves it whole, the page is that of a start with nothing
    /// besides, and never less than one word. No page is short because too few were read: what a start reads is all
    /// that is owed, or more than a page holds. So it is in every script and in both views.
    #[test]
    fn a_page_of_words_leaves_its_start_whole(
        letter in prop::sample::select(vec!["w", "ж", "語"]),
        sizes in prop_oneof![
            prop::collection::vec(1..5_000usize, 1..12),
            prop::collection::vec(1..60usize, 1..200),
        ],
        cut in prop::option::of(0..12usize),
        rest in 0..12_000usize,
        numbers in any::<bool>(),
    ) {
        let room = Room::default();
        for (at, size) in sizes.iter().enumerate() {
            room.lands("owner", at as u64, &letter.repeat(*size), "Complete", true);
        }
        view::open(numbers.then_some("model"));
        numbered(&room);
        let turns = room.ordered();
        let owed = turns.iter().map(|t| Word::new(t, Spot::of(t).unwrap(), None, false));
        let mut words = Words { owed: owed.collect(), ..Words::default() };
        match cut {
            Some(read) => words.whole = turns.into_iter().take(read).collect(),
            None => words.read_on(&room, ROOM, START_WHOLE, SIZE).unwrap(),
        }
        let said = words.said(ROOM);
        let chars = |lines: &[String]| view::Opening::default().chars(lines);
        let length = |shown: usize| {
            let mut lines = vec![HEAD.to_owned()];
            lines.extend(said[..shown].concat());
            if shown < sizes.len() {
                lines.push(words.rest(shown, ROOM).0);
            }
            chars(&lines)
        };
        let fits = |rest: usize| (1..=said.len()).rev().find(|n| length(*n) + rest <= START_WHOLE);
        let page = fits(rest).or(fits(0)).unwrap_or(said.len().min(1));
        let (lines, part, shown) = words.block(ROOM, said.clone(), rest).unwrap();
        let (block, read) = (chars(&lines), chars(&said.concat()));
        let of_the_page = length(shown);
        view::open(None);
        prop_assert_eq!(shown, page);
        prop_assert_eq!((block, part.lines), (of_the_page, lines.len()));
        prop_assert!(cut.is_some() || said.len() == sizes.len() || read > START_WHOLE);
    }
}

/// A room over a slow path: each read of it takes two thirds of the time a start has left.
#[derive(Default)]
struct Slow {
    room: Room,
    left: RefCell<Vec<Deadline>>,
}

impl Slow {
    fn read<T>(&self, read: impl FnOnce(&Room) -> T) -> T {
        let left = Deadline::remaining().unwrap() / 3;
        let end = Deadline::enter(Instant::now() + left);
        self.left.borrow_mut().push(end);
        read(&self.room)
    }
}

impl Reads for Slow {
    fn page(&self, after: &Value, rows: usize, order: &str) -> Result<Value, String> {
        self.read(|room| room.page(after, rows, order))
    }
    fn whole(&self, turns: &[Value]) -> Result<Vec<Value>, String> {
        self.read(|room| room.whole(turns))
    }
}

#[test]
fn reading_leaves_a_start_half_of_its_time() {
    let _limit = Deadline::enter(Instant::now() + Duration::from_secs(600));
    let slow = Slow::default();
    let long = "x".repeat(6_000);
    for at in 1..=12 {
        slow.room.lands("owner", at, &long, "Complete", true);
    }
    let newest = slow.room.page(&Value::Null, 4, "NewestFirst").unwrap();
    let (mut pages, mut unread) = (Pages::new(&newest, &slow), Vec::new());
    let (me, arrived) = (json!("lead"), Arrived::default());
    let mut words = Words::find(None, ROOM, &me, &mut pages, &arrived, &mut unread);
    // One of the two older pages was read: the start owes the words on it and says that there may be older ones.
    assert_eq!((pages.older.len(), unread.len()), (1, 1));
    assert_eq!(words.owed.len(), 7);
    assert_eq!(words.refs(0), ["words owed from 0"]);
    // It has room for all of them, and reads whole what one read brings.
    words.read_on(&slow, ROOM, 100_000, SIZE).unwrap();
    assert_eq!((words.whole.len(), words.owed.len()), (2, 7));
}

#[test]
fn what_came_in_late_is_looked_at_as_the_time_allows() {
    let (slow, folder) = (Slow::default(), tempfile::tempdir().unwrap());
    let (me, folder) = (json!("lead"), Some(folder.path()));
    for at in 1..=20 {
        slow.room.lands("other", at * 10, "x", "Complete", true);
    }
    let owed = |room: &dyn Reads, came: &[String]| {
        let newest = slow.room.page(&Value::Null, 4, "NewestFirst").unwrap();
        let (mut pages, mut unread) = (Pages::new(&newest, room), Vec::new());
        let arrived = Arrived {
            turns: came.iter().map(|turn| json!(turn)).collect(),
            ..Arrived::default()
        };
        let mut words = Words::find(folder, ROOM, &me, &mut pages, &arrived, &mut unread);
        words.keep();
        (words.owed.len(), unread.len(), words.again)
    };
    assert_eq!(owed(&slow.room, &[]), (0, 0, false));
    let came = [15, 75, 135].map(|at| slow.room.lands("owner", at, "late", "Complete", false));
    let limit = Deadline::enter(Instant::now() + Duration::from_secs(600));
    // One was found by its own reads before half of the time was gone; the others wait for the next start.
    assert_eq!(owed(&slow, &came), (1, 1, false));
    slow.left.borrow_mut().clear();
    drop(limit);
    assert_eq!(owed(&slow.room, &[]), (3, 0, false));
}

#[test]
fn an_opening_told_again_leaves_what_landed_since_its_read() {
    let refs = ["word 0b".to_owned(), "note 0c".to_owned()];
    let text = opening_text(2, &refs, None, "h / m", "", "word 0d, words owed from 9)");
    let told = Told::of(&text);
    assert_eq!((told.shown.len(), told.from), (1, None));
    let again = raced(&text, 7);
    assert_eq!(Told::of(&again).from, Some(7));
    assert!(Told::of(&again).shown.contains("0b"));
    assert_eq!(
        again.split_once('\n').unwrap().1,
        text.split_once('\n').unwrap().1
    );
    assert_eq!(raced(&again, 9), again);
    let none = opening_text(0, &[], None, "h / m", "", "task");
    assert_eq!(Told::of(&raced(&none, 7)).from, Some(7));
    // Both stand in what a header shows of a message.
    let header = |text: &str| text.chars().take(60).collect::<String>();
    assert!(refs_of(&header(&again)).starts_with("word"));
    assert!(!refs_of(&header(&none)).starts_with("word"));
}

#[test]
fn a_word_is_shown_whole_with_its_author_and_how_it_came() {
    let mut turn = json!({"turn": "0b", "row": {"author": "0c", "at": 5}, "messages": [
        {"text": "one\n\n  two"}, {"text": "three"},
    ]});
    let mut word = Word::new(&turn, Spot::of(&turn).unwrap(), None, false);
    assert_eq!(
        word.lines(&turn, "0a"),
        [
            "- turn 0b in room 0a, by 0c, direct, at 5 (4 lines):",
            "  | one",
            "  | ",
            "  |   two",
            "  | three"
        ]
    );
    // A mark that stands on it is told in its line, as in every line that shows a turn.
    turn["messages"][1]["reactions"] =
        json!([{"mark": "👍", "by": [{"reactor": {"Person": "0d"}}]}]);
    word.relayed = true;
    assert_eq!(
        word.lines(&turn, "0a")[0],
        "- turn 0b in room 0a, by 0c, relayed (not Owner-signed), at 5, marked \"👍\" by 0d (4 lines):"
    );
    // A long text is kept in full pieces: it reads on where it was cut.
    let long = "x".repeat(PIECE);
    let turn = json!({"messages": [{"text": long}, {"text": "y"}]});
    assert!(words_in(&turn).ends_with("xy"));
}
