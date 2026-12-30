//! A cursor is evidence of delivery, never an alternative source of readable text.
use super::stream::{Hit, Policy, RankedLine, StartReceipt};
use super::*;
use core_base::{fingerprint::file_hash, hex};
use pack_context_board::count_tokens;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::Instant;

pub(super) fn digest(bytes: &[u8]) -> String {
    hex::encode(&file_hash(bytes))
}

pub(super) fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap();
    if !dir.is_dir() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    let tmp = dir.join(format!(".{}.{}", std::process::id(), door::fresh_name()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = file.write_all(bytes).and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(super) fn save(path: &Path, data: &impl Serialize) {
    if let Err(e) = serde_json::to_vec(data)
        .map_err(io::Error::from)
        .and_then(|bytes| replace(path, &bytes))
    {
        eprintln!("oneiron hook: start record not kept: {e}");
    }
}

// A clipped answer survives a later end. Track the IDs separately from the
// session cursor: even a new session/epoch must retry it, under today's grant.
#[derive(Default)]
pub(super) struct Pending {
    path: Option<PathBuf>,
    turns: BTreeMap<String, Option<String>>,
}
impl Pending {
    pub fn load(hook: &Hook, me: &Value, room: &str, headers: &[Value]) -> Self {
        let Some(folder) = &hook.folder else {
            return Self::default();
        };
        let key = digest(json!([me, hook.place, room]).to_string().as_bytes());
        let path = folder.join("start-pending").join(key);
        let mut turns: BTreeMap<String, Option<String>> = fs::read(&path)
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default();
        turns.retain(|_, seen| {
            !headers.iter().any(|t| {
                seen.is_some()
                    && t["turn"].as_str() == seen.as_deref()
                    && t["end"] == "Complete"
                    && t["row"]["author"] == *me
            })
        });
        Self {
            path: Some(path),
            turns,
        }
    }
    pub fn ids(&self) -> impl Iterator<Item = Value> + '_ {
        self.turns.keys().cloned().map(Value::String)
    }
    fn commit(&mut self, units: &[Unit], turn: Option<&str>) {
        let Some(path) = &self.path else { return };
        for u in units.iter().filter(|u| u.group == "answer") {
            self.turns
                .insert(u.id.clone(), turn.filter(|_| u.shown).map(str::to_owned));
        }
        if self.turns.is_empty() {
            let _ = fs::remove_file(path);
        } else {
            save(path, &self.turns);
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Cursor {
    epoch: String,
    scope: String,
    sequence: u64,
    delivered: BTreeMap<String, String>,
}

/// The cursor of a session's frames as the key folder keeps it (a new one where none of this epoch stands), what it is
/// kept for, and its file.
fn cursor_of(
    hook: &Hook,
    session: Option<&str>,
    whom: &Value,
    epoch: Option<&str>,
) -> (Value, Option<PathBuf>, Cursor) {
    let scope = json!({
        "session": session, "place": hook.place, "room": hook.room, "table": hook.table,
        "person": whom,
    });
    let name = digest(scope.to_string().as_bytes());
    let path = hook
        .folder
        .as_ref()
        .filter(|_| epoch.is_some())
        .map(|f| f.join("start-cursors").join(&name));
    let epoch = epoch.unwrap_or_default();
    let cursor = path
        .as_ref()
        .and_then(|p| fs::read(p).ok())
        .and_then(|data| serde_json::from_slice::<Cursor>(&data).ok())
        .filter(|c| {
            c.scope == name
                && c.epoch == epoch
                && c.sequence < u64::MAX
                && c.delivered.values().all(|d| hex::decode::<32>(d).is_some())
        })
        .unwrap_or_else(|| Cursor {
            epoch: epoch.to_owned(),
            scope: name,
            sequence: 0,
            delivered: BTreeMap::new(),
        });
    (scope, path, cursor)
}

/// The revision of a line in place of a text ([`Unit::once`]): that of no text, so a later start knows that its session
/// was not given the text.
fn in_one_line() -> String {
    digest(b"in one line")
}

/// Whether a frame of the session gave it the unit `key` whole, and not the one line in place of its text.
pub(super) fn given(
    hook: &Hook,
    session: Option<&str>,
    whom: &Value,
    epoch: Option<&str>,
    key: &str,
) -> bool {
    let (_, _, cursor) = cursor_of(hook, session, whom, epoch);
    let told = cursor.delivered.get(key);
    told.is_some_and(|revision| *revision != in_one_line())
}

pub(super) struct Unit {
    group: &'static str,
    id: String,
    /// The block of the start view it was made of, by its number there.
    block: Option<usize>,
    revision: Option<String>,
    lines: Vec<String>,
    part: Part,
    refs: Vec<String>,
    carried: Option<String>,
    once: bool,
    rank: Option<RankedLine>,
    display: Option<(usize, stream::Display)>,
    shown: bool,
}

impl Unit {
    pub fn new(group: &'static str, id: &str, lines: &[String], read: String) -> Self {
        // A removed unit goes by its key: its group, then its id.
        let (of, bare) = id.split_at(id.find(':').map_or(0, |at| at + 1));
        let part = Part {
            first: lines[0].clone(),
            lines: lines.len(),
            name: view::line(format!("{group} {of}{}", view::thing(bare))),
            call: if read.is_empty() {
                String::new()
            } else {
                format!("{READ_AGAIN}{read}")
            },
        };
        Self {
            group,
            id: id.into(),
            block: None,
            revision: None,
            lines: lines.to_vec(),
            part,
            refs: vec![],
            carried: None,
            once: false,
            rank: None,
            display: None,
            shown: false,
        }
    }
    pub fn state(mut self, version: &Value) -> Self {
        self.revision = Some(digest(json!([version, self.lines]).to_string().as_bytes()));
        self
    }
    pub fn note(group: &'static str, n: &Value, lines: &[String]) -> Self {
        let id = text_of(&n["note"]);
        let args = json!({"document":{"entity":id,"fork":null},"at":n["version"]});
        let mut unit = Self::new(group, &id, lines, format!("memory.read_document_at {args}"))
            .state(&n["version"]);
        unit.refs.push(format!("note {id}"));
        unit
    }
    /// The Code Mode guide. It has no revision: a cursor keeps what the vault holds, and this is the host's own text.
    fn guide(lines: &[String]) -> Self {
        let mut unit = Self::new("guide", "codemode", lines, String::new());
        unit.part.name = code_mode_guide::NAME.into();
        unit.part.call = guide_call();
        unit
    }
    pub fn of_block(mut self, at: usize) -> Self {
        self.block = Some(at);
        self
    }
    pub fn carried(mut self, named: String) -> Self {
        self.carried = Some(named);
        self
    }
    /// A line in place of a text (row start-omits-carried-handover-under-plan): only for a session that was shown
    /// neither, so a later start says nothing of it.
    pub fn once(mut self) -> Self {
        self.revision = Some(in_one_line());
        self.once = true;
        self
    }
    pub fn with_refs(mut self, refs: Vec<String>) -> Self {
        self.refs = refs;
        self
    }
    fn reduce(&mut self) -> bool {
        if let Some((_, display)) = &mut self.display
            && display.reduce()
        {
            self.lines[0].clone_from(&display.line);
            self.part.first.clone_from(&display.line);
            return true;
        }
        false
    }
    fn recoverable(&self) -> bool {
        self.rank.is_none()
            || self.display.as_ref().is_some_and(|(_, display)| {
                display
                    .judgment
                    .as_ref()
                    .is_some_and(|j| j.target.is_some())
            })
    }
    fn key(&self) -> String {
        format!("{}:{}", self.group, self.id)
    }
    /// Whether it is one of the Owner's words, or stands for those not read: these come before all else.
    fn owners(&self) -> bool {
        matches!(self.group, owner_words::WORD | owner_words::REST)
    }
    fn priority(&self, shared: bool) -> usize {
        match self.group {
            "charter" => 0,
            // The calls that the units after it print are run as the guide says.
            "notice" | "guide" => 1,
            "plan" if shared => 1,
            "answer" | "thread" => 2,
            "outside" => 3,
            "handover" => 4,
            "plan" => 5,
            "removed" => 6,
            "recall" => 9,
            _ => 7,
        }
    }
}

pub(super) struct Frame {
    pub policy: Policy,
    pub units: Vec<Unit>,
    pub complete: BTreeSet<&'static str>,
    /// What still stands though no unit shows it, by its key: it is not gone.
    pub still: BTreeSet<String>,
    pub pending: Pending,
    /// What the person has seen of what was carried for it, and what this start shows of it.
    pub seen: carried::Seen,
    owner: owner_words::Words,
    pub reserved: BTreeSet<String>,
    pub batch: Option<stream::Batch>,
    /// Whether Code Mode is in force: a keyframe then asks if this seat may run programs.
    code_mode: bool,
    judgments: Vec<Value>,
    model_calls: u32,
}

impl Frame {
    pub fn new(policy: Policy, answers: &BTreeMap<&str, Result<Value, String>>) -> Self {
        let mut complete = BTreeSet::new();
        let listed = |key: &str| answers.get(key)?.as_ref().ok()?["output"].as_array();
        for kind in std::iter::once(PLAN_KIND).chain(NEWEST_KINDS) {
            if listed(kind).is_some_and(|list| list.len() < PLANS) {
                complete.insert(kind);
                if kind == PLAN_KIND {
                    complete.insert("project");
                    complete.insert("handover");
                }
            }
        }
        if !answers.get("talk.read.room").is_some_and(Result::is_ok) {
            for kind in NEWEST_KINDS {
                complete.remove(kind);
            }
        }
        if listed(DIRECTION_TAG).is_some_and(|list| list.len() < 4) {
            complete.insert(DIRECTION_TAG);
        }
        Self {
            policy,
            units: Vec::new(),
            complete,
            still: BTreeSet::new(),
            pending: Pending::default(),
            seen: carried::Seen::default(),
            owner: owner_words::Words::default(),
            reserved: BTreeSet::new(),
            batch: None,
            code_mode: stream::active(answers, "codemode"),
            judgments: Vec::new(),
            model_calls: 0,
        }
    }
    pub fn add(&mut self, unit: Unit) {
        for reference in &unit.refs {
            if let Some(id) = reference.strip_prefix("note ") {
                self.reserved.insert(id.into());
            }
        }
        self.units.push(unit);
    }
    /// The move ledger can grow after the first start. A new letter must not
    /// change the fingerprint (or recovery read) of an older ask in the room.
    pub fn outside(&mut self, room: &str, page: &Value) {
        for item in outside_turns(page) {
            let id = text_of(&item.turn);
            let file = one_line(&item.file, 120);
            let relation = match item.kind {
                0 => "an ask to you from",
                1 => "your letter to",
                _ => "your ask to",
            };
            let line = view::line(format!(
                "- {OUTSIDE_NAMED}{file}, {relation} {}, dated {} (turn {})",
                one_line(&item.who, 60),
                one_line(&item.date, 40),
                view::thing(&*id),
            ));
            let read = format!("{READ_TURN} {}", turn_args(room, &item.turn));
            self.add(
                Unit::new("outside", &id, &[line], read)
                    .state(&item.turn)
                    .with_refs(vec![format!("turn {id}")])
                    .carried(format!("{OUTSIDE_NAMED}{file}")),
            );
        }
        if page["turns"].is_array() && page["more"] == false && page["next_after"].is_null() {
            self.complete.insert("outside");
        }
    }

    /// The Owner's words, each a unit of its own.
    pub fn owner(&mut self, words: owner_words::Words, room: Option<&str>) {
        for unit in room.map(|room| words.units(room)).unwrap_or_default() {
            self.add(unit);
        }
        self.owner = words;
    }
    /// The bytes they take, which is so much less for a text read after the frame is fitted.
    pub fn owner_bytes(&self) -> usize {
        let words = self.units.iter().filter(|u| u.owners());
        words.map(|u| bytes(&u.lines)).sum()
    }

    pub fn answers(
        &mut self,
        answers: &[Value],
        room: Option<&str>,
        files: &BTreeMap<String, Vec<String>>,
    ) {
        if let Some(room) = room {
            for answer in answers {
                let one = std::slice::from_ref(answer);
                let lines = answer_block_with_reports(one, Some(room), &[], files);
                let id = text_of(&answer["turn"]);
                let read = format!("{READ_TURN} {}", turn_args(room, &answer["turn"]));
                self.add(
                    Unit::new("answer", &id, &lines, read).with_refs(vec![format!("turn {id}")]),
                );
            }
        }
    }

    fn changes(&mut self, cursor: &Cursor) {
        let mut current = BTreeSet::new();
        self.units.retain(|u| {
            if u.revision.is_none() {
                return true;
            }
            let key = u.key();
            let told = cursor.delivered.get(&key);
            let news = told != u.revision.as_ref() && !(u.once && told.is_some());
            current.insert(key) && news
        });
        for key in cursor.delivered.keys() {
            let Some((group, id)) = key.split_once(':') else {
                continue;
            };
            let stands = current.contains(key) || self.still.contains(key);
            if !stands && self.complete.contains(group) {
                if NEWEST_KINDS.contains(&group)
                    || matches!(group, "plan" | "project" | "direction" | "handover")
                {
                    self.reserved.insert(id.into());
                }
                let line = view::line(format!("- removed {group} {}", view::thing(id)));
                self.add(Unit::new("removed", key, &[line], String::new()));
            }
        }
    }

    fn recall(&mut self, hits: Vec<Hit>, hook: &Hook, scope: &Value, task: &str) -> usize {
        let (mut notes, mut turns) = (self.policy.count.saturating_mul(2), self.policy.count);
        let mut cut = 0;
        for hit in hits {
            let left = if hit.reference.kind == "note" {
                &mut notes
            } else {
                &mut turns
            };
            let request = self
                .policy
                .judging
                .as_ref()
                .map(|settings| stream::Request {
                    settings,
                    scope,
                    task,
                    deadline: self.policy.deadline,
                    bytes: self.policy.bytes,
                });
            let mut display = stream::present(request.as_ref(), &hit, *left > 0, || {
                outcome::body(
                    hook,
                    &hit.reference.kind,
                    &hit.reference.id,
                    &hit.version,
                    self.policy.bytes,
                )
            });
            let index = display.judgment.as_mut().map(|decision| {
                self.model_calls += decision.calls;
                self.judgments.push(decision.trace.take());
                self.judgments.len() - 1
            });
            if *left == 0 {
                cut += 1;
                continue;
            }
            *left -= 1;
            let r = hit.reference;
            let mut unit = Unit::new(
                "recall",
                &r.id,
                std::slice::from_ref(&display.line),
                hit.read,
            );
            unit.display = index.map(|i| (i, display));
            unit.refs.push(format!("{} {}", r.kind, r.id));
            unit.part.name = format!("recalled {}", r.kind);
            unit.rank = Some(r);
            self.add(unit);
        }
        cut
    }

    fn prefix(&self, unread: &[Unread]) -> Vec<String> {
        let cap = self.policy.bytes;
        let mut prefix = Vec::new();
        if !unread.is_empty() {
            let full = partial_line(unread);
            let brief = format!("partial: {}", unread[0].part);
            let charter = self
                .units
                .iter()
                .find(|u| u.group == "charter")
                .map_or(0, |u| view::Opening::default().bytes(&u.lines));
            if full.len() + 1 + charter <= cap {
                prefix.push(full);
            } else if brief.len() + 1 + charter <= cap || (charter > cap && brief.len() < cap) {
                prefix.push(brief);
            }
        }
        prefix
    }

    // Render the selected IDs, including the recovery reads for omitted state.
    // After the post, late replies can change the parts but not that selection.
    fn render(&self, prefix: &[String], mode: &str, shared: bool) -> Output {
        let cap = self.policy.bytes;
        let mut lines = prefix.to_vec();
        let mut parts = Vec::new();
        let mut recovery = Vec::new();
        let mut calls = Vec::new();
        for u in &self.units {
            if u.shown {
                lines.extend_from_slice(&u.lines);
                let mut part = u.part.clone();
                if self.read_as_a_word(u) {
                    part.call.clear();
                }
                parts.push(part);
            } else if u.recoverable() && !u.part.call.is_empty() {
                recovery.push(u.key());
                if !self.read_as_a_word(u) {
                    let call = u.part.call.trim_start_matches(READ_AGAIN);
                    calls.push(view::recovery(call));
                }
            }
        }
        let mut omitted = Vec::new();
        if !calls.is_empty() {
            let mut names = view::Opening::default();
            let used = names.bytes(&lines);
            if names.bytes(&calls) + used <= cap {
                lines.extend(calls);
            } else if used + MAP_TOOL.len() + 4 > cap && self.charter_alone() {
                // Never evict a fitting charter for a notice that cannot fit beside it.
                omitted = calls;
            } else {
                lines.push(format!("{MAP_TOOL} {{}}"));
                omitted = calls;
            }
        }
        if lines.is_empty() && self.units.is_empty() {
            lines.push(format!("the vault: {mode}, no changes"));
        }
        let long = |u: &Unit| view::Opening::default().chars(&u.lines) > START_WHOLE;
        let separate = shared && self.shown().any(|u| u.group == "charter" && long(u));
        let made = lines.len();
        let (lines, mut map, mut names) = with_map_layout_within(
            lines,
            &parts,
            !prefix.is_empty(),
            &format!("{MAP_TOOL} {{}}"),
            separate,
            self.policy.start_shown,
        );
        map.extend(names.lines(&omitted));
        // Each unit's bytes as they are shown: its lines stand together, after a head when the
        // start has one (its end mark is the last line).
        let mut at = prefix.len() + (lines.len() - made).saturating_sub(1);
        let sizes = self.shown().map(|u| {
            let from = at;
            at += u.lines.len();
            bytes(&lines[from..at])
        });
        let sizes = sizes.collect();
        Output {
            lines,
            map,
            recovery,
            sizes,
        }
    }

    /// Whether an answer is one of the Owner's words too, both shown or both not: the word's call, named before it,
    /// reads it.
    fn read_as_a_word(&self, answer: &Unit) -> bool {
        let same = |w: &Unit| w.shown == answer.shown && w.part.call == answer.part.call;
        !answer.owners() && self.units.iter().any(|w| w.owners() && same(w))
    }

    /// Whether all that is shown is the charter, or nothing: the Owner's words before it take nothing from it, and
    /// alone they give way to the notice as any other unit.
    fn charter_alone(&self) -> bool {
        let charter = |u: &Unit| u.group == "charter";
        self.shown().all(|u| charter(u) || u.owners())
            && (self.shown().any(charter) || self.shown().next().is_none())
    }

    /// Reserve complete blocks. Include the diagnostic, recovery line, LF and
    /// the settled clipping map in the same byte count as the payload. `rooms`: the
    /// tokens each block of the start view may take that says a size of its own.
    fn fit(
        &mut self,
        mut rooms: Vec<Option<usize>>,
        unread: &[Unread],
        mode: &str,
        shared: bool,
    ) -> Output {
        self.units
            .sort_by_key(|u| (!u.owners(), u.priority(shared)));
        let cap = self.policy.bytes;
        let prefix = self.prefix(unread);
        let mut names = view::Opening::default();
        let mut left = cap.saturating_sub(names.bytes(&prefix));
        let mut owed = false;
        for u in &mut self.units {
            // The Owner's words are read in order: none is shown after one that does not fit.
            if owed && u.owners() {
                continue;
            }
            let room = u.block.and_then(|at| rooms[at].as_mut());
            // Only a unit that is shown names what it refers to: one that is cut names nothing.
            let mut named = names.clone();
            let mut lines = named.lines(&u.lines);
            let tokens = |lines: &[String]| count_tokens(&lines.join("\n"));
            let fits = |lines: &[String], room: Option<&usize>| {
                bytes(lines) <= left && room.is_none_or(|room| tokens(lines) <= *room)
            };
            while !fits(&lines, room.as_deref()) && u.reduce() {
                named = names.clone();
                lines = named.lines(&u.lines);
            }
            if fits(&lines, room.as_deref()) {
                u.shown = true;
                left -= bytes(&lines);
                if let Some(room) = room {
                    *room -= tokens(&lines);
                }
                names = named;
            } else {
                owed |= u.owners();
            }
        }
        loop {
            let output = self.render(&prefix, mode, shared);
            if bytes(&output.lines) <= cap {
                return output;
            }
            let Some(last) = self.units.iter_mut().rev().find(|u| u.shown) else {
                return Output {
                    lines: prefix,
                    map: Vec::new(),
                    recovery: output.recovery,
                    sizes: Vec::new(),
                };
            };
            if !last.reduce() {
                last.shown = false;
            }
        }
    }

    fn shown(&self) -> impl Iterator<Item = &Unit> {
        self.units.iter().filter(|u| u.shown)
    }

    pub fn finish(
        mut self,
        hook: &Hook,
        start_view: start_blocks::View,
        session: Option<&str>,
        mark: Option<&str>,
        room: Option<&str>,
        head: Option<Value>,
        asked: &str,
        words: &[String],
        whom: &Value,
        post_told: &Told,
        mut unread: Vec<Unread>,
        mut delivery: Option<standing::Stamp>,
        epoch: Option<String>,
        late: Vec<Late<'_>>,
    ) -> ExitCode {
        let (scope, path, mut cursor) = cursor_of(hook, session, whom, epoch.as_deref());
        let epoch = epoch.unwrap_or_default();
        // The words are looked up and judged by what the turn is about; its opening says what was asked.
        let sought = sought(asked);
        let base = (cursor.sequence > 0).then_some(cursor.sequence);
        let mode = if base.is_some() { "delta" } else { "keyframe" };
        self.changes(&cursor);
        let shared = self.batch.is_some();
        let (rank, count_cut) =
            match self
                .policy
                .rank(hook, &sought, words, &self.reserved, self.batch.take())
            {
                Ok(hits) => (
                    if hits.is_empty() {
                        "abstained"
                    } else {
                        "ranked"
                    }
                    .to_string(),
                    self.recall(hits, hook, &scope, &sought),
                ),
                Err(reason) => {
                    unread.insert(
                        0,
                        Unread::of(format!("ranking failed: {reason}"), "no recall"),
                    );
                    (format!("failed: {reason}"), 0)
                }
            };
        // Asked after the ranking, whose time in a sessionless start is counted from its one batch.
        if base.is_none()
            && self.code_mode
            && let Some(guide) = hook.code_mode_guide()
        {
            self.add(Unit::guide(&guide));
        }
        let told = self.units.iter().flat_map(|u| {
            let part = [&*u.part.name, &*u.part.call];
            u.lines.iter().map(String::as_str).chain(part)
        });
        // A text read after the fit names the seat itself as its writer.
        let writer = late
            .first()
            .map(|_| view::line(view::person(text_of(whom))));
        hook.read_names(told.chain(writer.as_deref()));
        let mut output = self.fit(start_view.rooms(), &unread, mode, shared);
        let words = self.shown().filter(|u| u.group == owner_words::WORD);
        let mut refs = self.owner.refs(words.count());
        refs.extend(self.shown().flat_map(|u| u.refs.iter().cloned()));
        let names: Vec<_> = self.shown().filter_map(|u| u.carried.as_deref()).collect();
        let named = if names.is_empty() {
            String::new()
        } else {
            format!("{CARRIED_SHOWN}{}\n", names.join("; "))
        };
        let mut turn = None;
        if let (Some(room), Some(head)) = (room, head) {
            let text = opening_text(
                output.lines.len(),
                &refs,
                session,
                &current_seat(),
                &named,
                asked,
            );
            let args = hook.new_post_args(room, &head, &text, "Incomplete");
            let mut params = vec![hook.params(POST, &args, Some(post_told))];
            let reads: Vec<_> = late
                .into_iter()
                .filter_map(|read| {
                    let index = self
                        .units
                        .iter()
                        .position(|u| u.shown && u.group == read.group)?;
                    Some((read, index))
                })
                .collect();
            for (read, _) in &reads {
                params.push(hook.params("memory.read_document_at", &read.args, Some(read.told)));
            }
            let mut answers = door::ask_calls(&hook.door, &params).map(Vec::into_iter);
            let mut next = |verb: &str, args: &str, told: &Told| match &mut answers {
                Ok(answers) => answers
                    .next()
                    .ok_or_else(|| format!("{verb} not answered"))
                    .and_then(|a| hook.answered_raw(verb, args, told, a)),
                Err(e) => Err(format!("{verb}: {e}")),
            };
            let first = next(POST, &args, post_told);
            if !reads.is_empty() {
                for (read, index) in reads {
                    let answer = next("memory.read_document_at", &read.args, read.told);
                    let stamp = read.expand(hook, &mut self.units[index], answer, &mut unread);
                    delivery = delivery.or(stamp);
                }
                output = self.render(&self.prefix(&unread), mode, shared);
            }
            let again = owner_words::raced(&text, self.owner.read_to);
            let (posted, tries) = hook.post_after_head_on(room, hook.retry_line(), first, |h| {
                hook.new_post_args(room, h, &again, "Incomplete")
            });
            match posted {
                Ok(p) => turn = p["output"]["turn"].as_str().map(str::to_owned),
                Err(e) if hook.placing.is_explicit() => return hook.start_failed(&e),
                Err(e) => eprintln!(
                    "oneiron hook: the turn is not opened in the room: {e} (told {tries} times)"
                ),
            }
            if let (Some(folder), Some(mark), Some(turn)) = (&hook.folder, mark, turn.as_deref()) {
                resumed::bind_open_mark_in(
                    folder,
                    mark,
                    hook.place.as_deref(),
                    room,
                    hook.placing.thread(),
                    turn,
                    asked,
                );
            }
        } else if room.is_none() {
            let _ = resumed::finish_opening(hook, session, mark, room, asked, &None, 0, None);
        }
        if !output.map.is_empty()
            && let Some(folder) = &hook.folder
        {
            let map = output.map.join("\n") + "\n";
            if let Err(e) = fs::write(folder.join(START_MAP), map) {
                eprintln!("oneiron hook: start map not kept: {e}");
            }
        }
        if let Err(e) = standing::emit(
            &output.lines,
            delivery.filter(|_| self.shown().any(|u| u.group == "charter")),
        ) {
            return said(&format!("the start was not written: {e}"));
        }
        let Some(folder) = &hook.folder else {
            return ExitCode::SUCCESS;
        };
        self.pending.commit(&self.units, turn.as_deref());
        let handover = |u: &Unit| u.group == "handover" && !u.once;
        let saw = turn.clone().filter(|_| self.shown().any(handover));
        std::mem::take(&mut self.seen).keep(saw);
        let mut state = Vec::new();
        for unit in self.shown() {
            if let Some(rev) = &unit.revision {
                cursor.delivered.insert(unit.key(), rev.clone());
            } else if unit.group == "removed" {
                cursor.delivered.remove(&unit.id);
            } else if unit.group == "question" {
                mark_answer_shown(folder, &unit.id);
            } else if unit.id == END_NOT_KEPT {
                late_end::clear(folder, &unit.lines[0]);
            }
            if unit.rank.is_none() {
                state.push(unit.key());
            }
        }
        cursor.sequence += 1;
        if let Some(path) = path {
            save(&path, &cursor);
        }
        if let Some(turn) =
            turn.filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit()))
        {
            if let (Some(session), Some(room)) = (session, room) {
                mark_opened(folder, session, room);
            }
            let path = folder.join("start-receipts").join(format!("{turn}.json"));
            let stdout: String = output.lines.iter().map(|s| format!("{s}\n")).collect();
            let cut = self.units.iter().filter(|u| !u.shown).count();
            let shown = self.units.iter().filter(|u| u.shown);
            for (unit, size) in shown.zip(&output.sizes) {
                if let Some((index, display)) = &unit.display {
                    let trace = &mut self.judgments[*index];
                    trace["shown"] = json!(true);
                    trace["cut"] = Value::Null;
                    trace["actual"] = json!(stream::TIERS[display.tier]);
                    trace["bytes"] = json!(size);
                }
            }
            let judge = self
                .policy
                .judging
                .as_ref()
                .filter(|_| !self.judgments.is_empty())
                .map_or("off", |settings| settings.mode);
            let mut sizes = output.sizes.iter().copied();
            let fitted = self.units.iter().map(|unit| start_blocks::Fitted {
                block: unit.block,
                key: unit.key(),
                lines: unit.lines.len(),
                bytes: if unit.shown { sizes.next() } else { None },
            });
            let view = start_view.used(fitted);
            let outcome = if Instant::now() >= self.policy.deadline {
                "deadline"
            } else if !unread.is_empty() {
                "partial"
            } else if cut > 0 {
                "cut"
            } else {
                "complete"
            };
            save(
                &path,
                &StartReceipt {
                    turn,
                    session: session.map(str::to_owned),
                    scope,
                    epoch,
                    frame: mode.into(),
                    sequence: cursor.sequence,
                    base,
                    bytes: stdout.len(),
                    blake3: digest(stdout.as_bytes()),
                    bar: self.policy.bar,
                    count: self.policy.count,
                    byte_limit: self.policy.bytes,
                    recall: self.shown().filter_map(|u| u.rank.clone()).collect(),
                    sources: self.policy.sources,
                    deadline_ms: self.policy.deadline_ms,
                    rank_ms: self.policy.rank_ms,
                    outcome: outcome.into(),
                    rank,
                    cuts: json!({"count":count_cut,"bytes":cut}),
                    model_calls: self.model_calls,
                    judge: judge.into(),
                    rerank: "skipped".into(),
                    judgments: self.judgments,
                    state,
                    recovery: output.recovery,
                    view,
                },
            );
        }
        ExitCode::SUCCESS
    }
}

fn bytes(lines: &[String]) -> usize {
    lines.iter().map(|l| l.len() + 1).sum()
}
/// What a start prints, as it is shown; `sizes`: the bytes of each unit shown, in order.
struct Output {
    lines: Vec<String>,
    map: Vec<String>,
    recovery: Vec<String>,
    sizes: Vec<usize>,
}

/// On a sessionless start the first batch discovers document IDs. Fit their
/// pinned references before the post; its batch can also fill the reserved
/// units with text, but can never add, remove or displace an ID.
pub(super) struct Late<'a> {
    pub group: &'static str,
    pub args: String,
    pub told: &'a Told,
    pub charter: Option<start_blocks::charter::Charter>,
}
impl Late<'_> {
    fn expand(
        self,
        hook: &Hook,
        unit: &mut Unit,
        answer: Result<Value, String>,
        unread: &mut Vec<Unread>,
    ) -> Option<standing::Stamp> {
        if let Some(charter) = self.charter {
            let mut lines = Vec::new();
            let mut parts = Vec::new();
            let stamp = charter.render(hook, Some(answer), unread, &mut lines, &mut parts);
            if let Some(part) = parts.pop() {
                unit.lines = lines;
                unit.part = part;
            }
            stamp
        } else {
            let id = Value::String(unit.id.clone());
            let read = answer.and_then(|a| result_of("memory.read_document_at", &a));
            let now = hook.plan_suffix(&id, read, unread);
            let line = &mut unit.lines[0];
            *line = view::grown(line, line.strip_suffix(')').unwrap_or(line), &now);
            unit.part.first.clone_from(line);
            None
        }
    }
}
