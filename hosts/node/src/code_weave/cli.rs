//! `code-weave`: a repository of a vault from the command line, in JSON. Every verb prints one JSON value.
//!
//! An ACT opens the vault's store as its one writer, so it is refused while a host serves the vault
//! (`store.writer_locked`). It names its actor and its intent, as every operation of the weave does, and no verb of
//! the Gate judges it: whoever holds the vault's keys folder runs it. A READ takes no write handle. It holds the
//! writer's lock of a closed vault; with `--read-only` it takes no lock and reads the moment on disk, also beside a host.
//! An act given `--read-only` is no call: it is refused, as every word that does not read, before anything is opened.
//!
//! The observer and the ledger of the overlap advice open no vault: they read a checkout and a file.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail, ensure};
use core_base::fingerprint::{Id, file_hash};
use core_base::hex;
use core_gate::host::Clock;
use core_rows::scope::Place;
use core_store::read_storage_id;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::git_object::{GitOid, MODE_EXEC, MODE_FILE, MODE_LINK};
use super::overlap_wake::observer::{Due, GitCheckout, LookError, Observer};
use super::overlap_wake::queue::{Batch, Ledger};
use super::read_stack::bm25::CodeIndex;
use super::read_stack::chunk::{ChunkKind, chunks};
use super::read_stack::graph::{CodeGraph, Node, Symbol};
use super::read_stack::pattern::{Span, ast_grep};
use super::read_stack::snapshot::{Difference, GraphFs, Grep, live_hash};
use super::read_stack::syntax::Language;
use super::roundtrip::{Exported, GitMapped, Landed};
use super::weave::{Act, ActorClass, CodeWeave, Frontier, FrontierId, Live, Provenance, text_of};
use crate::outside::SystemClock;
use crate::program::image::{open_reader, open_writer};

/// What a verb opens.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Opens {
    /// The vault, to write.
    Act,
    /// The vault, to read.
    Read,
    /// No vault.
    Nothing,
}

struct Verb {
    name: &'static str,
    opens: Opens,
    /// The words after the vault's two folders: `<needed>` ones, then `[optional]` ones, then a last `<several>...`.
    words: &'static str,
    /// Its own flags beside the ones of what it opens. One that ends in `=` takes a value.
    flags: &'static [&'static str],
}

const fn verb(
    name: &'static str,
    opens: Opens,
    words: &'static str,
    flags: &'static [&'static str],
) -> Verb {
    Verb {
        name,
        opens,
        words,
        flags,
    }
}

const VERBS: &[Verb] = &[
    verb("bring-in", Opens::Act, "<folder>", &[]),
    verb("write", Opens::Act, "<path>", &["--from=", "--mode="]),
    verb("rename", Opens::Act, "<from> <to>", &[]),
    verb("set-mode", Opens::Act, "<path> <mode>", &[]),
    verb("delete", Opens::Act, "<path>", &[]),
    verb("commit", Opens::Act, "<message>", &["--tested="]),
    verb("revert", Opens::Act, "<frontier>", &[]),
    verb("mark-tested", Opens::Act, "<frontier> <receipt>", &[]),
    verb(
        "export",
        Opens::Act,
        "<bare-repository>",
        &["--at=", "--ref=", "--tested"],
    ),
    verb(
        "import-push",
        Opens::Act,
        "<bare-repository> <commit>",
        &["--old="],
    ),
    verb("read", Opens::Read, "<path>", &["--at="]),
    verb("ls", Opens::Read, "", &["--at="]),
    verb("head", Opens::Read, "", &[]),
    verb("history", Opens::Read, "<path>", &["--at="]),
    verb("blame", Opens::Read, "<path>", &["--at="]),
    verb("meta", Opens::Read, "<path>", &[]),
    verb("provenance", Opens::Read, "<path>", &[]),
    verb("git-of", Opens::Read, "<frontier>", &[]),
    verb("frontier-of", Opens::Read, "<commit>", &[]),
    verb(
        "read-range",
        Opens::Read,
        "<path> <first-line> <last-line>",
        &["--at="],
    ),
    verb(
        "grep",
        Opens::Read,
        "<text>",
        &["--at=", "--any-case", "--whole-word", "--glob=", "--most="],
    ),
    verb("tree", Opens::Read, "[folder]", &["--at=", "--depth="]),
    verb(
        "diff",
        Opens::Read,
        "<older-frontier> <newer-frontier>",
        &[],
    ),
    verb("search", Opens::Read, "<words>", &["--at=", "--most="]),
    verb(
        "pattern",
        Opens::Read,
        "<pattern>",
        &["--at=", "--language="],
    ),
    verb("chunks", Opens::Read, "<path>", &["--at="]),
    verb("symbols", Opens::Read, "[path]", &["--at="]),
    verb("edges", Opens::Read, "", &["--at="]),
    verb(
        "impact",
        Opens::Read,
        "<path> <qualified-name>...",
        &["--at="],
    ),
    verb("observer", Opens::Nothing, "<checkout>", &[]),
    verb("ledger-received", Opens::Nothing, "<ledger-file>", &[]),
    verb("ledger-waiting", Opens::Nothing, "<ledger-file>", &[]),
];

/// The flags of every verb that opens a vault, and those of every act.
const OF_A_VAULT: &[&str] = &["--repository=", "--read-only"];
const OF_AN_ACT: &[&str] = &[
    "--place=",
    "--actor=",
    "--intent=",
    "--class=",
    "--model=",
    "--effort=",
    "--session=",
];

impl Verb {
    fn takes(&self) -> impl Iterator<Item = &'static str> {
        let of_a_vault = if self.opens == Opens::Nothing {
            &[][..]
        } else {
            OF_A_VAULT
        };
        let of_an_act = if self.opens == Opens::Act {
            OF_AN_ACT
        } else {
            &[][..]
        };
        self.flags
            .iter()
            .chain(of_a_vault)
            .chain(of_an_act)
            .copied()
    }

    fn usage(&self) -> String {
        let vault = if self.opens == Opens::Nothing {
            ""
        } else {
            " <data> <keys>"
        };
        let own: String = self
            .flags
            .iter()
            .map(|flag| match flag.strip_suffix('=') {
                Some(flag) => format!(" [{flag} <{}>]", &flag[2..]),
                None => format!(" [{flag}]"),
            })
            .collect();
        let rest = match self.opens {
            Opens::Act => {
                " --repository <id> --place <json> --actor <name> --intent <why> [--class human|agent|outside] [--model <m>] [--effort <e>] [--session <s>]"
            }
            Opens::Read => " --repository <id> [--read-only]",
            Opens::Nothing => "",
        };
        format!(
            "usage: code-weave {}{vault} {}{own}{rest}",
            self.name, self.words
        )
        .replace("  ", " ")
    }
}

/// Runs one verb: 0 when it was done, 1 when the vault, Git or this machine refused it, 2 when the words do not read
/// (then nothing was opened).
#[must_use]
pub fn command(words: &[&str]) -> ExitCode {
    let asked = match Asked::read(words) {
        Ok(asked) => asked,
        Err(why) => {
            eprintln!("code-weave: {why}");
            return ExitCode::from(2);
        }
    };
    match asked.done().and_then(Answer::say) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("code-weave: {why:#}");
            ExitCode::from(1)
        }
    }
}

/// What a verb answers, and the page of a ledger that is let go once it is printed, and no sooner.
struct Answer(Value, Option<(Ledger, Batch)>);

impl Answer {
    fn say(self) -> Result<()> {
        let mut out = std::io::stdout().lock();
        writeln!(out, "{}", self.0)?;
        out.flush()?;
        if let Some((mut ledger, batch)) = self.1 {
            ledger.confirm_printed(&batch)?;
        }
        Ok(())
    }
}

/// The words of one call, read before anything is opened.
struct Asked<'a> {
    verb: &'static Verb,
    /// The vault's folders: its data and its keys.
    vault: Option<(&'a Path, &'a Path)>,
    words: Vec<&'a str>,
    flags: BTreeMap<&'static str, &'a str>,
    repository: Option<Id>,
    /// Where an act puts its rows, and who acts.
    act: Option<(Place, Provenance)>,
}

fn read_as<T: DeserializeOwned>(word: &str, what: &str) -> Result<T> {
    serde_json::from_value(word.into()).map_err(|_| anyhow!("no id of {what}: {word}"))
}

fn number(word: &str) -> Result<usize> {
    word.parse().map_err(|_| anyhow!("no number: {word}"))
}

fn mode_of(word: &str) -> Result<u32> {
    let mode = u32::from_str_radix(word, 8)
        .ok()
        .filter(|mode| [MODE_FILE, MODE_EXEC, MODE_LINK].contains(mode));
    mode.with_context(|| format!("no mode: {word} (100644, 100755 or 120000)"))
}

fn languages_of(word: Option<&str>) -> Result<Vec<Language>> {
    Ok(match word {
        None => vec![Language::Rust, Language::Script],
        Some("rust") => vec![Language::Rust],
        Some("script") => vec![Language::Script],
        Some(other) => bail!("no language read here: {other} (rust or script)"),
    })
}

fn commit_of(word: &str) -> Result<GitOid> {
    GitOid::parse(word).with_context(|| format!("no commit of Git: {word}"))
}

/// Whether a word reads as what its name in [`VERBS`] says it is: the name of a word, or of a flag without its dashes.
fn reads_as(name: &str, word: &str) -> Result<()> {
    match name {
        "frontier" | "older-frontier" | "newer-frontier" | "at" => {
            read_as::<FrontierId>(word, "a frontier").map(drop)
        }
        "receipt" | "tested" => read_as::<Id>(word, "a test receipt").map(drop),
        "commit" | "old" => commit_of(word).map(drop),
        "mode" => mode_of(word).map(drop),
        "first-line" | "last-line" | "most" | "depth" => number(word).map(drop),
        "language" => languages_of(Some(word)).map(drop),
        _ => Ok(()),
    }
}

impl<'a> Asked<'a> {
    fn read(said: &[&'a str]) -> Result<Asked<'a>> {
        let all = || {
            VERBS
                .iter()
                .map(|verb| verb.name)
                .collect::<Vec<_>>()
                .join("|")
        };
        let (name, rest) = said
            .split_first()
            .with_context(|| format!("expected a verb: {}", all()))?;
        let verb = VERBS
            .iter()
            .find(|verb| verb.name == *name)
            .with_context(|| format!("no such verb: {name}; the verbs: {}", all()))?;
        Asked::of(verb, rest).map_err(|why| anyhow!("{why}\n{}", verb.usage()))
    }

    fn of(verb: &'static Verb, rest: &[&'a str]) -> Result<Asked<'a>> {
        let (mut words, mut flags, mut plain) = (Vec::new(), BTreeMap::new(), false);
        let mut rest = rest.iter().copied();
        while let Some(word) = rest.next() {
            // After `--` a word is a word: a text to look for may start with two dashes.
            if plain || !word.starts_with("--") {
                words.push(word);
                continue;
            }
            if word == "--" {
                plain = true;
                continue;
            }
            let (flag, valued) = verb
                .takes()
                .find_map(|flag| match flag.strip_suffix('=') {
                    Some(flag) => (flag == word).then_some((flag, true)),
                    None => (flag == word).then_some((flag, false)),
                })
                .with_context(|| format!("{} takes no {word}", verb.name))?;
            // A flag is never the value of another: `--actor --read-only` leaves the actor out, and is no write.
            let value = if valued {
                rest.next()
                    .filter(|value| !value.starts_with("--"))
                    .with_context(|| format!("{flag} takes a value"))?
            } else {
                ""
            };
            if valued {
                reads_as(&flag[2..], value)?;
            }
            ensure!(flags.insert(flag, value).is_none(), "{flag} is given twice");
        }
        let vault = if verb.opens == Opens::Nothing {
            None
        } else {
            ensure!(
                words.len() >= 2,
                "the vault's data and keys folders are missing"
            );
            let keys = words.remove(1);
            Some((Path::new(words.remove(0)), Path::new(keys)))
        };
        let needed = verb
            .words
            .split(' ')
            .filter(|word| word.starts_with('<'))
            .count();
        let most = if verb.words.ends_with("...") {
            usize::MAX
        } else {
            verb.words
                .split(' ')
                .filter(|word| !word.is_empty())
                .count()
        };
        ensure!(
            (needed..=most).contains(&words.len()),
            "{} takes other words",
            verb.name
        );
        for (name, word) in verb.words.split(' ').zip(&words) {
            reads_as(name.trim_matches(['<', '>', '[', ']', '.']), word)?;
        }
        ensure!(
            verb.opens != Opens::Act || !flags.contains_key("--read-only"),
            "{} writes, and --read-only opens the repository for reading alone",
            verb.name
        );
        let must = |flag: &str| {
            flags
                .get(flag)
                .copied()
                .with_context(|| format!("{} needs {flag}", verb.name))
        };
        let repository = vault
            .is_some()
            .then(|| read_as(must("--repository")?, "a repository"))
            .transpose()?;
        let act = if verb.opens == Opens::Act {
            let class = match flags.get("--class").copied().unwrap_or("human") {
                "human" => ActorClass::Human,
                "agent" => ActorClass::Agent,
                "outside" => ActorClass::Outside,
                other => bail!("no class of an actor: {other}"),
            };
            let own = |flag: &str| flags.get(flag).map(|said| (*said).to_owned());
            let place =
                serde_json::from_str(must("--place")?).context("the place does not read")?;
            let by = Provenance {
                actor: must("--actor")?.to_owned(),
                class,
                model: own("--model"),
                effort: own("--effort"),
                intent: must("--intent")?.to_owned(),
                // An agent says its session itself: left out, it is missing.
                session_id: own("--session").unwrap_or_else(|| {
                    if class == ActorClass::Agent {
                        String::new()
                    } else {
                        "command line".to_owned()
                    }
                }),
            };
            by.check()?;
            Some((place, by))
        } else {
            None
        };
        Ok(Asked {
            verb,
            vault,
            words,
            flags,
            repository,
            act,
        })
    }

    fn flag(&self, name: &str) -> Option<&'a str> {
        self.flags.get(name).copied()
    }

    fn most(&self, otherwise: usize) -> Result<usize> {
        self.flag("--most").map_or(Ok(otherwise), number)
    }

    fn done(&self) -> Result<Answer> {
        let (Some((data, keys)), Some(repository)) = (self.vault, self.repository) else {
            return self.advice();
        };
        let Some((place, by)) = &self.act else {
            // The lock of a closed vault is held until the answer is made: no host sweeps what is being read.
            let (store, _lock) = open_reader(data, keys, self.flags.contains_key("--read-only"))?;
            let machine =
                read_storage_id(&store.snapshot()).context("the store names no machine")?;
            // Only an act's rows stand at a place.
            let weave = CodeWeave::open_read_only(
                store,
                Place::whole_world(repository),
                machine,
                repository,
            )?;
            return Ok(Answer(self.seen(&weave)?, None));
        };
        let (store, write) = open_writer(data, keys)?;
        let machine = read_storage_id(&store.snapshot()).context("the store names no machine")?;
        Ok(Answer(
            self.acted(
                &mut CodeWeave::open(store, write, *place, machine, repository)?,
                by,
            )?,
            None,
        ))
    }

    fn acted(&self, weave: &mut CodeWeave, by: &Provenance) -> Result<Value> {
        let act = &Act {
            by: by.clone(),
            at: SystemClock.now().recording,
        };
        let words = &self.words;
        Ok(match self.verb.name {
            "bring-in" => {
                let mut files = Vec::new();
                files_under(Path::new(words[0]), "", &mut files)?;
                weave.bring_in(
                    files
                        .iter()
                        .map(|(path, mode, bytes)| (path.as_str(), *mode, bytes.as_slice())),
                    act,
                )?;
                json!({"brought_in": files.len(), "tree": hex::encode(&live_hash(weave)?.0)})
            }
            "write" => {
                let bytes = match self.flag("--from") {
                    Some(file) => fs::read(file).with_context(|| format!("cannot read {file}"))?,
                    None => {
                        let mut bytes = Vec::new();
                        std::io::stdin().read_to_end(&mut bytes)?;
                        bytes
                    }
                };
                let stands = weave
                    .live()
                    .get(words[0])
                    .map(|(Live::Document { mode, .. } | Live::Bytes { mode, .. })| *mode);
                let mode = self
                    .flag("--mode")
                    .map(mode_of)
                    .transpose()?
                    .or(stands)
                    .unwrap_or(MODE_FILE);
                weave.write_file(words[0], mode, &bytes, act)?;
                stands_at(weave, words[0])?
            }
            "rename" => {
                weave.rename(words[0], words[1], act)?;
                stands_at(weave, words[1])?
            }
            "set-mode" => {
                weave.set_mode(words[0], mode_of(words[1])?, act)?;
                stands_at(weave, words[0])?
            }
            "delete" => {
                weave.delete(words[0], act)?;
                json!({"deleted": words[0]})
            }
            "commit" => {
                let tested = self
                    .flag("--tested")
                    .map(|receipt| read_as(receipt, "a test receipt"))
                    .transpose()?;
                let id = weave.commit(words[0], tested, act)?;
                frontier_said(weave, &weave.frontier(id)?)
            }
            "revert" => {
                let id = weave.revert(read_as(words[0], "a frontier")?, act)?;
                frontier_said(weave, &weave.frontier(id)?)
            }
            "mark-tested" => {
                let id = read_as(words[0], "a frontier")?;
                weave.mark_tested(id, read_as(words[1], "a test receipt")?, act)?;
                frontier_said(weave, &weave.frontier(id)?)
            }
            "export" => {
                let (bare, name) = (
                    Path::new(words[0]),
                    self.flag("--ref").unwrap_or("refs/heads/main"),
                );
                let at = self.at(weave)?;
                let tested = self.flags.contains_key("--tested");
                let Exported {
                    commit,
                    tree,
                    objects_written,
                } = if tested {
                    weave.export_tested(at, bare, name, act)?
                } else {
                    weave.export(at, bare, name, act)?
                };
                json!({"frontier": at, "ref": name, "commit": commit.to_string(), "tree": tree.to_string(), "objects_written": objects_written})
            }
            "import-push" => {
                // What the head stands at is where a push starts; `--old` is the commit a door saw the push start from.
                let stands = weave
                    .head()
                    .and_then(|head| weave.git_of(head))
                    .map(|mapped| mapped.commit);
                let old = self.flag("--old").map(commit_of).transpose()?.or(stands);
                landed_said(&weave.import_push(
                    Path::new(words[0]),
                    old,
                    commit_of(words[1])?,
                    act,
                )?)
            }
            other => unreachable!("{other} is no act"),
        })
    }

    fn at(&self, weave: &CodeWeave) -> Result<FrontierId> {
        match self.flag("--at") {
            Some(said) => read_as(said, "a frontier"),
            None => weave
                .head()
                .context("nothing is committed in this repository"),
        }
    }

    fn seen(&self, weave: &CodeWeave) -> Result<Value> {
        let words = &self.words;
        let pinned =
            || -> Result<GraphFs<'_>> { Ok(GraphFs::of_frontier(weave, self.at(weave)?)?) };
        let file = |path: &str| {
            weave
                .file_at(path)
                .with_context(|| format!("no document stands at {path:?}"))
        };
        Ok(match self.verb.name {
            // Without `--at`, the tree as it stands, what is not committed among it.
            "read" => match self.flag("--at") {
                None => {
                    let mut said = stands_at(weave, words[0])?;
                    let bytes = match &weave.live()[words[0]] {
                        Live::Bytes { hash, .. } => weave.blob(hash)?,
                        Live::Document { file, .. } => weave
                            .read(*file, None)
                            .context("a document does not read")?
                            .text
                            .into_bytes(),
                    };
                    said.as_object_mut()
                        .expect("an object")
                        .extend(content(&bytes));
                    said
                }
                Some(_) => {
                    let bytes = pinned()?.read_file(words[0])?;
                    let mut said = content(&bytes);
                    said.insert("path".into(), words[0].into());
                    said.insert("hash".into(), hex::encode(&file_hash(&bytes)).into());
                    said.into()
                }
            },
            "ls" => match self.flag("--at") {
                None => weave
                    .live()
                    .keys()
                    .map(|path| stands_at(weave, path))
                    .collect::<Result<Value>>()?,
                Some(_) => entries_said(&weave.frontier(self.at(weave)?)?),
            },
            "head" => match weave.head() {
                Some(head) => frontier_said(weave, &weave.frontier(head)?),
                None => Value::Null,
            },
            "history" => {
                let past = weave.history(self.at(weave)?, words[0])?;
                past.iter().map(|(path, frontier)| json!({"path": path, "frontier": frontier.id, "message": frontier.message, "by": frontier.by, "at": frontier.at})).collect()
            }
            "blame" => {
                let (file, version) = match self.flag("--at") {
                    None => (file(words[0])?, None),
                    Some(_) => match weave.frontier(self.at(weave)?)?.entries.remove(words[0]) {
                        Some(super::weave::Entry::Document { file, version, .. }) => {
                            (file, Some(version))
                        }
                        _ => bail!("no document stands at {:?} there", words[0]),
                    },
                };
                let text: Vec<char> = weave
                    .read(file, version.as_ref())
                    .context("a document does not read")?
                    .text
                    .chars()
                    .collect();
                let runs = weave.blame(file, version.as_ref())?;
                let line =
                    |at: usize| 1 + text[..at].iter().filter(|letter| **letter == '\n').count();
                runs.iter().map(|run| json!({
                    "from": run.from, "to": run.to, "lines": [line(run.from), line(run.to.max(run.from + 1) - 1)],
                    "text": text[run.from..run.to].iter().collect::<String>(),
                    "op": run.op.op, "by": run.op.by, "at": run.op.at,
                })).collect()
            }
            "meta" => {
                let id = file(words[0])?;
                let ops = weave.meta_ops(id)?;
                json!({"stands": stands_at(weave, words[0])?, "operations": ops})
            }
            "provenance" => serde_json::to_value(weave.provenance(file(words[0])?)?)?,
            "git-of" => mapped_said(weave.git_of(read_as(words[0], "a frontier")?)),
            "frontier-of" => mapped_said(
                weave
                    .frontier_of(commit_of(words[0])?)
                    .and_then(|id| weave.git_of(id)),
            ),
            "read-range" => {
                let read = pinned()?.read_range(words[0], number(words[1])?, number(words[2])?)?;
                json!({"path": words[0], "from": read.from, "to": read.to, "total": read.total, "text": read.text})
            }
            "grep" => {
                let found = pinned()?.grep(&Grep {
                    text: words[0].to_owned(),
                    any_case: self.flags.contains_key("--any-case"),
                    whole_word: self.flags.contains_key("--whole-word"),
                    glob: self.flag("--glob").map(str::to_owned),
                    most: self.most(0)?,
                })?;
                let hits: Value = found.hits.iter().map(|hit| {
                    json!({"path": hit.path, "line": hit.line, "column": hit.column, "text": hit.text})
                }).collect();
                json!({"hits": hits, "cut": found.cut})
            }
            "tree" => {
                let fs = pinned()?;
                let depth = self.flag("--depth").map_or(Ok(usize::MAX), number)?;
                let named = fs.tree(words.first().copied().unwrap_or(""), depth)?;
                let named: Value = named
                    .iter()
                    .map(|one| json!({"path": one.name, "folder": one.folder}))
                    .collect();
                json!({"frontier": fs.frontier(), "tree": hex::encode(&fs.fork_hash().0), "entries": named})
            }
            "diff" => {
                let (older, newer) = (
                    read_as(words[0], "a frontier")?,
                    read_as(words[1], "a frontier")?,
                );
                let found = GraphFs::of_frontier(weave, older)?
                    .diff_snapshots(&GraphFs::of_frontier(weave, newer)?)?;
                found
                    .iter()
                    .map(|(path, change)| difference_said(path, change))
                    .collect()
            }
            "search" => {
                let mut index = CodeIndex::default();
                index.update(&pinned()?)?;
                let found = index.search(words[0], self.most(20)?);
                found.iter().map(|one| json!({
                    "path": one.path, "span": span_said(one.span), "kind": chunk_kind(one.kind), "qualified": one.qualified,
                    "chunk": hex::encode(&one.hash.0), "score": one.score,
                })).collect()
            }
            "pattern" => {
                let languages = languages_of(self.flag("--language"))?;
                let fs = pinned()?;
                let mut found = Vec::new();
                for language in languages {
                    found.extend(ast_grep(&fs, words[0], language)?);
                }
                found.iter().map(|(path, one)| {
                    let captures: BTreeMap<&String, Value> = one.captures.iter().map(|(name, held)| {
                        let span = held.span.map(span_said);
                        (name, json!({"text": held.text, "span": span}))
                    }).collect();
                    json!({"path": path, "span": span_said(one.span), "text": one.text, "captures": captures})
                }).collect()
            }
            "chunks" => {
                let text = pinned()?
                    .text(words[0])?
                    .with_context(|| format!("{:?} is no text", words[0]))?;
                chunks(words[0], &text).iter().map(|one| json!({
                    "chunk": hex::encode(&one.hash.0), "kind": chunk_kind(one.kind), "name": one.name, "qualified": one.qualified,
                    "signature": one.signature, "span": span_said(one.span), "body": one.body,
                })).collect()
            }
            "symbols" => {
                let graph = CodeGraph::of_frontier(weave, self.at(weave)?)?;
                graph
                    .symbols()
                    .filter(|symbol| words.first().is_none_or(|path| symbol.path == *path))
                    .map(symbol_said)
                    .collect()
            }
            "edges" => {
                let graph = CodeGraph::of_frontier(weave, self.at(weave)?)?;
                graph.edges().iter().map(|edge| json!({
                    "from": node_said(&graph, &edge.from), "to": node_said(&graph, &edge.to), "kind": format!("{:?}", edge.kind), "among": edge.among,
                })).collect()
            }
            "impact" => {
                let graph = CodeGraph::of_frontier(weave, self.at(weave)?)?;
                let mut changed = Vec::new();
                for name in &words[1..] {
                    changed.push(
                        graph
                            .named(words[0], name)
                            .with_context(|| format!("no one symbol {name:?} in {:?}", words[0]))?
                            .id,
                    );
                }
                let reached = graph.impact(&changed);
                let chains = |chains: &[Vec<Node>]| {
                    chains
                        .iter()
                        .map(|chain| {
                            chain
                                .iter()
                                .map(|node| node_said(&graph, node))
                                .collect::<Value>()
                        })
                        .collect::<Value>()
                };
                json!({
                    "symbols": reached.symbols.iter().filter_map(|id| graph.symbol(*id)).map(symbol_said).collect::<Value>(),
                    "files": reached.files, "calls": chains(&reached.calls), "imports": chains(&reached.imports),
                    "ranked": reached.ranked.iter().map(|(node, rank)| json!({"node": node_said(&graph, node), "rank": rank})).collect::<Value>(),
                })
            }
            other => unreachable!("{other} is no read"),
        })
    }

    fn advice(&self) -> Result<Answer> {
        let at = Path::new(self.words[0]);
        if self.verb.name == "observer" {
            ensure!(at.is_dir(), "no such checkout: {}", at.display());
            // One look of a process that saw nothing before: it is always news.
            let seen = Observer::default()
                .look(&mut GitCheckout(at.to_owned()), Due { gap: true })
                .map_err(|why| match why {
                    LookError::Moved => anyhow!("the checkout moved under every read of it"),
                    LookError::Io(error) => error.into(),
                })?;
            // Lines of the head's text, from 0, the end out.
            let said = seen.map(|seen| {
                let state = &seen.state;
                json!({"head": state.head, "ref": state.ref_name, "files": seen.files})
            });
            return Ok(Answer(said.unwrap_or_default(), None));
        }
        ensure!(at.is_file(), "no such ledger: {}", at.display());
        let mut ledger = Ledger::open(at)?;
        if self.verb.name == "ledger-waiting" {
            return Ok(Answer(batch_said(&ledger.waiting()), None));
        }
        // This process is the nudge that comes out at its reader.
        ledger.nudge(|| Ok::<(), std::io::Error>(()))?;
        Ok(match ledger.received() {
            Some(batch) => Answer(batch_said(&batch), Some((ledger, batch))),
            None => Answer(Value::Null, None),
        })
    }
}

/// Every file under a folder with its Git mode, in the order of the paths: a repository's own `.git` is no part of
/// its tree, and a link is its target, never what it leads to.
fn files_under(folder: &Path, under: &str, found: &mut Vec<(String, u32, Vec<u8>)>) -> Result<()> {
    let mut entries = fs::read_dir(folder)
        .with_context(|| format!("cannot read {}", folder.display()))?
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry
            .file_name()
            .into_string()
            .map_err(|name| anyhow!("a path that is not UTF-8: {}", name.display()))?;
        if name == ".git" {
            continue;
        }
        let (at, path): (PathBuf, String) = (entry.path(), format!("{under}{name}"));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            files_under(&at, &format!("{path}/"), found)?;
        } else if kind.is_symlink() {
            found.push((
                path,
                MODE_LINK,
                fs::read_link(&at)?.into_os_string().into_vec(),
            ));
        } else if kind.is_file() {
            let mode = if entry.metadata()?.permissions().mode() & 0o100 != 0 {
                MODE_EXEC
            } else {
                MODE_FILE
            };
            found.push((
                path,
                mode,
                fs::read(&at).with_context(|| format!("cannot read {}", at.display()))?,
            ));
        } else {
            bail!("no file a tree holds: {}", at.display());
        }
    }
    Ok(())
}

fn mode_said(mode: u32) -> String {
    format!("{mode:06o}")
}

/// What stands at a path of the tree as it stands.
fn stands_at(weave: &CodeWeave, path: &str) -> Result<Value> {
    Ok(
        match weave
            .live()
            .get(path)
            .with_context(|| format!("no file stands at {path:?}"))?
        {
            Live::Bytes {
                hash, len, mode, ..
            } => {
                json!({"path": path, "mode": mode_said(*mode), "hash": hex::encode(hash), "len": len})
            }
            Live::Document { file, mode } => {
                let read = weave
                    .read(*file, None)
                    .context("a document does not read")?;
                json!({
                    "path": path, "mode": mode_said(*mode), "hash": hex::encode(&file_hash(read.text.as_bytes())), "len": read.text.len(),
                    "document": file, "version": read.version,
                })
            }
        },
    )
}

/// A file's bytes: as text where they are text, else in hex.
fn content(bytes: &[u8]) -> serde_json::Map<String, Value> {
    let (name, said) = match text_of(MODE_FILE, bytes) {
        Some(text) => ("text", text.to_owned()),
        None => ("bytes", hex::encode(bytes)),
    };
    serde_json::Map::from_iter([(name.to_owned(), said.into())])
}

fn entries_said(frontier: &Frontier) -> Value {
    frontier.entries.iter().map(|(path, entry)| json!({
        "path": path, "mode": mode_said(entry.mode()), "hash": hex::encode(&entry.hash()), "document": entry.file(),
    })).collect()
}

fn frontier_said(weave: &CodeWeave, frontier: &Frontier) -> Value {
    json!({
        "frontier": frontier.id, "kind": frontier.kind, "parents": frontier.parents, "message": frontier.message,
        "files": frontier.entries.len(), "by": frontier.by, "at": frontier.at, "tested": weave.tested(frontier.id),
    })
}

fn mapped_said(mapped: Option<GitMapped>) -> Value {
    mapped.map_or(Value::Null, |mapped| json!({"frontier": mapped.frontier, "commit": mapped.commit.to_string(), "tree": mapped.tree.to_string()}))
}

fn landed_said(landed: &Landed) -> Value {
    json!({
        "frontiers": landed.frontiers, "opened": landed.opened, "edited": landed.edited, "deleted": landed.deleted, "bytes": landed.bytes,
        "renamed": landed.renamed.iter().map(|(file, from, to)| json!({"document": file, "from": from, "to": to})).collect::<Value>(),
    })
}

fn difference_said(path: &str, change: &Difference) -> Value {
    match change {
        Difference::Added => json!({"path": path, "change": "added"}),
        Difference::Removed => json!({"path": path, "change": "removed"}),
        Difference::Changed {
            moved_from,
            mode,
            hunks,
        } => json!({
            "path": path, "change": "changed", "moved_from": moved_from, "mode": mode.map(|(old, new)| [mode_said(old), mode_said(new)]),
            "hunks": hunks.as_ref().map(|hunks| hunks.iter().map(|hunk| json!({"base": hunk.base, "new": hunk.new})).collect::<Value>()),
        }),
    }
}

fn span_said(span: Span) -> Value {
    json!({"from": span.from, "to": span.to, "lines": [span.first_line, span.last_line]})
}

fn chunk_kind(kind: ChunkKind) -> Value {
    match kind {
        ChunkKind::Item(kind) => json!(kind),
        ChunkKind::Between => "Between".into(),
        ChunkKind::File => "File".into(),
    }
}

fn symbol_said(symbol: &Symbol) -> Value {
    json!({
        "symbol": symbol.id, "path": symbol.path, "kind": symbol.kind, "name": symbol.name, "qualified": symbol.qualified,
        "owner": symbol.owner, "lines": symbol.lines,
    })
}

fn node_said(graph: &CodeGraph, node: &Node) -> Value {
    match node {
        Node::File(path) => json!({"path": path}),
        Node::Symbol(id) => graph.symbol(*id).map_or_else(
            || json!({"symbol": id}),
            |symbol| json!({"symbol": id, "path": symbol.path, "qualified": symbol.qualified}),
        ),
    }
}

/// What waits for a reader: the page as it is shown to them, how many of `signals` it shows, and all of them.
fn batch_said(batch: &Batch) -> Value {
    json!({"text": batch.text(), "shown": batch.shown().len(), "signals": batch.signals})
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn code_weave_the_words_of_a_call_are_read_whole_before_anything_is_opened() {
        let repository = Id::of(
            core_base::fingerprint::Purpose::new("code.weave.test"),
            &[b"repository"],
        );
        let id = repository.to_hex();
        let read = |words: &str| {
            Asked::read(&words.replace("ID", &id).split(' ').collect::<Vec<_>>())
                .map(|_| ())
                .map_err(|why| why.to_string().lines().next().unwrap().to_owned())
        };
        for good in [
            "head d k --repository ID",
            "tree d k --repository ID --read-only",
            "tree d k src --depth 1 --repository ID",
            "grep d k --repository ID -- --flag",
            "impact d k a.rs one two --repository ID",
            "observer checkout",
            "ledger-waiting file",
        ] {
            assert_eq!(read(good), Ok(()), "{good}");
        }
        for (bad, why) in [
            ("head d k", "head needs --repository"),
            (
                "head d --repository ID",
                "the vault's data and keys folders are missing",
            ),
            ("head d k --repository 01", "no id of a repository: 01"),
            ("read d k --repository ID", "read takes other words"),
            ("head d k --repository ID --at ID", "head takes no --at"),
            (
                "head d k --repository ID --repository ID",
                "--repository is given twice",
            ),
            ("grep d k x --repository ID --most", "--most takes a value"),
            (
                "grep d k x --repository ID --glob --read-only",
                "--glob takes a value",
            ),
            ("grep d k x --repository ID --most few", "no number: few"),
            ("read-range d k a 1 -2 --repository ID", "no number: -2"),
            ("tree d k --repository ID --depth 1x", "no number: 1x"),
            (
                "read d k a --repository ID --at 01",
                "no id of a frontier: 01",
            ),
            ("diff d k ID zz --repository ID", "no id of a frontier: zz"),
            ("git-of d k zz --repository ID", "no id of a frontier: zz"),
            ("frontier-of d k zz --repository ID", "no commit of Git: zz"),
            (
                "pattern d k x --repository ID --language cobol",
                "no language read here: cobol (rust or script)",
            ),
            (
                "delete d k a --repository ID --place {}",
                "the place does not read",
            ),
            ("observer", "observer takes other words"),
        ] {
            assert_eq!(read(bad), Err(why.to_owned()), "{bad}");
        }

        let place = serde_json::to_string(&Place::whole_world(repository)).unwrap();
        let act = |words: &str| read(&format!("{words} --repository ID --place {place}"));
        let (who, agent) = (
            "--actor ada --intent why",
            "--actor ada --intent why --class agent",
        );
        for good in [
            format!("set-mode d k a 100755 {who}"),
            format!("delete d k a {who} --class outside"),
            format!("import-push d k bare {} {who}", "ab".repeat(20)),
            format!("delete d k a {agent} --model m --effort high --session s"),
            format!("commit d k words {who} --tested ID"),
        ] {
            assert_eq!(act(&good), Ok(()), "{good}");
        }
        let (names, agents) = (
            "an operation names its actor and its intent",
            "an agent's operation names its model, its effort and its session",
        );
        for (bad, why) in [
            (
                format!("set-mode d k a 999 {who}"),
                "no mode: 999 (100644, 100755 or 120000)",
            ),
            (
                format!("set-mode d k a 100666 {who}"),
                "no mode: 100666 (100644, 100755 or 120000)",
            ),
            (
                format!("write d k a {who} --mode x"),
                "no mode: x (100644, 100755 or 120000)",
            ),
            (
                format!("commit d k words {who} --tested green"),
                "no id of a test receipt: green",
            ),
            (format!("revert d k 01 {who}"), "no id of a frontier: 01"),
            (
                format!("mark-tested d k ID green {who}"),
                "no id of a test receipt: green",
            ),
            (
                format!("export d k bare {who} --at 01"),
                "no id of a frontier: 01",
            ),
            (
                format!("import-push d k bare HEAD {who}"),
                "no commit of Git: HEAD",
            ),
            (
                format!("import-push d k bare {} {who} --old 01", "ab".repeat(20)),
                "no commit of Git: 01",
            ),
            (
                "delete d k a --intent why --actor --read-only".to_owned(),
                "--actor takes a value",
            ),
            (
                "delete d k a --actor ada --intent --read-only".to_owned(),
                "--intent takes a value",
            ),
            (
                format!("delete d k a {who} --session --read-only"),
                "--session takes a value",
            ),
            (
                format!("delete d k a {who} --read-only"),
                "delete writes, and --read-only opens the repository for reading alone",
            ),
            (
                "delete d k a --actor ada".to_owned(),
                "delete needs --intent",
            ),
            ("delete d k a --intent why --actor ".to_owned(), names),
            (format!("delete d k a {agent}"), agents),
            (
                format!("delete d k a {agent} --model m --effort high"),
                agents,
            ),
            (
                format!("delete d k a {agent} --model m --session s"),
                agents,
            ),
            (
                format!("delete d k a {agent} --effort high --session s"),
                agents,
            ),
        ] {
            assert_eq!(act(&bad), Err(why.to_owned()), "{bad}");
        }
        assert!(
            read("nothing")
                .unwrap_err()
                .starts_with("no such verb: nothing")
        );
    }
}
