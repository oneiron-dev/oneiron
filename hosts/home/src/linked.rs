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

/// Stock packs come first. The Owner can install the remaining packs by name.
pub fn linked() -> Linked {
    let home = Linked::default()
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
        );
    let home = with_wire(home, Wire::Chat)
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
        );
    let mut home = [Wire::Responses, Wire::Messages]
        .into_iter()
        .fold(home, with_wire)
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
    // Last registration wins. Keep the gpu port's forms ahead of the duplicate
    // runpod and nebius types in precedence by walking those two providers first.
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
            pack_compute_scheduler::declaration(),
            pack_compute_scheduler::body(),
            pack_compute_scheduler::forms,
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
            pack_provider_agent37::declaration(),
            pack_provider_agent37::body(),
            pack_provider_agent37::forms,
        )
        .pack(
            pack_provider_aws::declaration(),
            pack_provider_aws::body(),
            pack_provider_aws::forms,
        )
        .pack(
            pack_provider_daytona::declaration(),
            pack_provider_daytona::body(),
            pack_provider_daytona::forms,
        )
        .pack(
            pack_provider_gcp::declaration(),
            pack_provider_gcp::body(),
            pack_provider_gcp::forms,
        )
        .pack(
            pack_provider_modal::declaration(),
            pack_provider_modal::body(),
            pack_provider_modal::forms,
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
    .fold(rest, with_wire)
}

fn with_wire(linked: Linked, wire: Wire) -> Linked {
    linked.pack(
        pack_model_wire::declaration(wire),
        pack_model_wire::body(wire),
        pack_model_wire::forms,
    )
}

#[cfg(test)]
mod tests {
    use super::{STOCK_PACKS, linked};
    use core_pack_api::Declaration;
    use core_pack_api::base::register::Name;
    use pack_compute_scheduler::names::{PACK_COMPUTE, RENT, op, provider};
    use proofs_host::{Build, Vault};

    /// Each provider linked fills the scheduler's port and goes in beside it and the pack `gpu`; the filler of the
    /// tests is not among them, and none of them is a stock pack.
    #[test]
    fn linked_providers_fill_the_schedulers_port_and_go_in_beside_it_and_gpu() {
        let linked = linked().compiled;
        let is_provider = |d: &Declaration| d.name.is_under(&Name::new("provider"));
        let providers: Vec<&Declaration> = linked.iter().filter(|d| is_provider(d)).collect();
        let names: Vec<&Name> = providers.iter().map(|d| &d.name).collect();
        let wave = [
            &provider::AGENT37,
            &provider::AWS,
            &provider::DAYTONA,
            &provider::GCP,
            &provider::MODAL,
        ];
        assert_eq!(names, wave);
        for pack in &providers {
            core_pack::validate(pack).expect("it validates");
            assert_eq!(pack.ports_filled, [RENT]);
            for operation in [op::QUOTE, op::UP, op::DOWN, op::LOOK_UP, op::METER] {
                let fill = core_pack_api::PortCall::new(RENT, operation.clone());
                let filled = pack
                    .verbs
                    .iter()
                    .filter(|v| v.fills.as_ref() == Some(&fill));
                assert_eq!(filled.count(), 1, "{} {operation}", pack.name);
            }
        }
        let stock = |name: &Name| STOCK_PACKS.contains(&name.as_str());
        assert!(!names.into_iter().chain([&PACK_COMPUTE]).any(stock));
        let beside = [PACK_COMPUTE, Name::new("gpu")];
        let together: Vec<Declaration> = linked
            .iter()
            .filter(|d| is_provider(d) || beside.contains(&d.name))
            .cloned()
            .collect();
        assert_eq!(together.len(), wave.len() + beside.len());
        let build = Build::default();
        let build = (together.iter().cloned()).fold(build, Build::with_declaration);
        let mut vault = Vault::open(build);
        for pack in &together {
            vault.install(pack);
        }
    }
}
