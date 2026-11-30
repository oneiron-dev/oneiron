//! H4 Twin vaults: the same question against two vaults that differ only in hidden acts gives the same bytes
//! (design chapter 6, "The one test: twin vaults"). A read verb joins by its declaration.
//!
//! The harness is handed the two vaults as the views the reader's read is handed ([`Twins`]), and asks the verb
//! about rows that are readable, hidden, and that were never there. Size is inside the rule (a count, a short
//! page, the number of the last commit); time taken is outside it. Who may read what is not decided here: the
//! narrowing is handed in with the views, and is under test beside the verb.

use crate::{Fault, Held, hold};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::{ActContext, CompiledBody, CoreCalls, VerbDecl};
use core_rows::store::{Row, RowKey, View};
use proptest::strategy::Strategy;
use std::collections::BTreeMap;
use std::fmt::Debug;

const H4: &str = "H4 twin vaults";

/// A read verb, as the harness asks it.
pub trait ReadVerb {
    /// The verb's declaration. Only a declared read joins.
    fn decl(&self) -> &VerbDecl;
    /// The questions that name one row: inputs of the verb, as bytes.
    fn questions(&self, about: &RowKey) -> Vec<Vec<u8>>;
    /// Everything the reader gets for one question: the answer's bytes, or the refusal.
    fn ask(&self, view: &dyn View, question: &[u8]) -> Result<Vec<u8>, Refusal>;
}

/// Two vaults that differ only in what this reader may not read, each as the view the reader's read is handed.
pub trait Twins: Debug {
    /// The vault without the hidden acts.
    fn plain(&self) -> &dyn View;
    /// The same vault with hidden acts woven in.
    fn woven(&self) -> &dyn View;
    /// The rows to ask about: readable ones, hidden ones, and keys no row ever had.
    fn keys(&self) -> Vec<RowKey>;
}

/// The first question the two vaults answer with different bytes, in words.
pub fn first_leak(verb: &dyn ReadVerb, twins: &dyn Twins) -> Option<String> {
    for key in twins.keys() {
        for question in verb.questions(&key) {
            let (plain, woven) = (verb.ask(twins.plain(), &question), verb.ask(twins.woven(), &question));
            if plain != woven {
                return Some(format!(
                    "{} told the reader of rows it may not read: asked {question:02x?} about {key:?}, it answered {plain:02x?} without the hidden rows and {woven:02x?} with them",
                    verb.decl().name
                ));
            }
        }
    }
    None
}

/// NI-1: for every pair of twins made, every question gets the same bytes from both. A failure shrinks to the
/// fewest hidden rows and names one question.
pub fn same_bytes<T: Twins>(verb: &dyn ReadVerb, twins: impl Strategy<Value = T>) -> Held {
    if verb.decl().is_write() {
        return Err(Fault { harness: H4, what: format!("{} is declared as a write; a read verb joins", verb.decl().name) });
    }
    hold(H4, twins, |twins| first_leak(verb, &twins).map_or(Ok(()), Err))
}

/// A pack's read verb joined by its declaration: the harness calls the body the pack compiled, with the context
/// and the core's calls handed in. A read answers with bytes; the rows a body wants written are the Gate's to
/// refuse and are not compared here.
pub struct Body<'a> {
    pub decl: VerbDecl,
    pub body: &'a dyn CompiledBody,
    pub cx: &'a ActContext,
    pub core: &'a dyn CoreCalls,
    /// The inputs of the verb that name one row (the input's form is the pack's own).
    pub questions: fn(&RowKey) -> Vec<Vec<u8>>,
}

impl ReadVerb for Body<'_> {
    fn decl(&self) -> &VerbDecl {
        &self.decl
    }
    fn questions(&self, about: &RowKey) -> Vec<Vec<u8>> {
        (self.questions)(about)
    }
    fn ask(&self, view: &dyn View, question: &[u8]) -> Result<Vec<u8>, Refusal> {
        Ok(self.body.call(&self.decl.name, self.cx, view, question, self.core)?.output)
    }
}

/// A vault held in memory: rows by key and the number of its last commit. For a twin test of a body before
/// the Gate's own maker of twins exists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelView {
    pub rows: BTreeMap<RowKey, Row>,
    pub seq: u64,
}

impl View for ModelView {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.rows.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let of_table = self.rows.iter().filter(|(key, _)| &key.table == table && key.key.starts_with(prefix));
        of_table.map(|(key, row)| (key.key.clone(), row.clone())).collect()
    }
    fn seq(&self) -> u64 {
        self.seq
    }
}

/// Twins held in memory: a vault with the readable rows, and the same vault with hidden rows woven in, each
/// narrowed for the reader by the narrowing handed in.
#[derive(Debug)]
pub struct ModelTwins {
    plain: ModelView,
    woven: ModelView,
    keys: Vec<RowKey>,
}

impl ModelTwins {
    /// Each row is one commit. A hidden row at a key that a readable row has is left out (a hidden act writes
    /// outside what the reader may read). `absent` are keys to ask about that no row has.
    pub fn weave(
        readable: Vec<(RowKey, Row)>,
        hidden: Vec<(RowKey, Row)>,
        absent: Vec<RowKey>,
        narrow: impl Fn(&ModelView) -> ModelView,
    ) -> ModelTwins {
        let mut vault = ModelView::default();
        for (key, row) in readable {
            vault.rows.insert(key, row);
        }
        vault.seq = vault.rows.len() as u64;
        let plain = narrow(&vault);
        for (key, row) in hidden {
            vault.rows.entry(key).or_insert(row);
        }
        vault.seq = vault.rows.len() as u64;
        let keys = vault.rows.keys().cloned().chain(absent).collect();
        ModelTwins { plain, woven: narrow(&vault), keys }
    }
}

impl Twins for ModelTwins {
    fn plain(&self) -> &dyn View {
        &self.plain
    }
    fn woven(&self) -> &dyn View {
        &self.woven
    }
    fn keys(&self) -> Vec<RowKey> {
        self.keys.clone()
    }
}
