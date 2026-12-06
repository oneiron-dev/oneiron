//! THE list of the packs this program links, one line per pack: its declaration, its body and its forms (or its
//! declaration alone). Linked is not installed: the Gate keeps a linked body inert until the Owner's `pack.install` of it.

use host_node::program::Linked;
use pack_model_wire::Wire;

/// The packs of M1: talk, notes, recall, consolidation, the Dreamer, model routing and one wire.
// NOT LINKED: claim extraction. It hears `talk.turn` and `talk.message`, which no pack declares since talk 0.2.0 (the
// core's kinds are `memory.turn` and `memory.message`), and a build that links it is refused at the open with
// `pack.unknown_reference`. Its line goes in when it hears the core's names:
//     .pack(pack_claim_extraction::declaration(), pack_claim_extraction::body())
pub fn linked() -> Linked {
    Linked::default()
        .pack(pack_talk::declaration(), pack_talk::body(), pack_talk::forms)
        .pack(pack_notes::declaration(), pack_notes::body(), pack_notes::forms)
        .pack(pack_recall_ranking::declaration(), pack_recall_ranking::body(), pack_recall_ranking::forms)
        .pack(pack_memory_consolidation::declaration(), pack_memory_consolidation::body(), pack_memory_consolidation::forms)
        .pack(pack_dreamer::declaration(), pack_dreamer::body(), pack_dreamer::forms)
        .pack(pack_model_routing::declaration(), pack_model_routing::body(), pack_model_routing::forms)
        .pack(pack_model_wire::declaration(Wire::Chat), pack_model_wire::body(Wire::Chat), pack_model_wire::forms)
}
