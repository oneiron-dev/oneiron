//! The packs this program links: each declaration with its body and forms, or a declaration alone.
//! The Gate keeps each linked body inert until the Owner installs it with `pack.install`.

// The path is said whole: tests and examples take this file in by its own path.
#[path = "linked/room.rs"]
mod room;
#[path = "linked/training.rs"]
mod training;

use core_pack_api::{FormWalker, WorkTry};
use host_node::program::Linked;
use pack_model_wire::Wire;

/// The stock packs in force in a fresh vault (`host init`, `make --stock`) and brought in by
/// `install --stock`: the packs [`linked`] names before `rest_of_the_tree`, in an order
/// `core_pack::check_install` accepts (`talk` and `notes` before `loop`).
pub const STOCK_PACKS: &[&str] = &[
    "talk",
    "notes",
    "recall",
    "consolidate",
    "model",
    "wire_chat",
    "extract",
    "agentdef",
    "loop",
    "tasks",
    "program",
    "codemode",
    "board",
    "lens",
    "artifacts",
    "wire_responses",
    "wire_messages",
    "library",
    "budget",
    "gpu",
    "linux-scope",
    "dispatch",
    "seatattach",
    "fold",
    "themes",
    "room",
];

/// The packs of M1: talk, notes, recall, consolidation, model routing, the Chat wire,
/// and claim extraction. Home also links the Responses and Messages wires.
/// Of M2 (the builders move in): agent definitions, the saved recipe an agent is made from, and the
/// agent loop, our own seat (one try at the door: `loop.try`). And tasks: the lane's table in the vault, a row of work as a task.
/// And `program`: a builder's program run in its worktree and the run kept (`program.run`, `program.read`).
/// And `codemode`: a program that calls the vault's verbs, run behind the sandbox runner's fence where the host admits it.
/// The packs from [`rest_of_the_tree`] onward can be installed by name.
pub fn linked() -> Linked {
    let mut home = Linked::default()
        .pack(
            pack_talk::declaration(),
            pack_talk::body(),
            pack_talk::forms,
        )
        .pack(
            pack_notes::declaration(),
            pack_notes::body(),
            pack_notes::forms,
        )
        .pack(
            pack_recall_ranking::declaration(),
            pack_recall_ranking::body(),
            pack_recall_ranking::forms,
        )
        .pack(
            pack_memory_consolidation::declaration(),
            pack_memory_consolidation::body(),
            pack_memory_consolidation::forms,
        )
        .pack(
            pack_model_routing::declaration(),
            pack_model_routing::body(),
            pack_model_routing::forms,
        )
        .pack(
            pack_model_wire::declaration(Wire::Chat),
            pack_model_wire::body(Wire::Chat),
            pack_model_wire::forms,
        )
        .pack(
            pack_claim_extraction::declaration(),
            pack_claim_extraction::body(),
            pack_claim_extraction::forms,
        )
        .pack(
            pack_agent_definitions::declaration(),
            pack_agent_definitions::body(),
            pack_agent_definitions::forms,
        )
        .pack(
            pack_agent_loop::declaration_at_the_door(),
            pack_agent_loop::body_at_the_door(),
            pack_agent_loop::forms,
        )
        .pack(
            pack_tasks::declaration(),
            pack_tasks::body(),
            pack_tasks::forms,
        )
        .pack(
            pack_program::declaration(),
            pack_program::body(),
            pack_program::forms,
        )
        .pack(
            pack_code_mode::declaration(),
            pack_code_mode::body(),
            pack_code_mode::forms,
        )
        .pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
            pack_context_board::forms,
        )
        .pack(
            pack_lens::declaration(),
            pack_lens::body(),
            pack_lens::forms,
        )
        .pack(
            pack_artifacts::declaration(),
            pack_artifacts::body(),
            pack_artifacts::forms,
        )
        .pack(
            pack_model_wire::declaration(Wire::Responses),
            pack_model_wire::body(Wire::Responses),
            pack_model_wire::forms,
        )
        .pack(
            pack_model_wire::declaration(Wire::Messages),
            pack_model_wire::body(Wire::Messages),
            pack_model_wire::forms,
        )
        .pack(
            pack_model_library::declaration(),
            pack_model_library::body(),
            pack_model_library::forms,
        )
        .pack(
            pack_budget_presets::declaration(),
            pack_budget_presets::BudgetBody::new(),
            budget_forms,
        )
        .pack(
            pack_gpu_jobs::declaration(),
            pack_gpu_jobs::body(),
            pack_gpu_jobs::forms,
        )
        .pack(
            pack_linux_scope::declaration(),
            pack_linux_scope::body(),
            pack_linux_scope::forms,
        )
        .pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
            pack_agent_dispatch::forms,
        )
        .pack(
            pack_seat_attach::declaration(),
            pack_seat_attach::body(),
            pack_seat_attach::forms,
        )
        .pack(
            pack_context_folding::declaration(),
            pack_context_folding::body(),
            pack_context_folding::forms,
        )
        .pack(
            pack_themes::declaration(),
            pack_themes::body(),
            pack_themes::forms,
        )
        .pack(
            pack_room_participation::declaration(),
            pack_room_participation::body(),
            room::forms,
        );
    let rest = rest_of_the_tree();
    home.compiled.extend(rest.compiled);
    home.bodies.extend(rest.bodies);
    // Of two walks of one form the last is read. The rest walk theirs first, so a pack linked above keeps every form as
    // it was: `rented.runpod` and `rented.nebius` spell three forms of `gpu`'s port again, in types of their own.
    home.forms.splice(0..0, rest.forms);
    let mut home = home
        .pack(
            pack_timers::declaration(),
            pack_timers::body(),
            pack_timers::forms,
        )
        .pack(
            pack_storage_tiers::declaration(),
            pack_storage_tiers::body(),
            pack_storage_tiers::forms,
        );

    // Keep the signed limits forms. At the door the input of the work entry is the core's
    // whole try, not the hook's TellArgs payload carried inside WorkTry::bytes.
    home.forms.push(|forms| {
        pack_budget_presets::forms(forms);
        forms.form::<WorkTry>(pack_budget_presets::forms::names::TELL_ARGS);
    });
    home
}

/// The hook enqueues `budget.tell` internally. Its payload has no standalone caller form.
fn budget_forms(_: &mut host_node::forms::Forms) {}

/// The rest of the packs of the tree, by their crates' names, then the wires not linked above.
fn rest_of_the_tree() -> Linked {
    let rest = Linked::default()
        .pack(
            pack_document_editing::declaration(),
            pack_document_editing::body(),
            pack_document_editing::forms,
        )
        .pack(
            pack_app_runtime::declaration(),
            pack_app_runtime::body(),
            pack_app_runtime::forms,
        )
        .pack(
            pack_entity_resolution::declaration(),
            pack_entity_resolution::body(),
            pack_entity_resolution::forms,
        )
        .pack(
            pack_experiment_loop::declaration(),
            pack_experiment_loop::body(),
            training::experiment,
        )
        .pack(
            pack_grant_slate::declaration(),
            pack_grant_slate::body(),
            pack_grant_slate::forms,
        )
        .pack(
            pack_hubs::declaration(),
            pack_hubs::body(),
            pack_hubs::forms,
        )
        .pack(
            pack_lane_economy::declaration(),
            pack_lane_economy::body(),
            pack_lane_economy::forms,
        )
        .pack(
            pack_local_inference::declaration(),
            host_node::local_models::LocalInferenceBody::unavailable(),
            pack_local_inference::forms,
        )
        .pack(
            pack_model_training::declaration(),
            pack_model_training::body(),
            training::train,
        )
        .pack(
            pack_personal_asr::declaration(),
            pack_personal_asr::body(),
            pack_personal_asr::forms,
        )
        .pack(
            pack_recall_graph::declaration(),
            pack_recall_graph::body(),
            pack_recall_graph::forms,
        )
        .pack(
            pack_recall_physics::declaration(),
            pack_recall_physics::body(),
            pack_recall_physics::forms,
        )
        .pack(
            pack_rented_machine_providers::declaration(),
            pack_rented_machine_providers::body(),
            pack_rented_machine_providers::gce::forms,
        )
        .pack(
            pack_rented_machine_providers::runpod::declaration(),
            pack_rented_machine_providers::runpod::body(),
            pack_rented_machine_providers::runpod::forms,
        )
        .pack(
            pack_rented_machine_providers::rent_port::nebius::declaration(),
            pack_rented_machine_providers::rent_port::nebius::body(),
            pack_rented_machine_providers::rent_port::nebius::forms,
        )
        .pack(
            pack_sandbox_runner::declaration(),
            pack_sandbox_runner::body(),
            pack_sandbox_runner::forms,
        )
        .pack(
            pack_seat_endpoint::declaration(),
            pack_seat_endpoint::body(),
            pack_seat_endpoint::forms,
        )
        .pack(
            pack_skills::declaration(),
            pack_skills::body(),
            training::skills,
        )
        .pack(
            pack_source_import::declaration(),
            pack_source_import::body(),
            pack_source_import::forms,
        )
        .pack(
            pack_tagging::declaration(),
            pack_tagging::body(),
            pack_tagging::forms,
        )
        .pack(
            pack_typed_judgments::declaration(),
            pack_typed_judgments::body(),
            training::judge,
        )
        .pack(
            pack_vault_federation::declaration(),
            pack_vault_federation::body(),
            pack_vault_federation::forms,
        );
    [
        Wire::Gemini,
        Wire::SystemOne,
        Wire::Embed,
        Wire::Rerank,
        Wire::SpeechHosted,
        Wire::SpeechSoniox,
        Wire::SpeechVoxcpm2,
        Wire::SpeechIrodori,
        Wire::ImageOpenai,
        Wire::ImageGemini,
        Wire::ImageOpenrouter,
        Wire::ImageComfyui,
    ]
    .into_iter()
    .fold(rest, |rest, wire| {
        rest.pack(
            pack_model_wire::declaration(wire),
            pack_model_wire::body(wire),
            pack_model_wire::forms,
        )
    })
}

#[cfg(test)]
#[test]
fn recall_physics_is_linked_opt_in_after_documents() {
    let physics = "recall_physics";
    assert!(!STOCK_PACKS.contains(&physics));
    assert!(linked().compiled.iter().any(|d| d.name.as_str() == physics));
    let rest = rest_of_the_tree();
    assert_eq!(rest.compiled[0].name.as_str(), "documents");
    assert!(
        rest.compiled[1..]
            .iter()
            .any(|d| d.name.as_str() == physics)
    );
}

#[cfg(test)]
#[test]
fn recall_graph_is_linked_opt_in_after_documents() {
    let graph = "recall_graph";
    assert!(!STOCK_PACKS.contains(&graph));
    assert!(linked().compiled.iter().any(|d| d.name.as_str() == graph));
    let rest = rest_of_the_tree();
    assert_eq!(rest.compiled[0].name.as_str(), "documents");
    assert!(rest.compiled[1..].iter().any(|d| d.name.as_str() == graph));
}
