//! L1: symbols ranked by words, over four fields of each piece of code: its name, its signature, the place it stands at
//! (the path, and what holds it there) and its body (BM25F). The index keeps the words of a piece by the piece's hash, so an update reads only the files
//! whose content hash changed and indexes only the pieces it never saw; a file that moved is no new piece at all.

use std::collections::{BTreeMap, BTreeSet};

use super::chunk::{Chunk, ChunkHash, ChunkKind, chunks};
use super::pattern::Span;
use super::snapshot::{ForkHash, GraphFs};
use crate::code_weave::weave::Woven;

/// The fields of a piece, in the order of every array below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Symbol,
    Signature,
    Place,
    Body,
}
const FIELDS: usize = 4;

/// What a word counts for in each field, and how much a long field takes off it. A name is short by nature and a body
/// is not.
const WEIGHT: [f64; FIELDS] = [6.0, 3.0, 2.0, 1.0];
const LENGTH: [f64; FIELDS] = [0.3, 0.5, 0.3, 0.75];
const K1: f64 = 1.2;

/// Where a piece stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: String,
    pub span: Span,
    pub kind: ChunkKind,
    pub qualified: String,
    pub hash: ChunkHash,
    pub score: f64,
}

/// What one update read and what it left alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reindexed {
    pub files_read: usize,
    pub files_kept: usize,
    pub chunks_indexed: usize,
    pub chunks_kept: usize,
    pub chunks_dropped: usize,
}

struct Piece {
    kind: ChunkKind,
    /// How many places hold it.
    places: usize,
    lengths: [u32; FIELDS],
    words: BTreeSet<String>,
}

/// One place of a piece. Two types can hold the same method letter for letter: that is one piece with two names.
struct Place {
    hash: ChunkHash,
    span: Span,
    qualified: String,
    words: Vec<String>,
}

struct File {
    content: [u8; 32],
    places: Vec<Place>,
}

/// The index of one tree, taken from one to the next by [`CodeIndex::update`].
#[derive(Default)]
pub struct CodeIndex {
    fork: Option<ForkHash>,
    files: BTreeMap<String, File>,
    pieces: BTreeMap<ChunkHash, Piece>,
    /// For each word, the pieces that hold it and how often in each field. The place is a file's and is counted there.
    postings: BTreeMap<String, BTreeMap<ChunkHash, [u32; FIELDS]>>,
}

/// The words of a text: every name whole and by its parts, so `readRange`, `read_range` and "range" all meet.
pub fn words(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for name in text
        .split(|letter: char| !(letter.is_alphanumeric() || letter == '_'))
        .filter(|name| name.contains(char::is_alphanumeric))
    {
        let letters: Vec<char> = name.chars().collect();
        let mut parts: Vec<String> = vec![String::new()];
        for (at, letter) in letters.iter().enumerate() {
            let before = at.checked_sub(1).map(|at| letters[at]);
            let after = letters.get(at + 1);
            // A new part at `_`, at a capital after a small letter, and at the last capital of a run of them.
            let starts = letter.is_uppercase()
                && (before.is_some_and(|before| !before.is_uppercase())
                    || after.is_some_and(|after| after.is_lowercase()));
            if *letter == '_' || starts {
                parts.push(String::new());
            }
            if *letter != '_' {
                let last = parts.len() - 1;
                parts[last].extend(letter.to_lowercase());
            }
        }
        parts.retain(|part| !part.is_empty());
        if parts.len() > 1 {
            found.push(name.to_lowercase());
        }
        found.append(&mut parts);
    }
    found
}

impl CodeIndex {
    /// The tree the index stands at.
    pub fn fork_hash(&self) -> Option<ForkHash> {
        self.fork
    }

    /// Takes the index to the tree as `fs` shows it, its unsaved writes among it.
    pub fn update(&mut self, fs: &GraphFs<'_>) -> Woven<Reindexed> {
        let mut done = Reindexed::default();
        let paths = fs.paths();
        let mut read: BTreeMap<String, (File, Vec<Chunk>)> = BTreeMap::new();
        for path in &paths {
            let Some(content) = fs.content_hash(path) else {
                continue;
            };
            if self
                .files
                .get(*path)
                .is_some_and(|file| file.content == content)
            {
                done.files_kept += 1;
                continue;
            }
            done.files_read += 1;
            let found = fs
                .text(path)?
                .map(|text| chunks(path, &text))
                .unwrap_or_default();
            let of_path = words(path);
            let places = found.iter().map(|chunk| {
                let holder = chunk.qualified.strip_suffix(&chunk.name).unwrap_or("");
                Place {
                    hash: chunk.hash,
                    span: chunk.span,
                    qualified: chunk.qualified.clone(),
                    words: [of_path.clone(), words(holder)].concat(),
                }
            });
            read.insert(
                (*path).to_owned(),
                (
                    File {
                        content,
                        places: places.collect(),
                    },
                    found,
                ),
            );
        }
        // The new places first, then the old ones go: a piece that only moved is never dropped between the two.
        let gone: Vec<String> = self
            .files
            .keys()
            .filter(|path| !paths.contains(path.as_str()) || read.contains_key(*path))
            .cloned()
            .collect();
        let gone: Vec<File> = gone
            .iter()
            .filter_map(|path| self.files.remove(path))
            .collect();
        for (path, (file, found)) in read {
            for chunk in &found {
                if self.place(chunk) {
                    done.chunks_indexed += 1
                } else {
                    done.chunks_kept += 1
                }
            }
            self.files.insert(path, file);
        }
        for place in gone.iter().flat_map(|file| &file.places) {
            done.chunks_dropped += usize::from(self.unplace(&place.hash));
        }
        self.fork = Some(fs.dirty_hash());
        Ok(done)
    }

    /// One more place of a piece. True when the piece was not known and its words were read.
    fn place(&mut self, chunk: &Chunk) -> bool {
        if let Some(piece) = self.pieces.get_mut(&chunk.hash) {
            piece.places += 1;
            return false;
        }
        let mut lengths = [0; FIELDS];
        let mut held = BTreeSet::new();
        for (field, text) in [
            (Field::Symbol, &chunk.name),
            (Field::Signature, &chunk.signature),
            (Field::Body, &chunk.body),
        ] {
            for word in words(text) {
                lengths[field as usize] += 1;
                self.postings
                    .entry(word.clone())
                    .or_default()
                    .entry(chunk.hash)
                    .or_default()[field as usize] += 1;
                held.insert(word);
            }
        }
        self.pieces.insert(
            chunk.hash,
            Piece {
                kind: chunk.kind,
                places: 1,
                lengths,
                words: held,
            },
        );
        true
    }

    /// One place less. True when it was the last.
    fn unplace(&mut self, hash: &ChunkHash) -> bool {
        let Some(piece) = self.pieces.get_mut(hash) else {
            return false;
        };
        piece.places -= 1;
        if piece.places > 0 {
            return false;
        }
        for word in self
            .pieces
            .remove(hash)
            .into_iter()
            .flat_map(|piece| piece.words)
        {
            if let Some(held) = self.postings.get_mut(&word) {
                held.remove(hash);
                if held.is_empty() {
                    self.postings.remove(&word);
                }
            }
        }
        true
    }

    /// The pieces that speak most of the words of `query`, the best first, at most `most`.
    pub fn search(&self, query: &str, most: usize) -> Vec<Found> {
        let places: Vec<(&String, &Place)> = self
            .files
            .iter()
            .flat_map(|(path, file)| file.places.iter().map(move |place| (path, place)))
            .collect();
        let count = places.len() as f64;
        let mut total = [0f64; FIELDS];
        let length = |place: &Place| {
            let mut lengths = self
                .pieces
                .get(&place.hash)
                .map_or([0; FIELDS], |piece| piece.lengths);
            lengths[Field::Place as usize] = place.words.len() as u32;
            lengths
        };
        for (_, place) in &places {
            total
                .iter_mut()
                .zip(length(place))
                .for_each(|(total, length)| *total += f64::from(length));
        }
        let mut scores = vec![0f64; places.len()];
        for word in words(query).into_iter().collect::<BTreeSet<_>>() {
            let held = self.postings.get(&word);
            let times: Vec<(usize, f64)> = places
                .iter()
                .enumerate()
                .filter_map(|(number, (_, place))| {
                    let mut times = held
                        .and_then(|held| held.get(&place.hash))
                        .copied()
                        .unwrap_or_default();
                    times[Field::Place as usize] =
                        place.words.iter().filter(|said| **said == word).count() as u32;
                    let lengths = length(place);
                    let weighed: f64 = (0..FIELDS)
                        .filter(|field| times[*field] > 0)
                        .map(|field| {
                            let long = f64::from(lengths[field]) / (total[field] / count);
                            WEIGHT[field] * f64::from(times[field])
                                / (1.0 - LENGTH[field] + LENGTH[field] * long)
                        })
                        .sum();
                    (weighed > 0.0).then_some((number, weighed))
                })
                .collect();
            let rare = (1.0 + (count - times.len() as f64 + 0.5) / (times.len() as f64 + 0.5)).ln();
            for (number, weighed) in times {
                scores[number] += rare * weighed / (K1 + weighed);
            }
        }
        let mut found: Vec<Found> = places
            .iter()
            .zip(scores)
            .filter(|(_, score)| *score > 0.0)
            .filter_map(|((path, place), score)| {
                let kind = self.pieces.get(&place.hash)?.kind;
                Some(Found {
                    path: (*path).clone(),
                    span: place.span,
                    kind,
                    qualified: place.qualified.clone(),
                    hash: place.hash,
                    score,
                })
            })
            .collect();
        found.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| (&a.path, a.span).cmp(&(&b.path, b.span)))
        });
        found.truncate(most);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_weave_a_name_is_read_whole_and_by_its_parts() {
        assert_eq!(
            words("readRange(HTTPServer, MAX_LEN2)"),
            [
                "readrange",
                "read",
                "range",
                "httpserver",
                "http",
                "server",
                "max_len2",
                "max",
                "len2"
            ]
        );
        assert_eq!(words("_ __ -> ::"), Vec::<String>::new());
    }
}
