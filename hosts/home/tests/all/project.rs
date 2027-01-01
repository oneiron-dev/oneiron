use core_memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use core_project::ProjectId;
use proofs_host::program::{Home, Seat, read};
use proofs_host::projects::{Project, Projects};
use serde_json::{Value, json};

pub(crate) fn entity_key(p: &Project) -> Value {
    let id: ProjectId = read(&p.id);
    json!(RowKey::by_id(TABLE_ENTITY, id.0))
}

pub(crate) fn row(home: &Projects, p: &Project) -> Value {
    home.owner("memory.read_row", entity_key(p))
}

pub(crate) fn members<const N: usize>(home: &Home, labels: [&str; N]) -> [Seat; N] {
    labels.map(|label| {
        let seat = home.seat(label);
        home.member(&seat);
        seat
    })
}
