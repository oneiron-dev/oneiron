//! Long texts in a test's vault (objective 52, piece A2: a long text moves, and the word index is made again): how
//! the open vault's Store keeps the body of a row ([`Vault::text_kept`]), a round of the mover's walk over the rows
//! ([`Vault::round_of_texts`]), the packed pieces of bodies the Store asked the disk for
//! ([`Vault::body_pieces_asked`]), whether its word index is here ([`Vault::word_index_here`]), the word index let
//! go with a limit of the test's own ([`Vault::let_go_of_word_index`]), how often the mover let it go and made it
//! again because an ask needed it ([`Vault::word_index_moves`]), the files of the open vault's folder as they lie
//! ([`Vault::files_now`]), the one number of memory of this machine ([`Vault::memory_of`]), and the bytes the files
//! of rows and of bodies take in the closed folder ([`FolderSeen::rows_bytes`]). And a small pack whose one verb
//! asks Memory one question through each door a pack's body has ([`seeking`]), so that every reader of a
//! question's bodies is reached from a test.

use crate::large_files::FolderSeen;
use crate::{SettingPlace, Vault};
use core_gate::tier_of::pair_kept;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Query;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::tier_of::Pair;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, GrantAsked,
    HookOutcome, HookPoint, Pin, VerbDecl, Version,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const HOUR: u64 = 60 * 60 * 1000;
/// The most ticks one round of the walk over the rows is given: a page of the walk a tick.
const TICKS_MOST: usize = 400;

impl FolderSeen {
    /// The bytes on the disk of the files of rows the journal's head names, the files of bodies among them: not
    /// the files made from rows, not the file of the words, not the files of large bytes.
    pub fn rows_bytes(&self) -> u64 {
        let listed = self.unpacked.listed.iter();
        let rows = listed.filter(|file| !file.of_large && !file.of_words && !file.made_from_rows);
        rows.map(|file| file.bytes).sum()
    }
}

impl Vault {
    /// How the open vault's Store keeps the body of the row at `key`, as the core knows it: the bytes of the body,
    /// not packed, and the pair of the file of bodies it left its page for (`None`: it lies in the page of its
    /// row). `None`: no such row.
    pub fn text_kept(&mut self, key: &RowKey) -> Option<(u64, Option<Pair>)> {
        let kept = self.host().gate().store.text_kept(key)?;
        Some((
            kept.plain_bytes,
            kept.away.map(|copy| pair_kept(&copy.pair)),
        ))
    }

    /// The mover's walk over the rows goes round once, and asks of the word index at its end: a round begins an
    /// hour after the open and an hour after the round before it, on the vault's clock, and each tick walks one
    /// page. No act of a tick may be refused.
    pub fn round_of_texts(&mut self) {
        let before = self.host().gate().text_rounds();
        self.tick_after(HOUR);
        self.tick_after(HOUR);
        for _ in 0..TICKS_MOST {
            if self.host().gate().text_rounds() > before {
                return;
            }
            self.tick_after(1000);
        }
        panic!("the walk over the rows did not go round in {TICKS_MOST} ticks");
    }

    /// The packed pieces of bodies the open vault's Store read from the disk since its open, and how many times
    /// it asked the disk for them: the pieces of one ask are read together.
    pub fn body_pieces_asked(&mut self) -> (u64, u64) {
        let held = self.host().gate().store.pages_held();
        let held = held.expect("the Store keeps files of pages");
        (held.body_pieces_opened, held.body_asks)
    }

    /// True while the open vault's Store has its word index; false while it is let go and not made again.
    pub fn word_index_here(&mut self) -> bool {
        self.host().gate().store.word_index_kept().here
    }

    /// The open vault's word index is let go as the mover lets it go, with `one_by_one_most` the most documents an
    /// ask reads one by one while it is away (the mover's own limit is far above the documents of a test's vault):
    /// an index the mover let go already only takes the new limit. The bytes let go.
    pub fn let_go_of_word_index(&mut self, one_by_one_most: u64) -> u64 {
        let let_go = self.host().let_go_of_word_index(one_by_one_most);
        let_go.expect("the word index is let go")
    }

    /// How many times since the open the port's answer at a round's end let the word index go, and how many times
    /// the mover made it again because an ask was told it is being made (`Gate::word_index_moves`).
    pub fn word_index_moves(&mut self) -> (u64, u64) {
        self.host().gate().word_index_moves()
    }

    /// Every file under the open vault's Store folder, by its path in that folder, with its bytes: what a test
    /// compares before and after a step that is to write no file. The vault stays open, as its word index does (a
    /// close and an open would make the index again). Nothing is written.
    pub fn files_now(&mut self) -> BTreeMap<String, Vec<u8>> {
        let top = self.machine.data();
        let (mut files, mut folders) = (BTreeMap::new(), vec![top.clone()]);
        while let Some(folder) = folders.pop() {
            let entries = std::fs::read_dir(&folder).expect("a folder of the Store is read");
            for entry in entries.map(|entry| entry.expect("an entry of the folder")) {
                let (path, kind) = (entry.path(), entry.file_type().expect("its kind"));
                if kind.is_dir() {
                    folders.push(path);
                } else if kind.is_file() {
                    let name = path.strip_prefix(&top).expect("under the folder");
                    let bytes = std::fs::read(&path).expect("a file of the Store is read");
                    files.insert(name.to_string_lossy().into_owned(), bytes);
                }
            }
        }
        files
    }

    /// The Owner sets the one number of memory of this machine (the Setting `store.memory_bytes`): `bytes`, or
    /// "free" with `None`.
    pub fn memory_of(&mut self, bytes: Option<u64>) {
        let machine = self.host().gate().machine();
        let text = bytes.map_or_else(|| "free".to_owned(), |bytes| bytes.to_string());
        self.put_setting_at(
            core_gate::tables::keys::MEMORY_BYTES,
            SettingPlace::Machine(machine),
            Value::Text(text),
        );
    }
}

/// The pack of [`seeking`].
pub const SEEKING: Name = Name::new("seeking");
/// Its one verb, a read: the keys of the hits of one [`Seek`], best first.
pub const SEEK: Name = Name::new("seeking.seek");

/// One question of [`SEEK`]: its words, the tables it asks of (empty: every one) and its limit (0: none), with a
/// vector beside the words or not, handed to the body whole (`MemoryCalls::plain_search`) or hit by hit
/// (`MemoryCalls::search_each`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seek {
    pub words: String,
    pub tables: Vec<Name>,
    pub limit: u32,
    /// A vector beside the words: no count kept beside the rows answers such a question, and the body's door
    /// reads the index rows its view gives (`core_memory::narrowed`). Without one the counts answer it.
    pub by_vector: bool,
    pub hit_by_hit: bool,
}

/// The body of [`seeking`]. The deadline of a call's frame, where it names one, ends the reads of its question.
pub struct SeekingPack {
    declaration: Declaration,
    /// What is done at each hit the body's `each` is handed ([`SeekingPack::handling`]).
    handled: Box<dyn Fn() + Send + Sync>,
}

impl SeekingPack {
    /// The same body, which does `handled` inside its `each` at every hit it is handed (a [`Seek`] asked hit by hit):
    /// for a test in which time passes while a hit is handled ([`crate::MovedByHand`]).
    pub fn handling(self, handled: impl Fn() + Send + Sync + 'static) -> SeekingPack {
        SeekingPack {
            handled: Box::new(handled),
            ..self
        }
    }
}

/// The declaration and the body of a pack whose one verb [`SEEK`] asks Memory one question through the act's own
/// view, and answers the keys of its hits: hand both to `Build::with_pack`, and the declaration to
/// `Vault::install`. It asks for the power of its verb and the core's read power.
pub fn seeking() -> (Declaration, SeekingPack) {
    let mut d = Declaration::new(SEEKING, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(
        SEEK,
        Name::new("seeking.seek_args"),
        Name::new("seeking.found"),
    )];
    d.grant_asked = GrantAsked {
        powers: [SEEK, powers::READ].into_iter().collect(),
    };
    let body = SeekingPack {
        declaration: d.clone(),
        handled: Box::new(|| {}),
    };
    (d, body)
}

impl CompiledBody for SeekingPack {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        _name: &Name,
        _cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame = postcard::from_bytes::<ActInput>(input).expect("the frame of a call");
        let seek: Seek = postcard::from_bytes(&frame.args).expect("the arguments of a Seek");
        core.reads_end_by(None);
        let query = Query {
            words: Some(seek.words),
            vector: seek.by_vector.then(|| vec![1.0]),
            tables: seek.tables,
            limit: seek.limit as usize,
            ..Query::default()
        };
        let found: Vec<RowKey> = if seek.hit_by_hit {
            let mut found = Vec::new();
            core.memory().search_each(view, &query, &mut |one| {
                (self.handled)();
                found.push(one.hit.row);
                true
            });
            found
        } else {
            let hits = core.memory().plain_search(view, &query);
            hits.into_iter().map(|one| one.hit.row).collect()
        };
        let output = postcard::to_allocvec(&found).expect("plain data");
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
