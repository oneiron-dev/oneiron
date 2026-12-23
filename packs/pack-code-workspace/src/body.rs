//! The body of the pack `workspace`: an area is a row; who holds it is the open try of its task, read from `tasks`
//! in each act (CHOICE[CWS-1]: no holder, fence number or clock of the pack's own); the folder is the filler's
//! through the port `workspace.form` (G38 for plain files). A row is read at the act's place and nowhere else: an
//! area out of reach reads as one that is not there.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, NextMove, Pin, PortCall, WorkTry, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::forms::{FolderFileRead, FolderFileRef, FolderFill, FolderFilled, FolderRow, FolderSave, FolderSaved};
use crate::forms::{AdoptArgs, AreaNamed, AreaRead, AreaRef, AreaRow, AreaState, ChangedRequest, ChangedSince, Dropped, HeldAreaRef, LayRequest, Laid, ListArgs, Lost, OpenArgs, ReadBackAnswer, ReadBackRequest, Saved, Salvaged};
use crate::leaned::{
    CODE_CHANGE_OPEN, CODE_READ, ChangeNamed, ChangeOpenArgs, CodeAt, CodeReadArgs, CodeReadWhat,
    TASKS_GET, TaskRef, TaskSeen,
};
use crate::{PACK, declaration, folder, keys, kinds, port, save_plan, verbs, words};

/// The purpose of an area's id: made from the act that opened it.
pub const AREA_ID: Purpose = Purpose::new("workspace.area.id");
/// The kind of a repository's row (the pack `code`): an area is written from it.
const REPOSITORY: Name = forms_code_history::kinds::REPOSITORY;
/// The text of every change a save opens: no word of the area's content.
const CHANGE_INTENT: &str = "the changed files of a work area";

pub fn body() -> WorkspaceBody {
    WorkspaceBody(declaration())
}

pub struct WorkspaceBody(Declaration);

impl CompiledBody for WorkspaceBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| invalid("no verb of this pack has that name"))?;
        let act = Act { decl: &self.0, cx, view, core };
        if name == &verbs::FILL {
            return act.fill(WorkTry::read(input)?);
        }
        let args = read_input(verb, &cx.place, input)?.args;
        match name {
            _ if name == &verbs::LIST => act.list(read(&args)?),
            _ if name == &verbs::READ => act.read(read(&args)?),
            _ if name == &verbs::OPEN => act.open(read(&args)?),
            _ if name == &verbs::ADOPT => act.adopt(read(&args)?),
            _ if name == &verbs::SAVE => act.save_or_close(read(&args)?, false),
            _ if name == &verbs::CLOSE => act.save_or_close(read(&args)?, true),
            _ if name == &verbs::DROP => act.drop_area(read(&args)?),
            _ if name == &verbs::FOLDER_FILL => act.folder_fill(read(&args)?),
            _ if name == &verbs::FOLDER_SAVE => act.folder_save(read(&args)?),
            _ if name == &verbs::FOLDER_READ => act.folder_read(read(&args)?),
            _ => act.salvage(),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| invalid("the arguments do not read as the verb's form"))
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn invalid(why: &str) -> Refusal {
    Refusal::new(words::INVALID, why)
}

fn not_there() -> Refusal {
    Refusal::new(words::NOT_THERE, "no such area is shown to this caller here")
}

fn answer<T: Serialize>(output: &T, batch: Batch, word: Option<Name>) -> Result<Answer, Refusal> {
    let answer = Answer { output: encode(output), batch, ..Answer::default() };
    Ok(match word {
        Some(word) => answer.ending_in(word),
        None => answer,
    })
}

/// A save that stopped keeps the area with the reason, and the unsaved paths of THIS save: `None` when it has no
/// fresh list, so a drop's receipt says `Lost::NotKnown` and never an older, shorter list.
pub(crate) fn keep(area: &mut AreaRow, why: &Name, unsaved: Option<Vec<String>>) {
    area.state = AreaState::Kept { why: why.as_str().to_owned() };
    area.unsaved = unsaved;
}

/// How a save ended. `Stopped`: the reason word, and the paths left unsaved as far as the filler named them; a
/// change it opened stays in the row, and a repeat goes on under it.
enum SaveEnd {
    Saved,
    Stopped { why: Name, unsaved: Option<Vec<String>> },
}

struct Act<'a> {
    decl: &'a Declaration,
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
}

impl Act<'_> {
    fn writer(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Human });
        WriteContext { writer, at: self.cx.at }
    }

    fn text(&self, key: &Name, default: &str) -> String {
        match self.cx.settings.get(key) {
            Some(Value::Text(text)) => text.clone(),
            _ => default.to_owned(),
        }
    }

    /// A row at `place` is in this act's reach: inside the call's place, or anywhere the view gives it for an act
    /// the core started for this pack itself (its job, its work).
    fn reaches(&self, place: &Place) -> bool {
        place.is_inside(&self.cx.place) || self.cx.is_own_act_of(&PACK)
    }

    /// The repository's row, shown to this act inside its reach.
    fn repository(&self, repository: Id) -> Option<Row> {
        self.view.get(&RowKey::by_id(TABLE_ENTITY, repository)).filter(|row| row.kind == REPOSITORY && self.reaches(&row.place))
    }

    /// An area's row and its stored body, shown to this act inside its place.
    fn area(&self, area: Id) -> Result<(Row, AreaRow), Refusal> {
        let row = self.view.get(&RowKey::by_id(kinds::AREA, area)).filter(|row| row.kind == kinds::AREA && self.reaches(&row.place)).ok_or_else(not_there)?;
        let body = row.read_in_form::<AreaRow>().map_err(|_| invalid("the area's row does not read as its form"))?;
        Ok((row, body))
    }

    /// The area's row written again (or first), FROM its repository's row, at that row's place; a row that stood
    /// is expected unchanged since this act read it, so two acts never both move one area.
    fn put(&self, row: &AreaRow, read: Option<&Row>) -> Result<Batch, Refusal> {
        let repository = self.repository(row.repository).ok_or_else(not_there)?;
        let key = RowKey::by_id(kinds::AREA, row.area);
        let draft = Draft::in_form(key.clone(), kinds::AREA, repository.place, row).map_err(|_| invalid("the area's row"))?;
        let kind = self.decl.kinds.iter().find(|kind| kind.name == kinds::AREA).expect("the area's kind");
        let batch = self.core.memory().put_table_row(self.view, kind, &self.writer(), draft, &[RowKey::by_id(TABLE_ENTITY, row.repository)])?;
        Ok(match read {
            Some(read) => batch.expect(key, Expected::Version(read.version())),
            None => batch,
        })
    }

    /// The open try of `task` and its holder, as `tasks` reads them in this act. `None`: the task is not read
    /// (not shown, not at the place); `Some(None)`: it has no open try. A verb of `tasks` acts at the call's
    /// place: a person's act names none; the pack's own job names the place of the area's row it read (`at`).
    fn open_try(&self, task: Id, at: Option<Place>) -> Option<Option<(Id, Id)>> {
        let frame = ActInput { place: at, args: encode(&TaskRef { task }), ..ActInput::default() };
        match self.core.call_verb(&TASKS_GET, &encode(&frame)) {
            InnerCall::Done(bytes) => postcard::take_from_bytes::<TaskSeen>(&bytes).ok().map(|(seen, _)| seen.holder.zip(seen.attempt)),
            _ => None,
        }
    }

    /// The caller holds the area as the try it names: that try is the area's, it is its task's open try, and the
    /// caller holds it. NEED[CWS-N2]: the try is the caller's word; the act's context names none.
    fn caller_holds(&self, area: &AreaRow, acting_as: Id) -> Result<(), Refusal> {
        match self.open_try(area.task, None) {
            Some(Some((holder, attempt))) if holder == self.cx.actor.id && attempt == area.held_by_try && acting_as == attempt => Ok(()),
            _ => Err(Refusal::new(words::HELD_BY_ANOTHER, "the area is held by another try: only the holder of the open try it names, acting as that try, may save or close it")),
        }
    }

    /// The filler of the area's form: plain files are this pack's (G38), a git checkout `git-bridge`'s.
    fn filler(form: &str) -> Name {
        if form == keys::FORM_GIT { port::FILLER_GIT } else { port::FILLER_FILES }
    }

    fn call_filler<R: Serialize, A: DeserializeOwned>(&self, area: &AreaRow, operation: Name, request: &R) -> Result<A, Refusal> {
        let bytes = self.core.call_port(&PortCall::new(port::FORM, operation).filled_by(Self::filler(&area.form)), &encode(request), None).answered()?;
        postcard::from_bytes(&bytes).map_err(|_| Refusal::new(words::SAVE_FAILED, "the filler's answer does not read as the port's form"))
    }

    fn list(&self, a: ListArgs) -> Result<Answer, Refusal> {
        if self.repository(a.repository).is_none() {
            return answer(&Vec::<AreaRow>::new(), Batch::new(), None);
        }
        let areas: Vec<AreaRow> = self.view.scan(&kinds::AREA, &[]).into_iter().filter(|(_, row)| row.kind == kinds::AREA && row.place.is_inside(&self.cx.place)).filter_map(|(_, row)| row.read_in_form::<AreaRow>().ok()).filter(|area| area.repository == a.repository).collect();
        answer(&areas, Batch::new(), None)
    }

    fn read(&self, a: AreaRef) -> Result<Answer, Refusal> {
        let (_, area) = self.area(a.area)?;
        let changed = self.call_filler::<_, ChangedSince>(&area, port::CHANGED, &ChangedRequest { area: area.area, repository: area.repository, since: area.commit }).ok();
        answer(&AreaRead { area, changed }, Batch::new(), None)
    }

    fn open(&self, a: OpenArgs) -> Result<Answer, Refusal> {
        let Some(repository) = self.repository(a.repository) else { return Err(not_there()) };
        // An area opens AT its repository's place (the brief: the place from the input, the repository's project):
        // `repository()` shows the row only inside the call's place, and this check keeps the call's place inside the
        // row's, so the two are one place. The job reads the task's try at the row's place (the Gate refuses its act
        // any other: `gate.outside_the_place`), and a task read here is at that place too.
        if !self.cx.place.is_inside(&repository.place) {
            return Err(Refusal::new(words::OUTSIDE_THE_REPOSITORY, "an area is opened at its repository's place, so that its task is read at that place too"));
        }
        let Some(Some((holder, attempt))) = self.open_try(a.task, None) else { return Err(Refusal::new(words::NO_OPEN_TRY, "an area is opened for an open try of the task, by its holder: the task has none here")) };
        if holder != self.cx.actor.id {
            return Err(Refusal::new(words::NO_OPEN_TRY, "an area is opened by the holder of the task's open try: the caller does not hold it"));
        }
        // The commit is one of the repository's and the caller may read it: `code` reads its tree in THIS act. `code`
        // offers no read of a commit alone (`ReadWhat` is a tree, a file, conflicts or symbols): this reads every
        // manifest of the commit's tree and carries the tree as the inner answer (its cost: NOTES.md).
        let tree = ActInput { place: Some(self.cx.place), args: encode(&CodeReadArgs { repository: a.repository, at: CodeAt::Commit(a.commit), what: CodeReadWhat::Tree }), ..ActInput::default() };
        if !matches!(self.core.call_verb(&CODE_READ, &encode(&tree)), InnerCall::Done(_)) {
            return Err(Refusal::new(words::NOT_THERE, "no such commit of this repository is shown to this caller"));
        }
        // Each open is a fresh area (old `CV/run.rs`: a fresh id and a fresh private folder for every run).
        let area = Id::of(AREA_ID, &[&self.cx.act.to_stored()]);
        let row = AreaRow { area, repository: a.repository, commit: a.commit, form: self.text(&keys::FORM, keys::FORM_FILES), task: a.task, held_by_try: attempt, went_on_from: None, state: AreaState::Filling, change: None, saved: Vec::new(), unsaved: None, opened_at: self.cx.at, machine: None };
        let lay = LayRequest { area, repository: a.repository, commit: a.commit, holder: self.cx.actor.id };
        Ok(answer(&AreaNamed { area }, self.put(&row, None)?, Some(words::OPENED))?.enqueuing(verbs::FILL, &area.to_stored(), encode(&lay)))
    }

    /// The fill, owed work of the pack's own: the area's filler lays the version. A refusal leaves the area
    /// filling (it may hold part of a version: uncertain, never assumed empty) and gives the work up with its word.
    fn fill(&self, work: WorkTry) -> Result<Answer, Refusal> {
        let lay: LayRequest = read(&work.bytes)?;
        let (read, mut area) = self.area(lay.area)?;
        if area.state != AreaState::Filling {
            return answer(&Laid { files: 0, bytes: 0 }, Batch::new(), None);
        }
        match self.call_filler::<_, Laid>(&area, port::LAY, &lay) {
            Ok(laid) => {
                area.state = AreaState::Ready;
                answer(&laid, self.put(&area, Some(&read))?, Some(words::FILLED))
            }
            Err(refused) => Ok(answer(&Laid { files: 0, bytes: 0 }, Batch::new(), None)?.then(NextMove::GiveUp { word: refused.word })),
        }
    }

    fn adopt(&self, a: AdoptArgs) -> Result<Answer, Refusal> {
        let (read, mut area) = self.area(a.area)?;
        if area.task != a.task {
            return Err(invalid("an area is taken over only for the task it was opened for"));
        }
        if !matches!(area.state, AreaState::Kept { .. }) {
            return Err(invalid("only a kept area is taken over: its try has ended and it was not deleted"));
        }
        let Some(Some((holder, attempt))) = self.open_try(a.task, None) else { return Err(Refusal::new(words::NO_OPEN_TRY, "a kept area is taken by an open try of its task: the task has none here")) };
        if holder != self.cx.actor.id || attempt == area.held_by_try || a.acting_as != attempt {
            return Err(Refusal::new(words::NO_OPEN_TRY, "a kept area is taken by the holder of a NEW open try of its task"));
        }
        area.went_on_from = Some(area.held_by_try);
        area.held_by_try = attempt;
        area.state = if area.change.is_some() { AreaState::Saving } else { AreaState::Ready };
        answer(&AreaNamed { area: area.area }, self.put(&area, Some(&read))?, Some(words::ADOPTED))
    }

    /// The save, by the holder: the filler names what changed since the commit the area was opened at; the paths
    /// not yet saved are read back and written as forks under the area's ONE change. `close` then ends the area.
    fn save_or_close(&self, a: HeldAreaRef, close: bool) -> Result<Answer, Refusal> {
        let (read, mut area) = self.area(a.area)?;
        if matches!(area.state, AreaState::Closed | AreaState::Dropped) {
            return Err(invalid("the area has ended"));
        }
        self.caller_holds(&area, a.acting_as)?;
        let (batch, word) = self.end_or_keep(&read, &mut area, close)?;
        if close {
            answer(&AreaNamed { area: area.area }, batch, Some(word))
        } else {
            answer(&Saved { area: area.area, change: area.change, files: area.saved.len() as u64 }, batch, Some(word))
        }
    }

    /// One save of `area`, its row written: closed after a whole save when `close`, kept with the reason when the
    /// save stopped; a save that is not a close leaves it ready.
    fn end_or_keep(&self, read: &Row, area: &mut AreaRow, close: bool) -> Result<(Batch, Name), Refusal> {
        let word = match self.save(area) {
            SaveEnd::Saved if close => {
                area.state = AreaState::Closed;
                words::CLOSED
            }
            SaveEnd::Saved => {
                area.state = AreaState::Ready;
                words::SAVED
            }
            SaveEnd::Stopped { why, unsaved } => {
                keep(area, &why, unsaved);
                words::KEPT
            }
        };
        Ok((self.put(area, Some(read))?, word))
    }

    fn save(&self, area: &mut AreaRow) -> SaveEnd {
        let asked = ChangedRequest { area: area.area, repository: area.repository, since: area.commit };
        let changed = match self.call_filler::<_, ChangedSince>(area, port::CHANGED, &asked) {
            Ok(changed) => changed,
            Err(refused) => return SaveEnd::Stopped { why: refused.word, unsaved: None },
        };
        // An uncertain folder is kept, never assumed clean (CWS-I1; FIX 8654).
        if !changed.certain {
            return SaveEnd::Stopped { why: words::SAVE_FAILED, unsaved: None };
        }
        // A filler that names a path outside the repository is not believed: the area is kept, not saved.
        let Ok(plan) = save_plan::plan(&changed.paths, &area.saved) else { return SaveEnd::Stopped { why: words::SAVE_FAILED, unsaved: None } };
        if plan.is_empty() {
            area.unsaved = None;
            return SaveEnd::Saved;
        }
        // The ONE change every save of this area writes under: a repeat names the same change once the area's row
        // holds it. NEED[CWS-N3]: the change is opened by an inner act the Gate applies apart from the area's row; when
        // the outer batch fails, the next save opens a second change for the same area, and a save after the change
        // was withdrawn goes on under it (no read of a change's state).
        if area.change.is_none() {
            let frame = ActInput { place: Some(self.cx.place), args: encode(&ChangeOpenArgs { repository: area.repository, base: area.commit, intent: CHANGE_INTENT.to_owned() }), ..ActInput::default() };
            match self.core.call_verb(&CODE_CHANGE_OPEN, &encode(&frame)) {
                InnerCall::Done(bytes) => match read::<ChangeNamed>(&bytes) {
                    Ok(named) => area.change = Some(named.change),
                    Err(_) => return SaveEnd::Stopped { why: words::SAVE_FAILED, unsaved: Some(plan.unsaved()) },
                },
                InnerCall::Refused(refused) => return SaveEnd::Stopped { why: refused.word, unsaved: Some(plan.unsaved()) },
                // Held, or applied before and not at hand: the change's id is not in this act's hands.
                _ => return SaveEnd::Stopped { why: words::SAVE_FAILED, unsaved: Some(plan.unsaved()) },
            }
            area.state = AreaState::Saving;
        }
        let _files: ReadBackAnswer = match self.call_filler(area, port::READ_BACK, &ReadBackRequest { area: area.area, paths: plan.read_back.clone() }) {
            Ok(files) => files,
            Err(refused) => return SaveEnd::Stopped { why: refused.word, unsaved: Some(plan.unsaved()) },
        };
        // NEED[G37]: a file of a repository is not a document of `document-editing` yet (`code`'s names: "Forks
        // under a change: G37"), so `documents.fork` has no entity to fork: the save stops here, half done, under
        // its change; a repeat goes on under the same change.
        SaveEnd::Stopped { why: words::SAVE_FAILED, unsaved: Some(plan.unsaved()) }
    }

    /// A folder area's row and its stored body, shown inside the call's place.
    fn folder_row(&self, area: Id) -> Result<(Row, FolderRow), Refusal> {
        let row = self.view.get(&RowKey::by_id(kinds::FOLDER, area)).filter(|row| row.kind == kinds::FOLDER && row.place.is_inside(&self.cx.place)).ok_or_else(not_there)?;
        let body = row.read_in_form::<FolderRow>().map_err(|_| invalid("the folder area's row does not read as its form"))?;
        Ok((row, body))
    }

    fn folder_draft(row: &FolderRow, place: Place) -> Result<Draft, Refusal> {
        Draft::in_form(RowKey::by_id(kinds::FOLDER, row.area), kinds::FOLDER, place, row).map_err(|_| invalid("the folder area's row"))
    }

    /// A folder is a row: the filler of plain files lays the seat's folder into a new area's row, at the call's place;
    /// the caller holds it.
    fn folder_fill(&self, a: FolderFill) -> Result<Answer, Refusal> {
        let (files, laid) = folder::lay(a.files)?;
        let area = Id::of(AREA_ID, &[&self.cx.act.to_stored()]);
        let row = FolderRow { area, holder: self.cx.actor.id, laid: files.clone(), files, saves: 0, filled_at: self.cx.at };
        answer(&FolderFilled { area, laid }, Batch::new().put(Self::folder_draft(&row, self.cx.place)?), Some(words::FILLED))
    }

    /// The holder's save: the folder as it stands now on the holder's disk; the paths that differ from the row are
    /// named and the row takes the folder whole. The row is expected unchanged since this act read it.
    fn folder_save(&self, a: FolderSave) -> Result<Answer, Refusal> {
        let (read, mut row) = self.folder_row(a.area)?;
        folder::holder_saves(row.holder, self.cx.actor.id)?;
        let (files, _) = folder::lay(a.files)?;
        let changed = folder::changed(&row.files, &files).paths;
        row.files = files;
        row.saves += 1;
        let batch = Batch::new().put(Self::folder_draft(&row, read.place)?).expect(RowKey::by_id(kinds::FOLDER, row.area), Expected::Version(read.version()));
        answer(&FolderSaved { area: row.area, changed, saves: row.saves }, batch, Some(words::SAVED))
    }

    /// One file of a folder area, as its row holds it, for whoever holds the power of this verb.
    fn folder_read(&self, a: FolderFileRef) -> Result<Answer, Refusal> {
        let (_, row) = self.folder_row(a.area)?;
        let file = folder::read_back(&row.files, &a.path).cloned().ok_or_else(|| Refusal::new(words::NOT_THERE, "no file of that path in the folder area"))?;
        let changed_since_fill = folder::read_back(&row.laid, &a.path) != Some(&file);
        answer(&FolderFileRead { area: row.area, file, changed_since_fill }, Batch::new(), None)
    }

    fn drop_area(&self, a: AreaRef) -> Result<Answer, Refusal> {
        let (read, mut area) = self.area(a.area)?;
        if !matches!(area.state, AreaState::Kept { .. }) {
            return Err(invalid("only a kept area is dropped: close an area its try still holds"));
        }
        let lost = area.unsaved.clone().map_or(Lost::NotKnown, Lost::Paths);
        area.state = AreaState::Dropped;
        // NEED[G38]: the folder itself is the Store's; its delete goes with this row once a folder is a row's.
        answer(&Dropped { area: area.area, lost }, self.put(&area, Some(&read))?, Some(words::DROPPED))
    }

    /// The job: every area whose try is no longer open is saved and closed, or kept with the reason. A kept, closed
    /// or dropped area is not touched: no move of the pack's own deletes a kept area. Called by hand, it reaches
    /// only the areas of the call's place that the caller is shown.
    fn salvage(&self) -> Result<Answer, Refusal> {
        let mut batch = Batch::new();
        let mut counted = Salvaged::default();
        let at_end_keep = self.text(&keys::AT_END, keys::AT_END_SAVE_THEN_DELETE) == keys::AT_END_KEEP;
        let own = self.cx.is_own_act_of(&PACK);
        for (_, read) in self.view.scan(&kinds::AREA, &[]) {
            if read.kind != kinds::AREA || !self.reaches(&read.place) {
                continue;
            }
            let Ok(mut area) = read.read_in_form::<AreaRow>() else { continue };
            if !matches!(area.state, AreaState::Filling | AreaState::Ready | AreaState::Saving) {
                continue;
            }
            // A verb of `tasks` acts at the call's place: only the pack's own act names the area's place; a call by
            // hand names none (a person's frame that names one is refused).
            let keep_why = match self.open_try(area.task, own.then_some(read.place)) {
                Some(Some((_, attempt))) if attempt == area.held_by_try => continue,
                // Called by hand and the task is not read: the caller cannot tell, and leaves the area as it is.
                None if !own => continue,
                // The job does not read the task (erased, or out of its reach): nobody can hold the area again, so
                // it is kept, unsaved and not deleted, for a drop or an adopt; never left filling or ready for ever.
                None => Some(words::NO_OPEN_TRY),
                Some(_) if at_end_keep => Some(keys::AT_END),
                Some(_) => None,
            };
            // One area whose row cannot be written (its repository no longer shown) is left for the next run: it
            // never refuses the whole job, which would stop the salvage of every other area at every run.
            let ended = match keep_why {
                Some(why) => {
                    keep(&mut area, &why, None);
                    self.put(&area, Some(&read)).map(|put| (put, words::KEPT))
                }
                None => self.end_or_keep(&read, &mut area, true),
            };
            let Ok((put, word)) = ended else { continue };
            batch = batch.and(put);
            if word == words::CLOSED { counted.closed += 1 } else { counted.kept += 1 }
        }
        answer(&counted, batch, None)
    }
}
