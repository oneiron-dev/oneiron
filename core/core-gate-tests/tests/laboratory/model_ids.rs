use super::{Lab, Rooting, copy_folder, joining, open_in};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::Reach;
use core_gate::Gate;
use core_machine::{DeviceClass, ResidenceLevel};
use core_memory::index::decode_row_key;
use core_rows::store::{Row, RowKey, View};
use std::collections::BTreeMap;
use tempfile::TempDir;

pub const LONG: Name = Name::new("gate.model_long");
pub const NUMBER: Name = Name::new("gate.model_number");
pub const SHORT: Name = Name::new("gate.model_short");
pub use core_gate::kinds::WORK_MODEL_IDS as OWED;

/// The number of `id` on this machine, which names it back.
pub fn number(gate: &Gate, id: Id) -> Option<String> {
    let view = gate.store_snapshot();
    let word = Gate::model_id(&view, id)?;
    assert_eq!(Gate::resolve_model_id(&view, &word), Some(id), "{word}");
    Some(word)
}

/// The rows of the numbers on this machine.
pub fn numbers(gate: &Gate) -> BTreeMap<RowKey, Row> {
    let view = gate.store_snapshot();
    let rows = [LONG, NUMBER, SHORT].into_iter().flat_map(|table| {
        let rows = view.scan(&table, b"").into_iter();
        rows.map(move |(key, row)| (RowKey::new(table.clone(), key), row))
    });
    rows.collect()
}

/// The rows whose numbers wait for a tick of this machine.
pub fn owed(gate: &Gate) -> impl Iterator<Item = RowKey> {
    let markers = gate.store.markers(&OWED).into_iter();
    markers.map(|marker| decode_row_key(&marker.key).unwrap())
}

// A peer that can be the home of the vault, unlike a phone.
pub(crate) fn home_and_computer() -> (Lab, Gate) {
    let mut home = Lab::bare(Rooting::Rooted, vec![]);
    let computer = joining(home.next());
    let peer = home.pair_gate(computer, Reach::Vault, DeviceClass::Computer);
    home.set_residence(&peer, ResidenceLevel::FullCopy);
    (home, peer)
}

// Copy a closed store in either direction, retaining this machine's keys.
fn with_closed_store(mut home: Lab, copy: impl FnOnce(&std::path::Path)) -> Lab {
    let t = home.next();
    drop(home.gate);
    copy(&home.dir.path().join("vault"));
    home.gate = open_in(&home.dir, home.start, &home.packs, &[], (home.ports)(), t);
    home
}

pub(crate) fn save_home(home: Lab) -> (Lab, TempDir) {
    let snapshot = TempDir::new().unwrap();
    let reopened = with_closed_store(home, |store| copy_folder(store, snapshot.path()));
    (reopened, snapshot)
}

pub(crate) fn restore_home(home: Lab, snapshot: &TempDir) -> Lab {
    with_closed_store(home, |store| {
        std::fs::remove_dir_all(store).unwrap();
        copy_folder(snapshot.path(), store);
    })
}

pub(crate) fn in_step(home: &mut Lab, peer: &mut Gate) {
    let now = home.next();
    let exchange = core_gate::receive::exchange_until_quiet(&mut home.gate, peer, now, 8);
    for (here, there) in exchange.reports {
        assert!(here.refused.is_empty(), "{:?}", here.refused);
        assert!(there.refused.is_empty(), "{:?}", there.refused);
    }
    assert!(exchange.quiet);
}
