//! A pack's body called by itself, on rows a test lays out and with scripted answers of its ports: for the packs of
//! the model's place, whose rules are read from what a body asked of a port and from the plan of a window. No Gate
//! judges such a call; what is stored, held or allowed is a test's on [`crate::Vault`]. [`recorded_worker`] is a
//! model's worker played back for a host that starts one, [`decision_worker`] one that computes its answers, and
//! [`live_worker`] the released one itself. [`decision_server`] is a pack that serves such decisions to the calls that
//! are routed to this machine, and [`text_server`] one that serves a model of words to them.

pub mod decision_server;
pub mod decision_worker;
pub mod live_worker;
pub mod recorded_worker;
pub mod text_server;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::leave::{Group, Input, Plan, Reason, Report, Selection};
use core_pack_api::rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, KindDecl, Row, RowIndex, RowKey, Stamp, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer,
    PortCall, SettingsInForce,
};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

/// An id of a test, by its label.
pub fn id(label: &str) -> Id {
    Id::of(Purpose::new("proofs.models"), &[label.as_bytes()])
}

/// A value's stored bytes.
pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The stamp of a row a test lays out.
pub fn stamp(label: &str) -> Stamp {
    Stamp {
        who: id("writer"),
        when: Moment(1),
        basis: id(label),
        machine: id("machine"),
    }
}

/// The call of one person at `place` and `at`, with these settings in force.
pub fn call_of_a_person(place: Place, at: u64, settings: SettingsInForce) -> ActContext {
    let person = Holder::person(id("person"));
    ActContext {
        actor: person,
        for_whom: person,
        place,
        settings,
        at: Moment(at),
        act: id("act"),
        scope: ScopeValue::nothing(person.id, Moment(at)),
    }
}

/// The rows a body is shown.
#[derive(Clone, Default)]
pub struct Rows(pub BTreeMap<RowKey, Row>);

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let of_the_table = |key: &RowKey| key.table == *table && key.key.starts_with(prefix);
        self.0
            .iter()
            .filter(|(key, _)| of_the_table(key))
            .map(|(key, row)| (key.key.clone(), row.clone()))
            .collect()
    }

    fn seq(&self) -> u64 {
        1
    }
}

/// The same rows with an index of theirs kept beside them, as the Store keeps one ([`View::indexed`]): under a key it
/// gives the rows of the index's table that the index files there, in key order. [`Rows`] alone keeps none, and a body
/// reads it by scans.
pub struct Keeping {
    pub rows: Rows,
    pub index: RowIndex,
}

impl View for Keeping {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.rows.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.rows.scan(table, prefix)
    }

    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        if index.name != self.index.name || index.table != self.index.table {
            return None;
        }
        let mut rows = self.rows.scan(&index.table, b"");
        rows.retain(|(_, row)| (self.index.keys)(row).contains(key));
        Some(rows)
    }

    fn seq(&self) -> u64 {
        self.rows.seq()
    }
}

/// One body with its rows: a verb it calls is its own, a port answers what the test put in line, and both are kept.
pub struct BodyAlone<'a> {
    pub body: &'a dyn CompiledBody,
    pub cx: ActContext,
    pub rows: Rows,
    pub answers: RefCell<VecDeque<PortAnswer>>,
    /// Each verb the body called, with its arguments.
    pub verbs: RefCell<Vec<(Name, Vec<u8>)>>,
    /// Each request the body made of a port, with the envelope it bound.
    pub ports: RefCell<Vec<(PortCall, Vec<u8>, Option<BoundEnvelope>)>>,
}

impl<'a> BodyAlone<'a> {
    pub fn new(
        body: &'a dyn CompiledBody,
        cx: ActContext,
        rows: Rows,
        answers: impl IntoIterator<Item = PortAnswer>,
    ) -> BodyAlone<'a> {
        BodyAlone {
            body,
            cx,
            rows,
            answers: RefCell::new(answers.into_iter().collect()),
            verbs: RefCell::default(),
            ports: RefCell::default(),
        }
    }

    /// One call of `verb` with these argument bytes.
    pub fn call(&self, verb: &Name, args: Vec<u8>) -> Result<Answer, Refusal> {
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        self.body
            .call(verb, &self.cx, &self.rows, &frame.encode(), self)
    }
}

impl CoreCalls for BodyAlone<'_> {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let frame: ActInput = crate::decode(input);
        self.verbs
            .borrow_mut()
            .push((verb.clone(), frame.args.clone()));
        match self.call(verb, frame.args) {
            Ok(answer) => InnerCall::Done(answer.output),
            Err(refusal) => InnerCall::Refused(refusal),
        }
    }

    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        let asked = (call.clone(), request.to_vec(), bound.cloned());
        self.ports.borrow_mut().push(asked);
        let next = self.answers.borrow_mut().pop_front();
        next.unwrap_or_else(|| panic!("no answer is in line for {call:?}"))
    }

    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }

    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("a body alone keeps no large bytes")
    }

    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("a body alone keeps no large bytes")
    }

    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
}

/// Its memory gives each row as the view holds it. It writes none and searches for none.
impl MemoryCalls for BodyAlone<'_> {
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        view.get(key)
    }

    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        unreachable!("a body alone searches no memory")
    }

    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        unreachable!("a body alone searches no memory")
    }

    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        unreachable!("a body alone writes no memory")
    }

    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        unreachable!("a body alone writes no memory")
    }
}

/// The plan of a window of `recipe` with one group of `part` for each value, and the values by their input.
pub fn window(recipe: Name, part: Name, values: &[Vec<u8>]) -> (Plan, Vec<(Input, Vec<u8>)>) {
    let group = |occurrence| Group {
        part: part.clone(),
        occurrence,
        root: Input::Ingress(occurrence),
        dependencies: Vec::new(),
    };
    let plan = Plan {
        recipe,
        groups: (0..values.len() as u32).map(group).collect(),
        marks: Vec::new(),
        work: Vec::new(),
    };
    let values = values.iter().cloned();
    let keyed = (0..).map(Input::Ingress).zip(values).collect();
    (plan, keyed)
}

/// The groups of the plan that stay when these are withheld.
pub fn without<'p>(plan: &'p Plan, withheld: &[usize]) -> Selection<'p> {
    let withheld: Vec<_> = withheld.iter().map(|i| (*i, Reason::Level)).collect();
    Report::default()
        .record(plan, &withheld)
        .expect("the groups are the plan's")
}
