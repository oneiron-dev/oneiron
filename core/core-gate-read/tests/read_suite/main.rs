mod audience_projection;
mod gate_reads_chosen_model_places;
mod memory_witnesses_stamped_sources;

use core_base::fingerprint::{Id, Purpose};
use core_rows::{
    scope::{Moment, Place},
    store::{Batch, Change, Stamp},
};
use core_store::{Snapshot, Store, WriteHandle};

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.gate.read_suite"), &[label.as_bytes()])
}

fn world(label: &str) -> Place {
    Place::whole_world(id(label))
}

fn stamp(at: u64) -> Stamp {
    Stamp {
        who: id("owner"),
        when: Moment(at),
        basis: id(&format!("act {at}")),
        machine: id("machine"),
    }
}

struct Ledger<T> {
    tables: T,
    store: Store,
    writer: WriteHandle,
    at: u64,
}

impl<T> Ledger<T> {
    fn open(tables: T, at: u64) -> Self {
        let (store, writer) = Store::open_in_memory();
        Self {
            tables,
            store,
            writer,
            at,
        }
    }

    fn rows(&self) -> Snapshot {
        self.store.snapshot()
    }

    fn apply(&mut self, batch: Batch) {
        self.at += 1;
        if !batch.is_empty() {
            self.apply_at(batch, self.at);
        }
    }

    fn apply_at(&mut self, batch: Batch, at: u64) {
        self.writer
            .apply(Change::from_batch(batch, &stamp(at)))
            .unwrap();
    }
}
