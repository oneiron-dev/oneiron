//! The body of the pack `git`: the refs read through the caller's view, the ref moves of a push in one batch that
//! expects the origin's number and each ref as it was read (a rewrite or a delete only through the verb that asks),
//! the origin's move, and the large files. Every row is
//! written FROM the repository's row (`code.repository`) and read at the act's place: a repository out of reach
//! reads as one that is not there.

use std::collections::BTreeMap;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::forms::{
    KeepRow, LfsBytes, LfsGetArgs, LfsPut, LfsPutArgs, LfsRow, LfsVerified, LfsVerifyArgs,
    OriginMoveArgs, OriginMoved, OriginRow, PushArgs, Pushed, RefRow, RefsArgs, RefsSeen,
};
use crate::lfs_batch_wire::{LfsOid, check_lfs_digest};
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

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        if name != &verbs::ORIGIN_MOVE {
            return Ok(core_pack_api::PowerRequirement::ordinary());
        }
        let verb = self
            .0
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(|| invalid("no verb of this pack has that name"))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let _: OriginMoveArgs = postcard::from_bytes(&args)
            .map_err(|_| invalid("the arguments do not read as the verb's form"))?;
        if pick.called_by_a_body() {
            return Err(Refusal::new(
                words::NOT_THE_OWNER,
                "moving a repository's origin requires a direct call with origin-move authority",
            ));
        }
        Ok(core_pack_api::PowerRequirement::act_power())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .0
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| invalid("no verb of this pack has that name"))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let act = Act {
            decl: &self.0,
            cx,
            view,
            core,
        };
        match name {
            _ if name == &verbs::REFS => act.refs(read(&args)?),
            _ if name == &verbs::PUSH => act.push(read(&args)?, false),
            _ if name == &verbs::PUSH_FORCE => act.push(read(&args)?, true),
            _ if name == &verbs::ORIGIN_MOVE => act.origin_move(read(&args)?),
            _ if name == &verbs::LFS_PUT => act.lfs_put(read(&args)?),
            _ if name == &verbs::LFS_GET => act.lfs_get(read(&args)?),
            _ if name == &verbs::LFS_VERIFY => act.lfs_verify(read(&args)?),
            _ if name == &verbs::WORKTREE => crate::worktree::make(cx, view, core, read(&args)?),
            _ if name == &verbs::WORKTREE_READ => crate::worktree::read(view, read(&args)?),
            _ if name == &verbs::WORKTREE_OUTCOME => crate::worktree::outcome(view, read(&args)?),
            _ => Err(invalid("this build has no body for that verb")),
        }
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
    Refusal::new(
        words::NOT_THERE,
        "no such repository is shown to this caller here",
    )
}

fn answer<T: Serialize>(output: &T, batch: Batch, word: Option<Name>) -> Answer {
    let answer = Answer {
        output: encode(output),
        batch,
        ..Answer::default()
    };
    match word {
        Some(word) => answer.ending_in(word),
        None => answer,
    }
}

/// The refusal of a push's ref rules, in the pack's words. The bounded reasons are git's names, printable.
fn landing_refusal(refusal: RefLandingRefusal) -> Refusal {
    match refusal {
        // The number is git.refs' to tell: a holder of git.push alone learns only that the origin moved.
        RefLandingRefusal::NotOriginHere {
            number: Some(_), ..
        } => Refusal::new(
            words::NOT_ORIGIN_HERE,
            "the push expects an origin number that is not the repository's (the origin moved)",
        ),
        RefLandingRefusal::NotOriginHere { number: None, .. } => Refusal::new(
            words::NOT_ORIGIN_HERE,
            "the repository has no origin: the Owner sets one with git.origin.move",
        ),
        RefLandingRefusal::Unlandable(reasons) => {
            Refusal::new(words::REF_REFUSED, &reasons.join("; "))
        }
        RefLandingRefusal::NotAnId { .. } => Refusal::new(
            words::INVALID,
            "a move names an id that is not 40 lower-case hex characters, or the null id",
        ),
        RefLandingRefusal::RefMoved { .. } => Refusal::new(
            words::REF_MOVED,
            "a ref was moved by another push since this one read it",
        ),
        RefLandingRefusal::ObjectNotHere { .. } => Refusal::new(
            words::REF_REFUSED,
            "a move names a commit whose objects are not here; a push's pack is not taken by this build",
        ),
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
/// The purpose of a large file row's key part: a fingerprint of the repository and git's id of the file.
pub const LFS_KEY: Purpose = Purpose::new("git.lfs.key");

/// A row's key: the repository's prefix, then a fingerprint of what names the row. Never the name itself: a key
/// outlives the row's erase in the erase mark and in the receipt lines, and a ref's name is the pusher's words.
fn key_under(table: Name, purpose: Purpose, repository: Id, last: &str) -> RowKey {
    let mut key = under(repository);
    key.extend_from_slice(
        &Id::of(purpose, &[&repository.to_stored(), last.as_bytes()]).to_stored(),
    );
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
        let writer = self.core.memory().writer().unwrap_or(Writer {
            id: self.cx.actor.id,
            class: WriterClass::Human,
        });
        WriteContext {
            writer,
            at: self.cx.at,
        }
    }

    /// A row at `place` is in this act's reach: inside the call's place. No job of this build runs as the pack's own
    /// act; `is_own_act_of` keeps that door for the jobs to come.
    fn reaches(&self, place: &Place) -> bool {
        place.is_inside(&self.cx.place) || self.cx.is_own_act_of(&PACK)
    }

    /// The repository's row, shown to this act inside its reach.
    fn repository(&self, repository: Id) -> Result<Row, Refusal> {
        self.view
            .get(&RowKey::by_id(TABLE_ENTITY, repository))
            .filter(|row| row.kind == leaned::CODE_REPOSITORY && self.reaches(&row.place))
            .ok_or_else(not_there)
    }

    /// The rows of one table of the repository the view gives, each with its stored body.
    fn rows_of<T: DeserializeOwned + Serialize>(
        &self,
        table: &Name,
        repository: Id,
    ) -> Result<Vec<(Row, T)>, Refusal> {
        self.view
            .scan(table, &under(repository))
            .into_iter()
            .filter(|(_, row)| &row.kind == table && self.reaches(&row.place))
            .map(|(_, row)| {
                let body = row
                    .read_in_form::<T>()
                    .map_err(|_| invalid("a row of the pack does not read as its form"))?;
                Ok((row, body))
            })
            .collect()
    }

    fn origin(&self, repository: Id) -> Result<Option<(Row, OriginRow)>, Refusal> {
        match self
            .view
            .get(&RowKey::by_id(kinds::ORIGIN, repository))
            .filter(|row| row.kind == kinds::ORIGIN && self.reaches(&row.place))
        {
            Some(row) => Ok(Some((
                row.clone(),
                row.read_in_form::<OriginRow>()
                    .map_err(|_| invalid("the origin's row"))?,
            ))),
            None => Ok(None),
        }
    }

    /// One row of the pack written FROM the repository's row, at its place.
    fn put<T: Serialize>(
        &self,
        kind: &Name,
        key: RowKey,
        repository: &Row,
        repository_id: Id,
        body: &T,
    ) -> Result<Batch, Refusal> {
        let draft = Draft::in_form(key, kind.clone(), repository.place.clone(), body)
            .map_err(|_| invalid("a row of the pack"))?;
        let decl = self
            .decl
            .kinds
            .iter()
            .find(|decl| &decl.name == kind)
            .expect("a declared kind");
        self.core.memory().put_table_row(
            self.view,
            decl,
            &self.writer(),
            draft,
            &[RowKey::by_id(TABLE_ENTITY, repository_id)],
        )
    }

    /// `git.refs`: the origin and every ref of the repository the caller is shown. A caller not shown the
    /// repository gets `git.not_there`, never an empty list that says it has no refs.
    fn refs(&self, args: RefsArgs) -> Result<Answer, Refusal> {
        self.repository(args.repository)?;
        let origin = self.origin(args.repository)?.map(|(_, origin)| origin);
        let refs = self
            .rows_of::<RefRow>(&kinds::REF, args.repository)?
            .into_iter()
            .map(|(_, row)| row)
            .collect();
        Ok(answer(&RefsSeen { origin, refs }, Batch::new(), None))
    }

    /// `git.push` and `git.push.force`: the moves land whole in one batch or not at all. The batch expects the origin
    /// row and every moved ref row as this act read them (a new name: still absent), so a push that raced another on
    /// a ref it moves, or an origin that moved, lands nothing. `git.push` by anyone but the Owner takes creates only,
    /// decided from the input before anything is read: a move that names an old id or no new id may rewrite or delete
    /// (no commit graph here tells a fast-forward), so it goes through `git.push.force`, whose guarded effect asks.
    /// The Owner's own direct `git.push` moves and deletes standing refs as they are.
    fn push(&self, args: PushArgs, forced: bool) -> Result<Answer, Refusal> {
        // The Owner is sovereign in his own vault (PAGE point 7): his own direct `git.push` moves or deletes a
        // standing ref with no forcing verb and no confirm. Anyone else's move goes through `git.push.force`.
        let owners_own =
            self.cx.actor_is_owner(&self.core.owners()?) && !self.core.called_by_a_body();
        if !forced
            && !owners_own
            && args
                .moves
                .iter()
                .any(|update| update.old_oid.is_some() || update.new_oid.is_none())
        {
            return Err(Refusal::new(
                words::NEEDS_PUSH_FORCE,
                "a move of a standing ref or a delete may rewrite history: git.push.force carries it, and asks first",
            ));
        }
        let repository = self.repository(args.repository)?;
        let origin = self.origin(args.repository)?;
        check_origin(
            origin.as_ref().map(|(_, origin)| origin),
            args.expect_origin,
        )
        .map_err(landing_refusal)?;
        let refs = self.rows_of::<RefRow>(&kinds::REF, args.repository)?;
        let kept = self.rows_of::<KeepRow>(&kinds::KEEP, args.repository)?;
        let current: BTreeMap<String, String> = refs
            .iter()
            .map(|(_, row)| (row.name.clone(), row.oid.clone()))
            .collect();
        let here = ids_here(current.values(), kept.iter().map(|(_, row)| &row.oid));
        let landing = check_ref_moves(&args.moves, &current, &here).map_err(landing_refusal)?;
        let (origin_row, _) = origin.expect("checked above");
        let mut batch = Batch::new().expect(
            RowKey::by_id(kinds::ORIGIN, args.repository),
            Expected::Version(origin_row.version()),
        );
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
                Some(oid) => batch.and(self.put(
                    &kinds::REF,
                    key,
                    &repository,
                    args.repository,
                    &RefRow {
                        name: update.name.clone(),
                        oid: oid.clone(),
                    },
                )?),
                None => batch.delete(key),
            };
        }
        let moved = u32::try_from(landing.len()).unwrap_or(u32::MAX);
        Ok(answer(&Pushed { moved }, batch, Some(words::PUSHED)))
    }

    /// `git.origin.move`, the Owner's act: the origin row names the machine and a number one above the last; the
    /// first move sets number 1. The batch expects the row as read, so two moves never both land on one number.
    /// Requires a direct call with Owner access (`Direct`, a named opening Grant, or the `owner_open` Setting).
    fn origin_move(&self, args: OriginMoveArgs) -> Result<Answer, Refusal> {
        if self.core.called_by_a_body() {
            return Err(Refusal::new(
                words::NOT_THE_OWNER,
                "moving a repository's origin requires a direct call with Owner access",
            ));
        }
        if !self.core.grant_basis().is_granted() {
            return Err(Refusal::new(
                words::NOT_THE_OWNER,
                "moving a repository's origin requires a direct call with origin-move authority",
            ));
        }
        let repository = self.repository(args.repository)?;
        let key = RowKey::by_id(kinds::ORIGIN, args.repository);
        let (number, expected) = match self.origin(args.repository)? {
            Some((row, origin)) => (
                origin
                    .number
                    .checked_add(1)
                    .ok_or_else(|| invalid("the origin's number is at its end"))?,
                Expected::Version(row.version()),
            ),
            None => (1, Expected::Absent),
        };
        let row = OriginRow {
            repository: args.repository,
            machine: args.machine,
            number,
        };
        let batch = self
            .put(
                &kinds::ORIGIN,
                key.clone(),
                &repository,
                args.repository,
                &row,
            )?
            .expect(key, expected);
        Ok(answer(
            &OriginMoved { number },
            batch,
            Some(words::ORIGIN_MOVED),
        ))
    }

    /// A large file's row of the repository, shown to this act, by git's id (64 lower-case hex).
    fn lfs_row(&self, repository: Id, oid: &str) -> Result<(RowKey, Option<LfsRow>), Refusal> {
        let oid = LfsOid::parse_hex(oid)
            .map_err(|_| invalid("a large file's id is 64 hex characters"))?
            .to_hex();
        let key = key_under(kinds::LFS, LFS_KEY, repository, &oid);
        let row = match self
            .view
            .get(&key)
            .filter(|row| row.kind == kinds::LFS && self.reaches(&row.place))
        {
            Some(row) => Some(
                row.read_in_form::<LfsRow>()
                    .map_err(|_| invalid("a large file's row"))?,
            ),
            None => None,
        };
        Ok((key, row))
    }

    /// `git.lfs.put`: the declared size first, then the SHA-256 (`check_lfs_digest`, one rule for every way a body
    /// arrives); the check runs for a file the repository holds already too, which then writes nothing. A new file
    /// is staged and bound to its row in one batch: the bytes are one copy in the Store.
    fn lfs_put(&self, args: LfsPutArgs) -> Result<Answer, Refusal> {
        let repository = self.repository(args.repository)?;
        let claimed = LfsOid::parse_hex(&args.oid)
            .map_err(|_| invalid("a large file's id is 64 hex characters"))?;
        let length = u64::try_from(args.bytes.len()).unwrap_or(u64::MAX);
        check_lfs_digest(
            claimed,
            Some(args.size),
            LfsOid::digest(&args.bytes),
            length,
        )
        .map_err(|refusal| Refusal::new(words::LFS_DIGEST_DIFFERS, refusal.0))?;
        let (key, row) = self.lfs_row(args.repository, &args.oid)?;
        if row.is_some() {
            return Ok(answer(&LfsPut { created: false }, Batch::new(), None));
        }
        let hash = self.core.stage_blob(&args.bytes)?;
        let body = LfsRow {
            oid: claimed.to_hex(),
            size: length,
            hash: hash.0,
        };
        let batch = self
            .put(
                &kinds::LFS,
                key.clone(),
                &repository,
                args.repository,
                &body,
            )?
            .expect(key.clone(), Expected::Absent)
            .use_blob(key, hash);
        Ok(answer(
            &LfsPut { created: true },
            batch,
            Some(words::LFS_STORED),
        ))
    }

    /// `git.lfs.get`: a stretch of the file's bytes, cut at its end; a file not here is `git.not_there`.
    fn lfs_get(&self, args: LfsGetArgs) -> Result<Answer, Refusal> {
        self.repository(args.repository)?;
        let (key, row) = self.lfs_row(args.repository, &args.oid)?;
        let row = row.ok_or_else(|| {
            Refusal::new(
                words::NOT_THERE,
                "no such large file is shown to this caller here",
            )
        })?;
        let from = args.from.min(row.size);
        let len = args.len.min(row.size - from);
        let bytes = if len == 0 {
            Vec::new()
        } else {
            self.core.read_blob(
                self.view,
                &key,
                &BlobHash(row.hash),
                ByteRange { from, len },
            )?
        };
        Ok(answer(
            &LfsBytes {
                size: row.size,
                bytes,
            },
            Batch::new(),
            None,
        ))
    }

    /// `git.lfs.verify`: present only when a file with that id AND that size is here.
    fn lfs_verify(&self, args: LfsVerifyArgs) -> Result<Answer, Refusal> {
        self.repository(args.repository)?;
        let (_, row) = self.lfs_row(args.repository, &args.oid)?;
        let present = row.is_some_and(|row| row.size == args.size);
        Ok(answer(&LfsVerified { present }, Batch::new(), None))
    }
}
