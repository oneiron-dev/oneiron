//! The body of the pack `git`: the refs read through the caller's view, the ref moves of a push in one batch that
//! expects the origin's number and each ref as it was read, the origin's move, and a kept commit. Every row is
//! written FROM the repository's row (`code.repository`) and read at the act's place: a repository out of reach
//! reads as one that is not there.

use std::collections::BTreeMap;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::forms::{KeepArgs, KeepRow, Kept, OriginMoveArgs, OriginMoved, OriginRow, PushArgs, Pushed, RefRow, RefsArgs, RefsSeen};
use crate::push_ref_requests::parse_git_oid;
use crate::ref_landing_rules::{RefLandingRefusal, check_origin, check_ref_moves, ids_here};
use crate::{PACK, declaration, kinds, leaned, verbs, words};

pub fn body() -> GitBody {
    GitBody(declaration())
}

pub struct GitBody(Declaration);

impl CompiledBody for GitBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| invalid("no verb of this pack has that name"))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let act = Act { decl: &self.0, cx, view, core };
        match name {
            _ if name == &verbs::REFS => act.refs(read(&args)?),
            _ if name == &verbs::PUSH => act.push(read(&args)?),
            _ if name == &verbs::ORIGIN_MOVE => act.origin_move(read(&args)?),
            _ => act.keep(read(&args)?),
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
    Refusal::new(words::NOT_THERE, "no such repository is shown to this caller here")
}

fn answer<T: Serialize>(output: &T, batch: Batch, word: Option<Name>) -> Answer {
    let answer = Answer { output: encode(output), batch, ..Answer::default() };
    match word {
        Some(word) => answer.ending_in(word),
        None => answer,
    }
}

/// The refusal of a push's ref rules, in the pack's words. The bounded reasons are git's names, printable.
fn landing_refusal(refusal: RefLandingRefusal) -> Refusal {
    match refusal {
        RefLandingRefusal::NotOriginHere { expected, number: Some(number) } => Refusal::new(words::NOT_ORIGIN_HERE, &format!("the push expects origin number {expected}; the repository's origin is number {number} (it moved)")),
        RefLandingRefusal::NotOriginHere { .. } => Refusal::new(words::NOT_ORIGIN_HERE, "the repository has no origin: the Owner sets one with git.origin.move"),
        RefLandingRefusal::Unlandable(reasons) => Refusal::new(words::REF_REFUSED, &reasons.join("; ")),
        RefLandingRefusal::NotAnId { .. } => Refusal::new(words::INVALID, "a move names an id that is not 40 lower-case hex characters, or the null id"),
        RefLandingRefusal::RefMoved { .. } => Refusal::new(words::REF_MOVED, "a ref was moved by another push since this one read it"),
        RefLandingRefusal::ObjectNotHere { .. } => Refusal::new(words::REF_REFUSED, "a move names a commit whose objects are not here; a push's pack is not taken by this build"),
    }
}

/// The key prefix of a repository's rows of one table: its stored id, then `/`.
fn under(repository: Id) -> Vec<u8> {
    let mut key = repository.to_stored().to_vec();
    key.push(b'/');
    key
}

/// The purpose of a ref row's key part: a fingerprint of the repository and the ref's name.
pub const REF_KEY: Purpose = Purpose::new("git.ref.key");
/// The purpose of a keep row's key part: a fingerprint of the repository and the kept id.
pub const KEEP_KEY: Purpose = Purpose::new("git.keep.key");

/// A row's key: the repository's prefix, then a fingerprint of what names the row. Never the name itself: a key
/// outlives the row's erase in the erase mark and in the receipt lines, and a ref's name is the pusher's words.
fn key_under(table: Name, purpose: Purpose, repository: Id, last: &str) -> RowKey {
    let mut key = under(repository);
    key.extend_from_slice(&Id::of(purpose, &[&repository.to_stored(), last.as_bytes()]).to_stored());
    RowKey::new(table, key)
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

    /// A row at `place` is in this act's reach: inside the call's place. No job of this build runs as the pack's own
    /// act; `is_own_act_of` keeps that door for the jobs to come.
    fn reaches(&self, place: &Place) -> bool {
        place.is_inside(&self.cx.place) || self.cx.is_own_act_of(&PACK)
    }

    /// The repository's row, shown to this act inside its reach.
    fn repository(&self, repository: Id) -> Result<Row, Refusal> {
        self.view.get(&RowKey::by_id(TABLE_ENTITY, repository)).filter(|row| row.kind == leaned::CODE_REPOSITORY && self.reaches(&row.place)).ok_or_else(not_there)
    }

    /// The rows of one table of the repository the view gives, each with its stored body.
    fn rows_of<T: DeserializeOwned + Serialize>(&self, table: &Name, repository: Id) -> Result<Vec<(Row, T)>, Refusal> {
        self.view.scan(table, &under(repository)).into_iter().filter(|(_, row)| &row.kind == table && self.reaches(&row.place)).map(|(_, row)| {
            let body = row.read_in_form::<T>().map_err(|_| invalid("a row of the pack does not read as its form"))?;
            Ok((row, body))
        }).collect()
    }

    fn origin(&self, repository: Id) -> Result<Option<(Row, OriginRow)>, Refusal> {
        match self.view.get(&RowKey::by_id(kinds::ORIGIN, repository)).filter(|row| row.kind == kinds::ORIGIN && self.reaches(&row.place)) {
            Some(row) => Ok(Some((row.clone(), row.read_in_form::<OriginRow>().map_err(|_| invalid("the origin's row"))?))),
            None => Ok(None),
        }
    }

    /// One row of the pack written FROM the repository's row, at its place.
    fn put<T: Serialize>(&self, kind: &Name, key: RowKey, repository: &Row, repository_id: Id, body: &T) -> Result<Batch, Refusal> {
        let draft = Draft::in_form(key, kind.clone(), repository.place.clone(), body).map_err(|_| invalid("a row of the pack"))?;
        let decl = self.decl.kinds.iter().find(|decl| &decl.name == kind).expect("a declared kind");
        self.core.memory().put_table_row(self.view, decl, &self.writer(), draft, &[RowKey::by_id(TABLE_ENTITY, repository_id)])
    }

    /// `git.refs`: the origin and every ref of the repository the caller is shown. A caller not shown the
    /// repository gets `git.not_there`, never an empty list that says it has no refs.
    fn refs(&self, args: RefsArgs) -> Result<Answer, Refusal> {
        self.repository(args.repository)?;
        let origin = self.origin(args.repository)?.map(|(_, origin)| origin);
        let refs = self.rows_of::<RefRow>(&kinds::REF, args.repository)?.into_iter().map(|(_, row)| row).collect();
        Ok(answer(&RefsSeen { origin, refs }, Batch::new(), None))
    }

    /// `git.push`: the moves land whole in one batch or not at all. The batch expects the origin row and every moved
    /// ref row as this act read them (a new name: still absent), so a push that raced another on a ref it moves, or
    /// an origin that moved, lands nothing.
    fn push(&self, args: PushArgs) -> Result<Answer, Refusal> {
        let repository = self.repository(args.repository)?;
        let origin = self.origin(args.repository)?;
        check_origin(origin.as_ref().map(|(_, origin)| origin), args.expect_origin).map_err(landing_refusal)?;
        let refs = self.rows_of::<RefRow>(&kinds::REF, args.repository)?;
        let kept = self.rows_of::<KeepRow>(&kinds::KEEP, args.repository)?;
        let current: BTreeMap<String, String> = refs.iter().map(|(_, row)| (row.name.clone(), row.oid.clone())).collect();
        let here = ids_here(current.values(), kept.iter().map(|(_, row)| &row.oid));
        let landing = check_ref_moves(&args.moves, &current, &here).map_err(landing_refusal)?;
        let (origin_row, _) = origin.expect("checked above");
        let mut batch = Batch::new().expect(RowKey::by_id(kinds::ORIGIN, args.repository), Expected::Version(origin_row.version()));
        for update in &landing {
            let key = key_under(kinds::REF, REF_KEY, args.repository, &update.name);
            // A ref that stood is expected unchanged; one that did not is expected still absent, so two pushes that
            // create one name never both land.
            let expected = match refs.iter().find(|(_, row)| row.name == update.name) {
                Some((row, _)) => Expected::Version(row.version()),
                None => Expected::Absent,
            };
            batch = batch.expect(key.clone(), expected);
            batch = match &update.new_oid {
                Some(oid) => batch.and(self.put(&kinds::REF, key, &repository, args.repository, &RefRow { name: update.name.clone(), oid: oid.clone() })?),
                None => batch.delete(key),
            };
        }
        let moved = u32::try_from(landing.len()).unwrap_or(u32::MAX);
        Ok(answer(&Pushed { moved }, batch, Some(words::PUSHED)))
    }

    /// `git.origin.move`: the origin row names the machine and a number one above the last; the first move sets
    /// number 1. The batch expects the row as read, so two moves never both land on one number.
    fn origin_move(&self, args: OriginMoveArgs) -> Result<Answer, Refusal> {
        let repository = self.repository(args.repository)?;
        let key = RowKey::by_id(kinds::ORIGIN, args.repository);
        let (number, expected) = match self.origin(args.repository)? {
            Some((row, origin)) => (origin.number.checked_add(1).ok_or_else(|| invalid("the origin's number is at its end"))?, Expected::Version(row.version())),
            None => (1, Expected::Absent),
        };
        let row = OriginRow { repository: args.repository, machine: args.machine, number };
        let batch = self.put(&kinds::ORIGIN, key.clone(), &repository, args.repository, &row)?.expect(key, expected);
        Ok(answer(&OriginMoved { number }, batch, Some(words::ORIGIN_MOVED)))
    }

    /// `git.keep`: a commit the vault still needs, kept under a row keyed by the repository and the id. A second keep
    /// of the same id writes nothing.
    fn keep(&self, args: KeepArgs) -> Result<Answer, Refusal> {
        let repository = self.repository(args.repository)?;
        let oid = parse_git_oid(&args.oid).map_err(|_| invalid("the kept id is not 40 lower-case hex characters, or is the null id"))?;
        let key = key_under(kinds::KEEP, KEEP_KEY, args.repository, &oid);
        if self.view.get(&key).is_some_and(|row| row.kind == kinds::KEEP && self.reaches(&row.place)) {
            return Ok(answer(&Kept { created: false }, Batch::new(), None));
        }
        let batch = self.put(&kinds::KEEP, key.clone(), &repository, args.repository, &KeepRow { oid, needed_by: args.needed_by })?.expect(key, Expected::Absent);
        Ok(answer(&Kept { created: true }, batch, Some(words::KEPT)))
    }
}
