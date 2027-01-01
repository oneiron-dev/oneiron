#[path = "../laboratory/mod.rs"]
mod laboratory;

mod a_pack_says_what_it_is;
mod an_agent_bound_as_a_companion;
mod before_hook_ask_and_evidence_window;
mod fork_settings;
mod gate_proves_the_model_channel;
mod named_send_cycle;
mod owner_sets_one_model_route_map;
mod packs_own_work_nested;
mod paid_fill_awaited;
mod people_read_brought_by;
mod people_set_own_face;
mod port_fill_judgement;
mod rename_person;
mod secret_put_rotate_held;
mod seen_row_version;
mod vault_commit;

use core_gate::CallAnswer;
use core_gate::core_body::part_b::people::{READ, RENAME, RenameArgs, WhoIsIn};
use core_people::PersonId;
use laboratory::{Device, Lab, OWNER};

impl Lab {
    fn people(&mut self) -> WhoIsIn {
        self.read(OWNER, READ, &())
    }

    fn rename<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        person: PersonId,
        label: &str,
    ) -> CallAnswer {
        let label = label.into();
        self.call(who, RENAME, &RenameArgs { person, label })
    }
}
