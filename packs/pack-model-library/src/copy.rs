//! Copies of the plan's builds: what the machine that holds one proved of its files, and where the
//! copies of a place stand.
//!
//! A body opens no file. The machine reads a whole copy in one run and reports it under its own
//! name; a run that was cut reports nothing. Evidence says which bytes are there. It gives no leave
//! to run them, and a missing copy says nothing of the hub.

use crate::catalogue::{self, cap, encode, scoped_read, unreadable, wanted_build};
use crate::forms::{Build, Entry, Hub, List, Read};
use crate::{PACK, ROWS, declaration};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, Declaration, FormWalker, Undo, VerbDecl, armed_about};
use serde::{Deserialize, Serialize};

pub const REPORT: Name = Name::new("library.copy.report");
pub const WHERE: Name = Name::new("library.copy.where");
/// The Schedule and the act it fires: a copy's time has passed, so its machine is asked to read it
/// again.
pub const VERIFY: Name = Name::new("library.copy.verify");
/// The Owner's cadence of that Schedule. Absent is a state of its own: no check is scheduled.
pub const VERIFY_EVERY: Name = Name::new("library.copy.verify_every_ms");

/// The evidence, one row for each copy, written by the copy's own machine.
pub const COPY: Name = Name::new("library.copy");
/// The run the Schedule asked to have replaced, under its evidence's key.
pub const DUE: Name = Name::new("library.copy_due");

pub const EVIDENCE: Name = Name::new("library.form.copy_evidence");
pub const FILED: Name = Name::new("library.form.copy_filed");
pub const ASKED: Name = Name::new("library.form.copy_asked");
pub const COPIES: Name = Name::new("library.form.copies");
pub const NOTHING: Name = Name::new("library.form.nothing");

pub const WRONG_CALLER: Name = Name::new("library.wrong_caller");
pub const NOT_IN_PLAN: Name = Name::new("library.not_in_plan");
pub const OLD_RUN: Name = Name::new("library.old_run");
pub const INVALID_COPY: Name = Name::new("library.invalid_copy");

/// A build as the plan names it. The plan's size only describes a build, so it is left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildName {
    pub repo: String,
    pub revision: String,
    pub format: String,
}

impl From<&Build> for BuildName {
    fn from(build: &Build) -> BuildName {
        BuildName {
            repo: build.repo.clone(),
            revision: build.revision.clone(),
            format: build.format.clone(),
        }
    }
}

/// Why a reading did not prove the copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    /// The file is not there; with no file named, nothing of the copy is.
    NotThere,
    /// Its length or its SHA-256 is not the pinned one.
    OtherBytes,
    /// A link, a special file or another device stands where a plain file or folder must.
    NotPlain,
    /// The folder holds something the pin does not name. What it is stays on the machine.
    NotPinned,
    /// It changed while the copy was read.
    Changed,
    /// The machine could not read it.
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Failure {
    /// The pinned path it failed at, never a path of the machine.
    pub file: Option<String>,
    pub reason: Reason,
}

/// One whole reading of a copy, in its machine's own words. It holds no byte and no local path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub machine: Id,
    /// The place the copy is kept for: the place of the call that reports it.
    pub at_place: Place,
    /// The volume, by the id the machine's own samples give it.
    pub volume: Id,
    /// The copy among those of its machine and place. One folder keeps its id when its pin changes.
    pub copy: Id,
    pub build: BuildName,
    pub pin: Id,
    /// SHA-256 of the manifest as read, in lowercase hex. None: no manifest was read.
    pub manifest_sha256: Option<String>,
    pub run: Id,
    /// When the run began and ended, in milliseconds since the Unix epoch.
    pub began: u64,
    pub ended: u64,
    /// The lengths of the copy's files, the manifest among them.
    pub logical_bytes: u64,
    /// The blocks they take on the volume, a file with two names counted once.
    pub measured_bytes: u64,
    /// None: every file was proved.
    pub failed: Option<Failure>,
    /// The machine serves calls from this copy now.
    pub served: bool,
}

/// What a copy's last reading proves, from least to most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Standing {
    /// The machine looked and nothing of the copy is there.
    Missing,
    /// Something is there and is not proved.
    Held,
    /// Every file was proved in one run.
    Verified,
    /// Verified, and calls are served from it.
    Served,
}

impl Evidence {
    pub fn standing(&self) -> Standing {
        match &self.failed {
            None if self.served => Standing::Served,
            None => Standing::Verified,
            Some(Failure {
                file: None,
                reason: Reason::NotThere,
            }) => Standing::Missing,
            Some(_) => Standing::Held,
        }
    }

    /// Whether this may stand where `old` stood at `now`: a run that began after the old one ended,
    /// or the old run itself with nothing new to say but whether it is served. An old run later
    /// than `now` was timed by a clock that has been set back since, so it holds no newer run up.
    pub fn follows(&self, old: &Evidence, now: u64) -> bool {
        if self.run != old.run {
            return self.began >= old.ended || old.ended > now;
        }
        let served = old.served;
        Evidence {
            served,
            ..self.clone()
        } == *old
    }

    fn key(&self) -> RowKey {
        let mut key = encode(&self.at_place);
        key.extend(self.machine.to_stored());
        key.extend(self.copy.to_stored());
        RowKey::new(COPY, key)
    }

    /// Refuses what no honest reading says, and a build by any name the plan could not hold: a
    /// reading that failed is shown too, so its words must be as safe as the plan's.
    pub(crate) fn check(&self) -> Result<(), Refusal> {
        let BuildName {
            repo,
            revision,
            format,
        } = self.build.clone();
        let build = Build {
            repo,
            revision,
            format,
            size_bytes: None,
        };
        let proved = self.failed.is_none();
        let digest = self.manifest_sha256.as_deref();
        let file = self.failed.as_ref().and_then(|f| f.file.as_deref());
        let sound = self.began <= self.ended
            && catalogue::build(&build, false).is_ok()
            && digest.is_none_or(is_sha256)
            && file.is_none_or(is_pinned_path)
            && (!proved || (digest.is_some() && self.logical_bytes > 0))
            && (proved || !self.served);
        if sound {
            return Ok(());
        }
        refuse(
            INVALID_COPY,
            "the evidence contradicts itself or holds a name no plan could",
        )
    }

    /// When the Schedule asks for the next reading, by the Owner's cadence.
    fn check_at(&self, every: Option<u64>) -> Option<Moment> {
        every.map(|ms| Moment(self.ended.saturating_add(ms)))
    }
}

/// The answer to a report. A repeat of the evidence that stands changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filed {
    pub changed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Where {}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Found {
    pub evidence: Evidence,
    pub standing: Standing,
    /// The plan in force names this build.
    pub planned: bool,
    /// The reading is to be made again: its time has passed, or the Schedule asked.
    pub due: bool,
}

impl Found {
    /// Whether an order may be led to this copy: proved, of a build in the plan and not due. It is
    /// no leave to run.
    pub fn eligible(&self) -> bool {
        self.planned && !self.due && self.standing >= Standing::Verified
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Copies {
    /// The plan in force at the place.
    pub plan: Option<Id>,
    pub verify_every_ms: Option<u64>,
    pub verify_every: String,
    /// The builds the plan asks for that have no proved copy at the place, in the plan's order.
    pub wanted: Vec<BuildName>,
    pub copies: Vec<Found>,
}

pub(crate) fn walk(w: &mut impl FormWalker) {
    w.form::<Evidence>(EVIDENCE);
    w.form::<Filed>(FILED);
    w.form::<Where>(ASKED);
    w.form::<Copies>(COPIES);
    w.form::<()>(NOTHING);
}

pub(crate) fn declare(d: &mut Declaration) {
    d.kinds.extend([
        KindDecl {
            erased_with: vec![DUE],
            ..KindDecl::new(COPY, COPY, Shape::Table)
        },
        KindDecl::new(DUE, DUE, Shape::Table),
    ]);
    let write = |name, input, output| {
        VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[ROWS],
        )
    };
    d.verbs.extend([
        write(REPORT, EVIDENCE, FILED),
        VerbDecl::read(WHERE, ASKED, COPIES),
        write(VERIFY, NOTHING, NOTHING),
    ]);
    d.jobs.push(
        JobDecl::new(VERIFY, When::PerArming)
            .at_its_subject()
            .may_be_taken_again()
            .under_power(VERIFY),
    );
    d.grant_asked.powers.insert(VERIFY);
    d.keys.push(declaration::cap(VERIFY_EVERY));
    d.words
        .error_words
        .extend([WRONG_CALLER, NOT_IN_PLAN, OLD_RUN, INVALID_COPY]);
}

fn refuse<T>(word: Name, why: &str) -> Result<T, Refusal> {
    Err(Refusal::new(word, why))
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A path as a pin writes one: plain names joined by `/`, none of them only dots.
fn is_pinned_path(path: &str) -> bool {
    const LONGEST: usize = 4096;
    let plain = |part: &str| {
        part.bytes().any(|b| b != b'.')
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    path.len() <= LONGEST && path.split('/').all(plain)
}

fn entries(plan: &List) -> impl Iterator<Item = &Entry> {
    plan.plan.iter().flat_map(|plan| &plan.entries)
}

/// Whether the plan in force names this build, in an entry that has weights.
fn names(plan: &List, build: &BuildName) -> bool {
    entries(plan)
        .filter(|entry| entry.hub != Hub::NoWeights)
        .flat_map(|entry| std::iter::once(&entry.original).chain(&entry.smaller))
        .any(|named| BuildName::from(named) == *build)
}

fn mark_of(key: &RowKey) -> RowKey {
    RowKey::new(DUE, key.key.clone())
}

/// The run the Schedule asked to have replaced, if it asked.
fn asked(view: &dyn View, key: &RowKey) -> Option<Id> {
    view.get(&mark_of(key))?.read_in_form().ok()
}

fn as_read(row: Option<&Row>) -> Expected {
    row.map_or(Expected::Absent, |row| Expected::Version(row.version()))
}

/// Files one reading, for the machine that made it. `direct` is false inside another body's call.
pub(crate) fn report(
    new: Evidence,
    cx: &ActContext,
    view: &dyn View,
    direct: bool,
) -> Result<Answer, Refusal> {
    if !direct || cx.actor != Holder::machine(new.machine) || cx.place != new.at_place {
        return refuse(
            WRONG_CALLER,
            "only the machine that read a copy reports it, at the copy's own place",
        );
    }
    new.check()?;
    // Proof is taken only of a build in the plan; a loss is taken whatever the plan says now. A
    // machine that is sent no plan cannot judge here: `copies` judges at every read.
    let plan = scoped_read(Read::default(), cx, view)?;
    if new.failed.is_none() && plan.plan.is_some() && !names(&plan, &new.build) {
        return refuse(NOT_IN_PLAN, "the plan in force here names no such build");
    }
    let key = new.key();
    let row = view.get(&key);
    let old: Option<Evidence> = row.as_ref().and_then(|row| row.read_in_form().ok());
    let now = cx.at.0;
    if new.ended > now || old.as_ref().is_some_and(|old| !new.follows(old, now)) {
        return refuse(
            OLD_RUN,
            "the run is not newer than the one that stands, or not over",
        );
    }
    let changed = old.as_ref() != Some(&new);
    let mut answer = Answer {
        output: encode(&Filed { changed }),
        ..Answer::default()
    };
    if changed {
        let draft = Draft::in_form(key.clone(), COPY, cx.place, &new).map_err(|_| unreadable())?;
        answer.batch = Batch::new()
            .expect(key.clone(), as_read(row.as_ref()))
            .put(draft);
    }
    // Every report, a repeat too, leaves the Schedule as the Setting now has it.
    Ok(match new.check_at(cap(cx, &VERIFY_EVERY)?) {
        _ if asked(view, &key) == Some(new.run) => answer,
        Some(at) => answer.arming(VERIFY, key, at),
        None => answer.disarming(VERIFY, key),
    })
}

/// The Schedule's act: marks a copy whose time has passed, once for each run.
pub(crate) fn ask_again(
    input: &[u8],
    cx: &ActContext,
    view: &dyn View,
    direct: bool,
) -> Result<Answer, Refusal> {
    if !direct || !cx.is_own_act_of(&PACK) {
        return refuse(
            WRONG_CALLER,
            "only the pack's Schedule asks for a copy to be read again",
        );
    }
    let key = armed_about(input)?;
    let evidence: Option<Evidence> = view
        .get(&key)
        .filter(|row| row.place == cx.place)
        .and_then(|row| row.read_in_form().ok());
    let every = cap(cx, &VERIFY_EVERY)?;
    let over = |e: &Evidence| e.check_at(every).is_some_and(|at| at <= cx.at);
    let Some(run) = evidence.filter(over).map(|e| e.run) else {
        return Ok(Answer::default());
    };
    if asked(view, &key) == Some(run) {
        return Ok(Answer::default());
    }
    let mark = mark_of(&key);
    let expected = as_read(view.get(&mark).as_ref());
    let draft = Draft::in_form(mark.clone(), DUE, cx.place, &run).map_err(|_| unreadable())?;
    Ok(Answer {
        batch: Batch::new().expect(mark, expected).put(draft),
        ..Answer::default()
    })
}

/// Where the copies of exactly this place stand, against the plan in force there.
pub(crate) fn copies(cx: &ActContext, view: &dyn View) -> Result<Copies, Refusal> {
    let every = cap(cx, &VERIFY_EVERY)?;
    let plan = scoped_read(Read::default(), cx, view)?;
    let found = |(key, row): (Vec<u8>, Row)| {
        let evidence: Evidence = row.read_in_form().ok()?;
        let key = RowKey::new(COPY, key);
        // A row counts only as the word of the machine it names, about a copy of this place.
        if row.stamp.who != evidence.machine || row.place != cx.place || key != evidence.key() {
            return None;
        }
        let over = evidence.check_at(every).is_some_and(|at| at <= cx.at);
        let due = every.is_some() && (over || asked(view, &key) == Some(evidence.run));
        Some(Found {
            standing: evidence.standing(),
            planned: names(&plan, &evidence.build),
            due,
            evidence,
        })
    };
    let copies: Vec<Found> = view
        .scan(&COPY, &encode(&cx.place))
        .into_iter()
        .filter_map(found)
        .collect();
    let mut wanted: Vec<BuildName> = Vec::new();
    for build in entries(&plan).filter_map(wanted_build).map(BuildName::from) {
        let proved = |c: &Found| c.standing >= Standing::Verified && c.evidence.build == build;
        if !wanted.contains(&build) && !copies.iter().any(proved) {
            wanted.push(build);
        }
    }
    Ok(Copies {
        plan: plan.plan.as_ref().map(|plan| plan.digest),
        verify_every_ms: every,
        verify_every: every.map_or_else(|| "not set".into(), |ms| format!("{ms} ms")),
        wanted,
        copies,
    })
}
