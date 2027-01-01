//! Forms and the program runner are shared before the Gate opens. Publish only
//! immutable snapshots to them, never a way back into the Gate.

use crate::forms::Forms;
use core_base::Id;
use core_gate::Gate;
use core_rows::store::View;
use std::sync::{Arc, RwLock};

/// A stored identifier in canonical lowercase hex, including its rule byte.
pub(crate) fn whole_id(text: &str) -> Option<Id> {
    Id::from_stored(&core_base::hex::decode::<33>(text)?)
}

type Snapshot = Arc<dyn View + Send + Sync>;

#[derive(Default)]
pub(super) struct VaultIds {
    current: Arc<RwLock<Option<Snapshot>>>,
}

impl VaultIds {
    pub(super) fn bind(&self, forms: Forms) -> Forms {
        let current = self.current.clone();
        // Drop the guard even before the two point reads that check a pair.
        forms.at_current(move || current.read().unwrap().clone())
    }

    pub(super) fn refresh(&self, gate: &Gate) {
        let seq = gate.seq();
        if self
            .current
            .read()
            .unwrap()
            .as_ref()
            .is_some_and(|v| v.seq() == seq)
        {
            return;
        }
        let snapshot = Arc::new(gate.store_snapshot());
        *self.current.write().unwrap() = Some(snapshot);
    }
}

impl Forms {
    /// Resolve and display references against the issued pairs of this vault alone.
    pub fn at_vault(self, snapshot: Arc<dyn View + Send + Sync>) -> Self {
        self.at_current(move || Some(snapshot.clone()))
    }

    fn at_current(
        self,
        current: impl Fn() -> Option<Snapshot> + Clone + Send + Sync + 'static,
    ) -> Self {
        let ids = current.clone();
        let words = current.clone();
        let places = current.clone();
        self.with_model_ids(
            Arc::new(move |word| Gate::resolve_model_id(ids()?.as_ref(), word)),
            Arc::new(move |id| Gate::model_id(words()?.as_ref(), id)),
        )
        .with_model_places(
            Arc::new(move |word| Gate::resolve_model_place(places()?.as_ref(), word)),
            Arc::new(move |place| Gate::model_place(current()?.as_ref(), place)),
        )
    }
}
