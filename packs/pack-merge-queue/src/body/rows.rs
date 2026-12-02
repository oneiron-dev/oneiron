//! The queue's rows: their keys, and how they are read and written. Every row is written from the repository's
//! row, so the view gives it only to the readers of that repository and an erase of the repository takes it.

use super::Act;
use crate::forms::{BatchRow, HoldRow, ProposalRow, VerdictRow};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The repository's own row: the source every row of the queue is written from.
// NAMES[code-history]: `code.repository` is an Entity of Memory's, keyed by its id.
pub fn repository_row(repository: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, repository)
}

/// The key of a row of the queue: the repository's stored id, then `/` and the row's own part.
pub fn key(kind: Name, repository: Id, part: &[u8]) -> RowKey {
    RowKey::new(kind, [&repository.to_stored()[..], b"/".as_slice(), part].concat())
}

pub fn proposal_key(repository: Id, proposal: Id) -> RowKey {
    key(kinds::PROPOSAL, repository, &proposal.to_stored())
}

pub fn batch_key(repository: Id, batch: Id) -> RowKey {
    key(kinds::BATCH, repository, &batch.to_stored())
}

pub fn verdict_key(repository: Id, verdict: Id) -> RowKey {
    key(kinds::VERDICT, repository, &verdict.to_stored())
}

pub fn contract_output_key(repository: Id, tree: Id, name: &str) -> RowKey {
    key(kinds::CONTRACT, repository, &Id::of(crate::purposes::CONTRACT, &[&tree.to_stored(), name.as_bytes()]).to_stored())
}

/// The queue's own row of the repository.
pub fn pace_key(repository: Id) -> RowKey {
    key(kinds::PACE, repository, b"pace")
}

pub fn hold_key(repository: Id, held_by_try: Id) -> RowKey {
    key(kinds::HOLD, repository, &held_by_try.to_stored())
}

impl Act<'_> {
    /// One row by its key, cut to the act's place: a row out of reach reads as a row that is not there.
    pub fn row<T: Serialize + DeserializeOwned>(&self, key: &RowKey) -> Option<T> {
        self.view.get(key).filter(|row| row.place.is_inside(&self.cx.place)).and_then(|row| row.read_in_form::<T>().ok())
    }

    /// Every row of one kind of one repository the view gives, in key order, cut to the act's place.
    pub fn rows_of<T: Serialize + DeserializeOwned>(&self, kind: Name, repository: Id) -> Vec<T> {
        let prefix = [&repository.to_stored()[..], b"/".as_slice()].concat();
        self.view.scan(&kind, &prefix).into_iter().filter(|(_, row)| row.place.is_inside(&self.cx.place)).filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect()
    }

    pub fn proposals(&self, repository: Id) -> Vec<ProposalRow> {
        self.rows_of(kinds::PROPOSAL, repository)
    }

    pub fn batches(&self, repository: Id) -> Vec<BatchRow> {
        self.rows_of(kinds::BATCH, repository)
    }

    pub fn verdicts(&self, repository: Id) -> Vec<VerdictRow> {
        self.rows_of(kinds::VERDICT, repository)
    }

    pub fn holds(&self, repository: Id) -> Vec<HoldRow> {
        self.rows_of(kinds::HOLD, repository)
    }

    /// Before a write, an enqueue or a nested call: the repository a caller names is a `code.repository` row AT the
    /// act's place. Any other row, one at another place (a place the act's place holds too), and one the act is not
    /// shown are refused alike: a row of the queue never sits at a place its repository does not.
    pub fn repository_here(&self, repository: Id) -> Result<(), Refusal> {
        match self.view.get(&repository_row(repository)) {
            Some(row) if row.kind == crate::leaned::CODE_REPOSITORY && row.place == self.cx.place => Ok(()),
            _ => Err(Refusal::new(words::NO_SUCH_ROW, "no such repository at this place")),
        }
    }

    /// A kind of the pack's own, as its declaration has it.
    pub fn kind(&self, kind: &Name) -> &core_pack_api::rows::store::KindDecl {
        self.body.declaration.kinds.iter().find(|decl| &decl.name == kind).expect("a kind of the pack's own")
    }

    pub fn writer(&self) -> WriteContext {
        // The pack's own act writes ids and states, no content of a person's: the class says who started the act.
        let class = if self.cx.is_own_act_of(&crate::PACK) { WriterClass::Agent } else { WriterClass::Human };
        WriteContext { writer: Writer { id: self.cx.actor.id, class }, at: self.cx.at }
    }

    /// The batch that puts one row of the queue at the act's place, written from the repository's row. A
    /// repository the act is not shown refuses the whole act.
    pub fn put<T: Serialize>(&self, kind: Name, repository: Id, key: RowKey, row: &T) -> Result<Batch, Refusal> {
        let decl = self.body.declaration.kinds.iter().find(|decl| decl.name == kind).expect("a kind of the pack's own");
        let draft = Draft::in_form(key, kind, self.cx.place, row).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the row does not encode in its stored form"))?;
        self.core.memory().put_table_row(self.view, decl, &self.writer(), draft, &[repository_row(repository)])
    }

    pub fn put_proposal(&self, row: &ProposalRow) -> Result<Batch, Refusal> {
        self.put(kinds::PROPOSAL, row.repository, proposal_key(row.repository, row.proposal), row)
    }

    pub fn put_batch(&self, row: &BatchRow) -> Result<Batch, Refusal> {
        self.put(kinds::BATCH, row.repository, batch_key(row.repository, row.batch), row)
    }

    pub fn put_verdict(&self, row: &VerdictRow) -> Result<Batch, Refusal> {
        self.put(kinds::VERDICT, row.repository, verdict_key(row.repository, row.verdict), row)
    }
}
