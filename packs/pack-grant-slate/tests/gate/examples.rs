use crate::forms::{ActorKind, DataClass, Description, Thing};
use core_pack_api::base::fingerprint::{Id, Purpose};

pub fn id(name: &str) -> Id {
    Id::of(Purpose::new("slate.test.shape"), &[name.as_bytes()])
}

pub fn thing(name: &str, destroys: bool, sends: bool) -> Thing {
    Thing {
        name: name.into(),
        data_class: DataClass::Public,
        header_parameters: vec![],
        read_only: !destroys && !sends,
        destroys,
        spends: false,
        sends_outward: sends,
        shape: id(name),
        admitted_by_hand: false,
    }
}

pub fn described(actor: &str, things: Vec<Thing>) -> Description {
    Description { actor: id(actor), kind: ActorKind::ToolServer, things, elicitation: false, powers: vec![] }
}

pub fn read_send_delete() -> Description {
    described(
        "server",
        vec![thing("list_files", false, false), thing("send_message", false, true), thing("delete", true, false)],
    )
}
