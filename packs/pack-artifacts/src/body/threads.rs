//! Threads of review on a unit of a version, their comments, and the carry of a thread to another version.
//!
//! A thread and its comments are rows keyed under the artifact they stand on and written from it: they are read by
//! the artifact's readers and go with it. The kind's filler alone says where a locator stands at another version;
//! this pack moves nothing by a guess.

use super::{Act, done, refuse, under};
use crate::forms::*;
use crate::reattach_rules::{ReattachAsked, check_reattach, take_offers};
use crate::restored_anchor::{PriorAnchor, RestoreRefused, RestoredAnchor, Standing, ThreadAnchor, anchor_after_restore, restore_carries_threads};
use crate::thread_text::{BriefingHead, check_comment_text, thread_briefing, thread_transcript};
use crate::version_numbering::check_named_version;
use crate::{keys, kinds, port, purposes, receipts, tables, words};
use super::{file_key, file_of, version_key};
use crate::verbs;
use core_pack_api::{Answer, Audience};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey};
use serde::{Deserialize, Serialize};

/// The body of an `artifacts.thread` row, at `<artifact key>/t/<thread id>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadRow {
    /// The version the thread stands on (attached) or was detached at.
    pub version: u64,
    pub anchor: Anchor,
    /// The locator, and the version at which it names its unit (the thread's version while it is attached).
    pub locator: Vec<u8>,
    pub locator_version: u64,
    pub status: ThreadStatus,
    pub task: Option<Id>,
    pub detached_text: Option<String>,
    pub offers: Vec<Vec<u8>>,
    /// The address the thread held before each carry, kept at the version it was carried to (one per version): a
    /// restore of an earlier version finds the exact address it held there.
    pub priors: Vec<Prior>,
}

/// The address a thread held at `from_version`, kept when it was carried onto version `at`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prior {
    pub at: u64,
    pub from_version: u64,
    pub locator: Vec<u8>,
}

impl ThreadRow {
    /// The thread stands at `to`, attached at `locator`; the address it leaves is kept as its prior anchor there.
    pub(crate) fn attached_at(self, to: u64, locator: Vec<u8>, keeps_prior: bool) -> ThreadRow {
        let mut priors: Vec<Prior> = self.priors.into_iter().filter(|prior| prior.at != to).collect();
        if keeps_prior && self.locator_version != to {
            priors.push(Prior { at: to, from_version: self.locator_version, locator: self.locator });
        }
        ThreadRow { version: to, anchor: Anchor::Attached, locator, locator_version: to, detached_text: None, offers: Vec::new(), priors, status: self.status, task: self.task }
    }
}

/// The body of an `artifacts.comment` row, at `<artifact key>/t/<thread id>/c/<moment, 8 bytes big-endian><comment id>`:
/// the key's order is the order of writing, then the id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentRow {
    pub comment: Id,
    pub text: String,
    /// Set by `artifacts.comment.remove`: the words stay in the row, are shown to no read, and go at an erase.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

fn thread_key(artifact: &RowKey, thread: Id) -> RowKey {
    under(tables::THREAD, artifact, &[b"/t/", &thread.to_stored()])
}

fn comments_prefix(artifact: &RowKey, thread: Id) -> Vec<u8> {
    under(tables::COMMENT, artifact, &[b"/t/", &thread.to_stored(), b"/c/"]).key
}

fn no_thread() -> Refusal {
    refuse(words::NO_SUCH_THREAD, "no such thread or comment on the artifact")
}

fn unreadable<E>(_: E) -> Refusal {
    refuse(words::UNREADABLE, "a row of this pack does not take its form")
}

impl Act<'_> {
    /// A thread of an artifact this act is shown, with its row.
    fn thread(&self, artifact: &RowKey, thread: Id) -> Result<(ThreadRow, Row), Refusal> {
        let row = self.view.get(&thread_key(artifact, thread)).filter(|row| row.kind == kinds::THREAD).ok_or_else(no_thread)?;
        Ok((row.read_in_form().map_err(|_| no_thread())?, row))
    }

    /// Writes a thread's row again from its artifact, expecting it as it was read (none: a new thread).
    fn put_thread(&self, artifact: &RowKey, at: &Row, thread: Id, body: &ThreadRow, read: Option<&Row>) -> Result<Batch, Refusal> {
        let key = thread_key(artifact, thread);
        let draft = Draft::in_form(key.clone(), kinds::THREAD, at.place, body).map_err(unreadable)?;
        // A thread that keeps words of a version hangs on that version (a plain file's): the words go with it.
        let source = if body.detached_text.is_some() { self.hangs_on(artifact, at, body.locator_version) } else { artifact.clone() };
        let batch = self.core.memory().put_table_row_in_batch(self.view, self.kind(&kinds::THREAD), &self.writer().0, draft, &[source], &Batch::new())?;
        Ok(batch.expect(key, read.map_or(Expected::Absent, |row| Expected::Version(row.version()))))
    }

    /// The artifact's versions as the kind's filler answers them, once `version` is one of them that stands.
    pub(super) fn version_stands(&self, artifact: &RowKey, row: &Row, version: u64) -> Result<Vec<VersionSeen>, Refusal> {
        let versions: Vec<VersionSeen> = self.ask(row, port::VERSIONS, &ArtifactAsked { artifact: artifact.clone() })?;
        let recorded = versions.iter().any(|seen| seen.number == version && !seen.archived);
        check_named_version(version, recorded).map_err(|why| refuse(words::NO_SUCH_VERSION, format!("no such version of the artifact stands ({why:?})")))?;
        Ok(versions)
    }

    /// Where a restore puts the thread: when version `to` holds the bytes of an earlier version the thread stood
    /// on, the exact address it held there (the newest such version first). None: no restore carries it.
    fn restored(&self, body: &ThreadRow, versions: &[VersionSeen], to: u64) -> Result<Option<RestoredAnchor<Vec<u8>>>, Refusal> {
        let Some(new) = versions.iter().find(|seen| seen.number == to) else { return Ok(None) };
        let standing = if body.anchor == Anchor::Detached { Standing::Detached { pinned_version: body.locator_version } } else { Standing::Attached };
        let anchor = ThreadAnchor { version: body.locator_version, locator: body.locator.clone(), standing };
        let prior_at = |at: u64| body.priors.iter().find(|prior| prior.at == at).map(|prior| PriorAnchor { from_version: prior.from_version, locator: prior.locator.clone() });
        for earlier in versions.iter().rev().filter(|seen| seen.number < to && restore_carries_threads(&seen.hash.0, &new.hash.0)) {
            let landed = anchor_after_restore(&anchor, earlier.number, prior_at).map_err(|RestoreRefused::PriorStepsCeilingPassed { ceiling }| refuse(words::OVER_CEILING, format!("the thread was carried more than {ceiling} times (the ceiling PRIOR_STEPS_CEILING)")))?;
            if landed.is_some() {
                return Ok(landed);
            }
        }
        Ok(None)
    }

    /// `artifacts.thread.brief`: the briefing of the task a thread was assigned to: one line that names the thread,
    /// then its comments, or as much of them as fits in `artifacts.briefing.max_bytes` where that key is set.
    pub(super) fn brief(&self, named: ThreadNamed) -> Result<Answer, Refusal> {
        self.artifact(&named.artifact)?;
        let (body, _) = self.thread(&named.artifact, named.thread)?;
        let task = body.task.ok_or_else(|| refuse(words::FORM_REFUSED, "the thread is assigned to no task: a briefing is a task's"))?;
        let comments: Vec<String> = self.view.scan(&tables::COMMENT, &comments_prefix(&named.artifact, named.thread)).into_iter().filter_map(|(_, row)| row.read_in_form::<CommentRow>().ok()).filter(|comment| !comment.removed).map(|comment| comment.text).collect();
        let texts: Vec<&str> = comments.iter().map(String::as_str).collect();
        let transcript = thread_transcript(&texts);
        let (thread, artifact, task) = (named.thread.to_hex(), core_pack_api::base::hex::encode(&named.artifact.key), task.to_hex());
        let head = BriefingHead { thread: &thread, artifact: &artifact, version: body.version, task: &task };
        let most = self.most(&keys::BRIEFING_MAX_BYTES);
        Ok(done(
            &thread_briefing(&head, &transcript, most),
            Batch::new(),
        ))
    }

    /// `artifacts.threads`: the threads of an artifact and their comments, as stored.
    /// Groups all comments in a single table scan instead of N+1 scans per thread.
    pub(super) fn threads(&self, asked: ArtifactAsked) -> Result<Answer, Refusal> {
        self.artifact(&asked.artifact)?;
        let prefix = under(tables::THREAD, &asked.artifact, &[b"/t/"]).key;
        let threads: Vec<(Id, ThreadRow)> = self
            .view
            .scan(&tables::THREAD, &prefix)
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::THREAD)
            .filter_map(|(key, row)| {
                let thread = Id::from_stored(key.get(prefix.len()..)?)?;
                let body: ThreadRow = row.read_in_form().ok()?;
                Some((thread, body))
            })
            .collect();
        if threads.is_empty() {
            return Ok(done(&Vec::<ThreadSeen>::new(), Batch::new()));
        }
        let id_len = threads[0].0.to_stored().len();
        let mut by_thread: HashMap<Id, Vec<CommentSeen>> = HashMap::with_capacity(threads.len());
        for (key, row) in self.view.scan(&tables::COMMENT, &prefix) {
            let Some(rest) = key.get(prefix.len()..) else {
                continue;
            };
            if rest.get(id_len..id_len + 3) != Some(b"/c/") {
                continue;
            }
            let Some(thread) = Id::from_stored(&rest[..id_len]) else {
                continue;
            };
            if let Ok(comment) = row.read_in_form::<CommentRow>()
                && !comment.removed
            {
                by_thread.entry(thread).or_default().push(CommentSeen {
                    comment: comment.comment,
                    text: comment.text,
                    writer: row.stamp.who,
                    written: row.stamp.when,
                });
            }
        }
        let seen: Vec<ThreadSeen> = threads
            .into_iter()
            .map(|(thread, body)| ThreadSeen {
                thread,
                version: body.version,
                anchor: body.anchor,
                locator: body.locator,
                status: body.status,
                task: body.task,
                detached_text: body.detached_text,
                offers: body.offers,
                comments: by_thread.remove(&thread).unwrap_or_default(),
            })
            .collect();
        Ok(done(&seen, Batch::new()))
    }

    /// `artifacts.comment`: a comment on a new thread at a unit of a version that stands, or one more of a thread.
    pub(super) fn comment(&self, asked: CommentAsked) -> Result<Answer, Refusal> {
        check_comment_text(&asked.text).map_err(|why| refuse(words::FORM_REFUSED, format!("a comment's text is not empty ({why:?})")))?;
        let artifact = self.artifact(&asked.artifact)?;
        let (thread, batch) = match asked.on {
            CommentOn::NewThread { version, locator } => {
                self.version_stands(&asked.artifact, &artifact, version)?;
                let thread = Id::of(purposes::THREAD, &[&self.cx.act.to_stored()]);
                let body = ThreadRow { version, anchor: Anchor::Attached, locator, locator_version: version, status: ThreadStatus::Open, task: None, detached_text: None, offers: Vec::new(), priors: Vec::new() };
                (thread, self.put_thread(&asked.artifact, &artifact, thread, &body, None)?)
            }
            CommentOn::Quote {
                version,
                block_id,
                span,
            } => {
                let file = file_of(&asked.artifact)
                    .filter(|_| super::is_file(&artifact))
                    .ok_or_else(no_thread)?;
                let current = self.page_head(file)?;
                if version != current.version {
                    return Err(stale());
                }
                let thread = Id::of(purposes::THREAD, &[&self.cx.act.to_stored()]);
                let quote = crate::block_pairing::capture(&current, thread, &block_id, span)
                    .ok_or_else(|| refuse(words::FORM_REFUSED, "no such block or scalar span"))?;
                // Ordinary thread readers still receive a locator into the plain export.
                let base: u64 = current
                    .blocks
                    .iter()
                    .take_while(|b| b.id != block_id)
                    .map(|b| b.text.chars().count() as u64 + 1)
                    .sum();
                let locator = super::encode(&TextSpan {
                    start: base + span.start,
                    end: base + span.end,
                });
                let body = ThreadRow {
                    version,
                    anchor: Anchor::Attached,
                    locator,
                    locator_version: version,
                    status: ThreadStatus::Open,
                    task: None,
                    detached_text: None,
                    offers: Vec::new(),
                    priors: Vec::new(),
                };
                let batch = self.put_thread(&asked.artifact, &artifact, thread, &body, None)?;
                let batch = self.derivative(
                    anchor_key(file, thread),
                    &quote,
                    &[
                        thread_key(&asked.artifact, thread),
                        version_key(file, version),
                    ],
                    batch,
                    None,
                )?;
                (thread, batch.and(self.review_fence(basis(&current))?))
            }
            CommentOn::Thread(thread) => {
                self.thread(&asked.artifact, thread)?;
                (thread, Batch::new())
            }
        };
        let comment = Id::of(purposes::COMMENT, &[&self.cx.act.to_stored()]);
        let key = RowKey::new(tables::COMMENT, [comments_prefix(&asked.artifact, thread).as_slice(), &self.cx.at.0.to_be_bytes(), &comment.to_stored()].concat());
        let draft = Draft::in_form(key, kinds::COMMENT, artifact.place, &CommentRow { comment, text: asked.text, removed: false }).map_err(unreadable)?;
        // A comment is written from its thread (put by this batch, or standing): it is read by the thread's readers
        // and goes with the thread, which goes with its artifact.
        let written = self.core.memory().put_table_row_in_batch(self.view, self.kind(&kinds::COMMENT), &self.writer().0, draft, &[thread_key(&asked.artifact, thread)], &batch)?;
        Ok(done(&Commented { artifact: asked.artifact, thread, comment }, batch.and(written)).ending_in(receipts::COMMENTED))
    }

    /// `artifacts.comment.remove` and `artifacts.comment.restore`: the comment's row stays, with its words, under a
    /// removed mark (the old comments were append-only: no act but an erase destroyed a person's words). A removed
    /// comment is shown to no read and is in no briefing; an erase takes it with its thread.
    pub(super) fn set_removed(&self, named: Commented, removed: bool) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&named.artifact)?;
        let rows = self.view.scan(&tables::COMMENT, &comments_prefix(&named.artifact, named.thread)).into_iter();
        let mut comments = rows.filter_map(|(key, row)| row.read_in_form::<CommentRow>().ok().map(|comment| (key, row, comment)));
        let (key, row, mut comment) = comments.find(|(_, _, comment)| comment.comment == named.comment).ok_or_else(no_thread)?;
        if comment.removed == removed {
            return Ok(done(&named, Batch::new()));
        }
        comment.removed = removed;
        let key = RowKey::new(tables::COMMENT, key);
        let draft = Draft::in_form(key.clone(), kinds::COMMENT, artifact.place, &comment).map_err(unreadable)?;
        let batch = self.core.memory().put_table_row_in_batch(self.view, self.kind(&kinds::COMMENT), &self.writer().0, draft, &[thread_key(&named.artifact, named.thread)], &Batch::new())?;
        Ok(done(&named, batch.expect(key, Expected::Version(row.version()))))
    }

    /// `artifacts.thread.resolve` and `artifacts.thread.reopen`.
    pub(super) fn set_status(&self, named: ThreadNamed, resolved: bool) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&named.artifact)?;
        let (mut body, row) = self.thread(&named.artifact, named.thread)?;
        let status = if resolved { ThreadStatus::Resolved } else { ThreadStatus::Open };
        let answer = ThreadState { thread: named.thread, status };
        if body.status == status {
            return Ok(done(&answer, Batch::new()));
        }
        body.status = status;
        let answer = done(&answer, self.put_thread(&named.artifact, &artifact, named.thread, &body, Some(&row))?);
        Ok(if resolved { answer.ending_in(receipts::RESOLVED) } else { answer })
    }

    /// `artifacts.thread.assign`: the thread records the task its caller made.
    pub(super) fn assign(&self, asked: Assign) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&asked.artifact)?;
        let (mut body, row) = self.thread(&asked.artifact, asked.thread)?;
        let before = std::mem::replace(&mut body.task, asked.task);
        let batch = if before == asked.task { Batch::new() } else { self.put_thread(&asked.artifact, &artifact, asked.thread, &body, Some(&row))? };
        Ok(done(&Assigned { thread: asked.thread, task: asked.task, before }, batch).ending_in(receipts::ASSIGNED))
    }

    /// `artifacts.thread.carry`: the kind's filler says where the thread's locator stands at `to`: kept, moved, or
    /// detached with its words and the places where exactly those words stand. A detached thread keeps its task
    /// and its last locator; a person may pick one of the places it was offered.
    pub(super) fn carry(&self, asked: CarryThread) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&asked.artifact)?;
        let (mut body, row) = self.thread(&asked.artifact, asked.thread)?;
        // The old order: the version named is checked first, then the pick.
        let versions = self.version_stands(&asked.artifact, &artifact, asked.to)?;
        let was = body.clone();
        if let Some(pick) = asked.pick {
            // Only a detached thread that kept its words is put back, only at the version it was detached at, and
            // only at a place the filler offered: there the words read exactly as kept.
            let at_its_version = body.anchor == Anchor::Detached && asked.to == body.version;
            let words_at_place = body.detached_text.as_deref().filter(|_| body.offers.contains(&pick));
            let judged = ReattachAsked { detached: at_its_version, kept_words: body.detached_text.as_deref(), words_at_place, shown_at_both: true };
            check_reattach(&judged).map_err(|why| refuse(words::CARRY_REFUSED, format!("the thread is not put back at that place ({why:?})")))?;
            body = body.attached_at(asked.to, pick, true);
        } else if let Some(landed) = self.restored(&body, &versions, asked.to)?.filter(|_| asked.to != body.locator_version) {
            // A restore carries the thread back by its exact stored address: the kind's filler is not asked.
            body = body.attached_at(asked.to, landed.locator, landed.keeps_prior);
        } else if asked.to != body.version || body.anchor == Anchor::Detached {
            let listed = self.most_offers();
            let carried = if asked.to == body.locator_version {
                Carried::Kept
            } else {
                let request = CarryAsked { artifact: asked.artifact.clone(), from: body.locator_version, to: asked.to, locator: body.locator.clone(), max_offers: u32::try_from(listed).unwrap_or(u32::MAX) };
                self.ask(&artifact, port::CARRY, &request)?
            };
            body = match carried {
                Carried::Kept => {
                    let locator = body.locator.clone();
                    body.attached_at(asked.to, locator, true)
                }
                Carried::Moved { locator } => body.attached_at(asked.to, locator, true),
                Carried::Detached { text, offers } => ThreadRow { version: asked.to, anchor: Anchor::Detached, detached_text: text, offers: take_offers(offers, listed), ..body },
            };
        }
        let answer = ThreadCarried { thread: asked.thread, version: body.version, anchor: body.anchor, moved: body.locator != was.locator, offers: u32::try_from(body.offers.len()).unwrap_or(u32::MAX) };
        let batch = if body == was { Batch::new() } else { self.put_thread(&asked.artifact, &artifact, asked.thread, &body, Some(&row))? };
        Ok(done(&answer, batch).ending_in(if body.anchor == Anchor::Detached { receipts::DETACHED } else { receipts::CARRIED }))
    }
}

fn anchor_key(file: Id, thread: Id) -> RowKey {
    under(
        kinds::REVIEW_ANCHOR,
        &file_key(file),
        &[b"/", &thread.to_stored()],
    )
}

fn pick_key(file: Id, reviewer: Id, thread: Id) -> RowKey {
    under(
        kinds::REVIEW_PICK,
        &file_key(file),
        &[b"/", &reviewer.to_stored(), &thread.to_stored()],
    )
}

fn batch_key(file: Id, batch: Id) -> RowKey {
    under(
        kinds::REVIEW_BATCH,
        &file_key(file),
        &[b"/", &batch.to_stored()],
    )
}

fn basis(m: &RevisionManifest) -> ReviewBasis {
    ReviewBasis {
        file: m.file,
        version: m.version,
        semantic_revision: m.semantic_revision,
        meaning_hash: m.meaning_hash,
    }
}

fn stale() -> Refusal {
    refuse(
        words::STALE_REVIEW,
        "the page or the reviewed decisions changed; read them again",
    )
}

fn not_admitted() -> Refusal {
    refuse(
        words::REVIEW_REFUSED,
        "the sender, recipients, audience and Grants must agree",
    )
}

fn visible(pick: &ReviewPick, page: &RevisionManifest, allow_typo: bool) -> bool {
    pick.basis.semantic_revision == page.semantic_revision
        && pick.basis.meaning_hash == page.meaning_hash
        && (pick.display_hash == page.display_hash || allow_typo)
}

impl Act<'_> {
    pub(super) fn carry_report(&self, target: &RevisionManifest) -> Result<CarryReport, Refusal> {
        let mut report = CarryReport::default();
        let mut quotes = Vec::new();
        let mut originals = BTreeMap::<u64, Arc<RevisionManifest>>::new();
        for (_, row) in self
            .view
            .scan(&kinds::REVIEW_ANCHOR, &target.file.to_stored())
        {
            let q: AnchoredQuote = row.read_in_form().map_err(unreadable)?;
            if q.original_revision > target.version {
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(e) =
                originals.entry(q.original_revision)
            {
                e.insert(self.manifest(target.file, q.original_revision)?);
            }
            quotes.push(q);
        }
        if quotes.is_empty() {
            return Ok(report);
        }
        let placer = crate::block_pairing::QuotePlacer::new(target);
        let sources: BTreeMap<u64, crate::block_pairing::SourceIndex<'_>> = originals
            .iter()
            .map(|(&rev, manifest)| {
                (
                    rev,
                    crate::block_pairing::SourceIndex::new(manifest, &placer),
                )
            })
            .collect();
        for q in quotes {
            let disposition = placer
                .place(
                    &originals[&q.original_revision],
                    &sources[&q.original_revision],
                    &q,
                )
                .map_err(|_| refuse(words::OVER_CEILING, "too many blocks to carry"))?;
            match disposition {
                CarryDisposition::Placed { stage, .. } => match stage {
                    CarryStage::Kept => report.kept += 1,
                    CarryStage::Moved => report.moved += 1,
                    CarryStage::Replaced => report.replaced += 1,
                    CarryStage::ExactQuote => report.exact_quote += 1,
                },
                CarryDisposition::Ambiguous => report.ambiguous.push(q.thread),
                CarryDisposition::Detached => report.detached.push(q.thread),
            }
            report.anchors.push((q, disposition));
        }
        Ok(report)
    }

    fn checked_head(&self, expected: ReviewBasis) -> Result<Arc<RevisionManifest>, Refusal> {
        let page = self.page_head(expected.file)?;
        if expected != basis(&page) {
            return Err(stale());
        }
        Ok(page)
    }

    // As in carry_report, an earlier head cannot see a later quote, even
    // when archiving a revision left both page hashes unchanged.
    fn has_anchor(&self, page: &RevisionManifest, thread: Id) -> Result<bool, Refusal> {
        let Some(row) = self.view.get(&anchor_key(page.file, thread)) else {
            return Ok(false);
        };
        let quote: AnchoredQuote = row.read_in_form().map_err(unreadable)?;
        Ok(quote.original_revision <= page.version)
    }

    pub(super) fn review_pick(&self, asked: PickAsked) -> Result<Answer, Refusal> {
        let page = self.checked_head(asked.basis)?;
        if !self.has_anchor(&page, asked.thread)? {
            return Err(no_thread());
        }
        if asked.decision.trim().is_empty() {
            return Err(refuse(words::FORM_REFUSED, "a decision cannot be empty"));
        }
        let reviewer = self.cx.actor.id;
        let key = pick_key(page.file, reviewer, asked.thread);
        let previous = self.view.get(&key);
        let prior = previous
            .as_ref()
            .map(|r| r.read_in_form::<ReviewPick>())
            .transpose()
            .map_err(unreadable)?;
        let allow = self.defaults()?.allow_typo_reconfirm;
        let shown = prior.filter(|p| visible(p, &page, allow));
        if shown.as_ref().map(|p| p.id) != asked.expected {
            return Err(stale());
        }
        let word = if shown.is_some_and(|p| p.display_hash != page.display_hash) {
            receipts::RECONFIRMED
        } else {
            receipts::PICKED
        };
        let pick = ReviewPick {
            id: Id::of(purposes::PICK, &[&self.cx.act.to_stored()]),
            reviewer,
            basis: asked.basis,
            display_hash: page.display_hash,
            thread: asked.thread,
            decision: asked.decision,
        };
        let batch = self.derivative(
            key,
            &pick,
            &[
                anchor_key(page.file, asked.thread),
                version_key(page.file, page.version),
            ],
            self.review_fence(asked.basis)?,
            previous.as_ref(),
        )?;
        Ok(done(&pick, batch).ending_in(word))
    }

    fn batches(&self, file: Id) -> Result<Vec<ReviewBatch>, Refusal> {
        let actor = self.cx.actor.id;
        let mut shown = Vec::new();
        for (_, row) in self.view.scan(&kinds::REVIEW_BATCH, &file.to_stored()) {
            let frozen: ReviewBatch = row.read_in_form().map_err(unreadable)?;
            if frozen.sender == actor
                || (frozen.recipients.contains(&actor)
                    && self.view.get(&delivery_key(actor, frozen.id)).is_some())
            {
                shown.push(frozen);
            }
        }
        Ok(shown)
    }

    fn picks(
        &self,
        page: &RevisionManifest,
        allow_typo: bool,
        batches: &[ReviewBatch],
        anchored: Option<&BTreeSet<Id>>,
    ) -> Result<Vec<PickSeen>, Refusal> {
        let actor = self.cx.actor.id;
        let settled: BTreeSet<_> = batches
            .iter()
            .flat_map(|b| b.picks.iter().map(|p| p.id))
            .collect();
        let prefix = under(
            kinds::REVIEW_PICK,
            &file_key(page.file),
            &[b"/", &actor.to_stored()],
        );
        let mut picks = Vec::new();
        for (_, row) in self.view.scan(&kinds::REVIEW_PICK, &prefix.key) {
            let pick: ReviewPick = row.read_in_form().map_err(unreadable)?;
            if !visible(&pick, page, allow_typo) {
                continue;
            }
            let has_anchor = match anchored {
                Some(threads) => threads.contains(&pick.thread),
                None => self.has_anchor(page, pick.thread)?,
            };
            if has_anchor {
                picks.push(PickSeen {
                    needs_reconfirmation: pick.display_hash != page.display_hash,
                    settled: settled.contains(&pick.id),
                    pick,
                });
            }
        }
        Ok(picks)
    }

    pub(super) fn review_view(&self, asked: ArtifactAsked) -> Result<Answer, Refusal> {
        let file = file_of(&asked.artifact).ok_or_else(no_thread)?;
        let page = self.page_head(file)?;
        let defaults = self.defaults()?;
        let batches = self.batches(file)?;
        let carry = self.carry_report(&page)?;
        let anchored: BTreeSet<Id> = carry.anchors.iter().map(|(q, _)| q.thread).collect();
        let picks = self.picks(
            &page,
            defaults.allow_typo_reconfirm,
            &batches,
            Some(&anchored),
        )?;
        let view = ReviewView {
            basis: basis(&page),
            defaults,
            carry,
            picks,
            batches,
        };
        Ok(done(&view, Batch::new()))
    }
}

/// File the durable wake by recipient, then by its id. This is the row
/// dispatch projects: there is no second, fallible write after settling.
fn delivery_key(recipient: Id, batch: Id) -> RowKey {
    let id = delivery_id(recipient, batch);
    RowKey::new(
        kinds::REVIEW_DELIVERY,
        [recipient.to_stored().as_slice(), &id.to_stored()].concat(),
    )
}

fn delivery_id(recipient: Id, batch: Id) -> Id {
    Id::of(
        purposes::DELIVERY,
        &[&recipient.to_stored(), &batch.to_stored()],
    )
}

impl Act<'_> {
    fn recipients(&self, intent: &mut [Id], audience: &[Audience]) -> Result<(), Refusal> {
        let mut named: Vec<_> = audience
            .iter()
            .filter_map(|a| match a {
                Audience::Person(id) => Some(*id),
                Audience::Contact(_) => None,
            })
            .collect();
        named.sort_unstable();
        intent.sort_unstable();
        if intent.is_empty()
            || named.len() != audience.len()
            || named.as_slice() != intent
            || intent.windows(2).any(|w| w[0] == w[1])
            || !intent
                .iter()
                .all(|id| self.core.person_has_own_power(*id, &verbs::REVIEW_VIEW))
        {
            return Err(not_admitted());
        }
        Ok(())
    }

    fn push(
        &self,
        frozen: &ReviewBatch,
        mut batch: Batch,
    ) -> Result<(Vec<ReviewBatchDelivery>, Batch, bool), Refusal> {
        let mut deliveries = Vec::new();
        let mut wrote = false;
        let source = batch_key(frozen.basis.file, frozen.id);
        for &recipient in &frozen.recipients {
            let key = delivery_key(recipient, frozen.id);
            let delivery = ReviewBatchDelivery {
                contract: "review.batch.deliver".into(),
                delivery_id: delivery_id(recipient, frozen.id),
                sender: frozen.sender,
                recipient,
                batch: source.clone(),
            };
            if let Some(row) = self.view.get(&key) {
                if row
                    .read_in_form::<ReviewBatchDelivery>()
                    .map_err(unreadable)?
                    != delivery
                {
                    return Err(not_admitted());
                }
            } else {
                batch =
                    self.derivative(key, &delivery, std::slice::from_ref(&source), batch, None)?;
                wrote = true;
            }
            deliveries.push(delivery);
        }
        Ok((deliveries, batch, wrote))
    }

    pub(super) fn deliver(
        &self,
        mut asked: Deliver,
        audience: &[Audience],
    ) -> Result<Answer, Refusal> {
        self.recipients(&mut asked.recipients, audience)?;
        let frozen: ReviewBatch = self
            .view
            .get(&batch_key(asked.file, asked.batch))
            .filter(|r| r.place == self.cx.place)
            .ok_or_else(not_admitted)?
            .read_in_form()
            .map_err(unreadable)?;
        if frozen.sender != self.cx.actor.id || frozen.recipients != asked.recipients {
            return Err(not_admitted());
        }
        let (deliveries, batch, wrote) = self.push(&frozen, Batch::new())?;
        let word = if wrote {
            receipts::DELIVERED
        } else {
            receipts::REPLAYED
        };
        Ok(done(&deliveries, batch).ending_in(word))
    }

    pub(super) fn settle(
        &self,
        mut asked: Settle,
        audience: &[Audience],
    ) -> Result<Answer, Refusal> {
        self.recipients(&mut asked.recipients, audience)?;
        let sender = self.cx.actor.id;
        let file = asked.basis.file;
        asked.picks.sort_unstable();
        let id = Id::of(
            purposes::BATCH,
            &[
                &sender.to_stored(),
                &super::encode(&asked.basis),
                &super::encode(&asked.picks),
            ],
        );
        let key = batch_key(file, id);
        // Retry even after later edits or a mode change: never silently push a draft.
        if let Some(row) = self.view.get(&key).filter(|r| r.place == self.cx.place) {
            let prior: ReviewBatch = row.read_in_form().map_err(unreadable)?;
            if prior.recipients != asked.recipients {
                return Err(not_admitted());
            }
            return Ok(done(&prior, Batch::new()).ending_in(receipts::REPLAYED));
        }
        let page = self.checked_head(asked.basis)?;
        let defaults = self.defaults()?;
        let seen = self.picks(
            &page,
            defaults.allow_typo_reconfirm,
            &self.batches(file)?,
            None,
        )?;
        let mut picks: Vec<_> = seen
            .into_iter()
            .filter(|p| !p.needs_reconfirmation && !p.settled)
            .map(|p| p.pick)
            .collect();
        picks.sort_by_key(|p| p.id);
        if picks.is_empty() || picks.iter().map(|p| p.id).ne(asked.picks) {
            return Err(stale());
        }
        let mut batch = self.review_fence(asked.basis)?;
        for pick in &picks {
            let slot = pick_key(file, sender, pick.thread);
            let row = self.view.get(&slot).ok_or_else(stale)?;
            batch = batch.expect(slot, Expected::Version(row.version()));
        }
        let frozen = ReviewBatch {
            id,
            basis: asked.basis,
            sender,
            recipients: asked.recipients,
            picks,
            mode: defaults.settle_mode,
        };
        let batch = self.derivative(
            key,
            &frozen,
            &[version_key(file, page.version)],
            batch,
            None,
        )?;
        if frozen.mode == SettleMode::Draft {
            return Ok(done(&frozen, batch).ending_in(receipts::DRAFTED));
        }
        if !self
            .core
            .person_has_own_power(sender, &verbs::REVIEW_BATCH_DELIVER)
        {
            return Err(not_admitted());
        }
        let (_, batch, _) = self.push(&frozen, batch)?;
        Ok(done(&frozen, batch).ending_in(receipts::SETTLED))
    }
}
