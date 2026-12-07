//! The program `oneiron` as it stood before Memory kept its order of entity rows by time (rows hole-list-index and
//! hole-list-edited-index): the same packs linked, and the order switched off (`core_memory::index::keep_no_order`):
//! no entry is filed, an open writes nothing of it, and a note list reads every note, as it did then. It is the OLD
//! program of tools/m2/list_edited_index.sh: it makes the check's own vault and writes and edits its notes there; the
//! head's `oneiron` then opens that vault, as an upgrade in place does. Built as an example, never shipped.

#[path = "../src/linked.rs"]
mod linked;

fn main() -> std::process::ExitCode {
    core_memory::index::keep_no_order();
    host_node::program::main("oneiron", linked::linked)
}
