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
/// `install --stock`: every pack [`linked`] names before `rest_of_the_tree`, plus `lensadopt` and
/// `savedquery` (the app's view and saved-query screens call them), in an order
/// `core_pack::check_install` accepts (`talk` and `notes` before `loop`, `code` before `workspace`,
/// `lens` before `lensadopt`).
pub const STOCK_PACKS: &[&str] = &[
    "talk",
    "notes",
    "recall",
    "consolidate",
    "dreamer",
    "model",
    "wire_chat",
    "extract",
    "agentdef",
    "loop",
    "tasks",
    "program",
    "git",
    "codemode",
    "code",
    "workspace",
    "board",
    "lens",
    "views",
    "artifacts",
    "plan",
    "wire_responses",
    "wire_messages",
    "library",
    "budget",
    "gpu",
    "linux-scope",
    "dispatch",
    "fold",
    "lensadopt",
    "savedquery",
];

/// The packs of M1: talk, notes, recall, consolidation, the Dreamer, model routing, the Chat wire,
/// and claim extraction. Home also links the Responses and Messages wires.
/// Of M2 (the builders move in): agent definitions, the saved recipe an agent is made from, and the
/// agent loop, our own seat (one try at the door: `loop.try`). And tasks: the lane's table in the vault, a row of work as a task.
/// And `program`: a builder's program run in its worktree and the run kept (`program.run`, `program.read`). And `git`, the
/// git bridge: a seat's worktree of a repository on the machine (`git.worktree`), made by stock git through `program`'s port. And `codemode`: a program
/// that calls the vault's verbs, run behind the sandbox runner's fence where the host admits it.
/// Of M3 (the build moves in): `workspace`, a folder is a row (`workspace.folder.fill`, `.save`, `.read`), and `code`,
/// whose verbs `workspace` names.
/// Then every other pack of `packs/` ([`rest_of_the_tree`]), so that any of them can be installed by its name.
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
            pack_dreamer::declaration(),
            pack_dreamer::body(),
            pack_dreamer::forms,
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
            pack_git_bridge::declaration(),
            pack_git_bridge::body(),
            pack_git_bridge::forms,
        )
        .pack(
            pack_code_mode::declaration(),
            pack_code_mode::body(),
            pack_code_mode::forms,
        )
        .pack(
            pack_code_history::declaration(),
            pack_code_history::body(),
            code_forms,
        )
        .pack(
            pack_code_workspace::declaration(),
            pack_code_workspace::body(),
            pack_code_workspace::forms,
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
            pack_vault_views::declaration(),
            pack_vault_views::body(),
            pack_vault_views::forms,
        )
        .pack(
            pack_artifacts::declaration(),
            pack_artifacts::body(),
            pack_artifacts::forms,
        )
        .pack(
            pack_work_planning::declaration(),
            pack_work_planning::body(),
            pack_work_planning::forms,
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
            pack_context_folding::declaration(),
            pack_context_folding::body(),
            pack_context_folding::forms,
        );
    let rest = rest_of_the_tree();
    home.compiled.extend(rest.compiled);
    home.bodies.extend(rest.bodies);
    // Of two walks of one form the last is read. The rest walk theirs first, so a pack linked above keeps every form as
    // it was: `rented.runpod` and `rented.nebius` spell three forms of `gpu`'s port again, in types of their own.
    home.forms.splice(0..0, rest.forms);
    let mut home = home
        .pack(
            pack_keepsake::declaration(),
            pack_keepsake::body(),
            pack_keepsake::forms,
        )
        .pack(
            pack_release::declaration(),
            pack_release::body(),
            pack_release::forms,
        )
        .pack(
            pack_timers::declaration(),
            pack_timers::body(),
            pack_timers::forms,
        )
        .pack(
            pack_room_participation::declaration(),
            pack_room_participation::body(),
            room::forms,
        )
        .pack(
            pack_themes::declaration(),
            pack_themes::body(),
            pack_themes::forms,
        )
        // Objective 52: last, after release (whose test names every pack linked before it), timers and room.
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

/// `code` is linked for the names `workspace` declares against it (the undo of a save is `code.change.withdraw`); its
/// verbs are not read as JSON at the door yet: it walks no form.
fn code_forms(_: &mut host_node::forms::Forms) {}

/// The hook enqueues `budget.tell` internally. Its payload has no standalone caller form.
fn budget_forms(_: &mut host_node::forms::Forms) {}

/// The rest of the packs of the tree, by their crates' names, then the wires not linked above. One pack is not here,
/// `pack-tagging` (`tag`): its `declaration` hears `talk.turn` and `talk.message`, kinds `talk` does not declare, and
/// the core refuses such a build at every open (`pack.unknown_reference`). Its `declaration_beside_keeper` hears
/// neither, and no program links it yet.
fn rest_of_the_tree() -> Linked {
    let rest = Linked::default()
        .declaration(pack_ads::declaration())
        .pack(pack_affect::declaration(), pack_affect::body(), no_forms)
        .declaration(pack_agent_buyers::declaration())
        .pack(
            pack_agent_health::declaration(),
            pack_agent_health::body(),
            no_forms,
        )
        .pack(
            pack_agent_voices::declaration(),
            pack_agent_voices::body(),
            no_forms,
        )
        .pack(
            pack_app_runtime::declaration(),
            pack_app_runtime::body(),
            no_forms,
        )
        .pack(pack_booking::declaration(), pack_booking::body(), no_forms)
        .pack(
            pack_browser_automation::declaration(),
            pack_browser_automation::body(),
            no_forms,
        )
        .pack(
            pack_build_cache::declaration(),
            pack_build_cache::body(),
            no_forms,
        )
        .pack(
            pack_calendar::declaration(),
            pack_calendar::body(),
            no_forms,
        )
        .pack(
            pack_call_volume::declaration(),
            pack_call_volume::body(),
            no_forms,
        )
        .pack(
            pack_channel_identity::declaration(),
            pack_channel_identity::body(),
            no_forms,
        )
        .pack(
            pack_channels::declaration(),
            pack_channels::body(),
            no_forms,
        )
        .pack(
            pack_clipboard::declaration(),
            pack_clipboard::body(),
            no_forms,
        )
        .declaration(pack_coach::declaration())
        .pack(
            pack_code_verification::declaration(),
            pack_code_verification::body(),
            no_forms,
        )
        .pack(
            pack_commitments::declaration(),
            pack_commitments::body(),
            no_forms,
        )
        .declaration(pack_companion_care::declaration())
        .pack(
            pack_compliance::declaration(),
            pack_compliance::body(),
            no_forms,
        )
        .pack(
            pack_correction_record::declaration(),
            pack_correction_record::body(),
            no_forms,
        )
        .pack(
            pack_critic_review::declaration(),
            pack_critic_review::body(),
            no_forms,
        )
        .pack(pack_crm::declaration(), pack_crm::body(), no_forms)
        .pack(
            pack_delivery_policy::declaration(),
            pack_delivery_policy::body(),
            no_forms,
        )
        .declaration(pack_discovery::declaration())
        .pack(
            pack_document_editing::declaration(),
            pack_document_editing::body(),
            pack_document_editing::forms,
        )
        .pack(
            pack_document_seal::declaration(),
            pack_document_seal::body(),
            no_forms,
        )
        .pack(pack_e_sign::declaration(), pack_e_sign::body(), no_forms)
        .pack(
            pack_egress_policy::declaration(),
            pack_egress_policy::body(),
            no_forms,
        )
        .pack(
            pack_entity_resolution::declaration(),
            pack_entity_resolution::body(),
            no_forms,
        )
        .pack(
            pack_experiment_loop::declaration(),
            pack_experiment_loop::body(),
            training::experiment,
        )
        .pack(
            pack_google_workspace::declaration(),
            pack_google_workspace::body(),
            no_forms,
        )
        .pack(
            pack_grant_slate::declaration(),
            pack_grant_slate::body(),
            no_forms,
        )
        .pack(pack_hubs::declaration(), pack_hubs::body(), no_forms)
        .pack(
            pack_lane_economy::declaration(),
            pack_lane_economy::body(),
            no_forms,
        )
        .pack(
            pack_lens_adoption::declaration(),
            pack_lens_adoption::body(),
            no_forms,
        )
        .pack(pack_linear::declaration(), pack_linear::body(), no_forms)
        .pack(
            pack_linkedin::declaration(),
            pack_linkedin::body(),
            no_forms,
        )
        .pack(
            pack_local_inference::declaration(),
            host_node::local_models::LocalInferenceBody::unavailable(),
            pack_local_inference::forms,
        )
        .pack(pack_mail::declaration(), pack_mail::body(), no_forms)
        .pack(
            pack_maker_feedback::declaration(),
            pack_maker_feedback::body(),
            no_forms,
        )
        .pack(
            pack_meetings::declaration(),
            pack_meetings::body(),
            no_forms,
        )
        .pack(
            pack_merge_queue::declaration(),
            pack_merge_queue::body(),
            no_forms,
        )
        .pack(
            pack_model_training::declaration(),
            pack_model_training::body(),
            training::train,
        )
        .pack(
            pack_native_mail::declaration(),
            pack_native_mail::body(),
            no_forms,
        )
        .declaration(pack_offer::declaration())
        .pack(
            pack_outcome_attribution::declaration(),
            pack_outcome_attribution::body(),
            no_forms,
        )
        .declaration(pack_owner_ops::declaration())
        .pack(pack_persona::declaration(), pack_persona::body(), no_forms)
        .pack(
            pack_personal_asr::declaration(),
            pack_personal_asr::body(),
            no_forms,
        )
        .pack(
            pack_phone_line::declaration(),
            pack_phone_line::body(),
            no_forms,
        )
        .pack(
            pack_rented_machine_providers::declaration(),
            pack_rented_machine_providers::body(),
            no_forms,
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
            no_forms,
        )
        .pack(
            pack_saved_query::declaration(),
            pack_saved_query::body(),
            no_forms,
        )
        .declaration(pack_search_visibility::declaration())
        .pack(
            pack_seat_attach::declaration(),
            pack_seat_attach::body(),
            no_forms,
        )
        .pack(
            pack_seat_endpoint::declaration(),
            pack_seat_endpoint::body(),
            no_forms,
        )
        .pack(
            pack_self_heal::declaration(),
            pack_self_heal::body(),
            no_forms,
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
            pack_span_summary::declaration(),
            pack_span_summary::body(),
            no_forms,
        )
        .pack(
            pack_speaker_recognition::declaration(),
            pack_speaker_recognition::body(),
            no_forms,
        )
        .pack(
            pack_standing_questions::declaration(),
            pack_standing_questions::body(),
            no_forms,
        )
        .pack(
            pack_task_types::declaration(),
            pack_task_types::body(),
            no_forms,
        )
        .pack(
            pack_tool_connectors::declaration(),
            pack_tool_connectors::body(),
            pack_tool_connectors::forms,
        )
        .pack(
            pack_training_share::declaration(),
            pack_training_share::body(),
            no_forms,
        )
        .pack(
            pack_trusted_contact::declaration(),
            pack_trusted_contact::body(),
            no_forms,
        )
        .pack(
            pack_typed_judgments::declaration(),
            pack_typed_judgments::body(),
            training::judge,
        )
        .pack(
            pack_vault_federation::declaration(),
            pack_vault_federation::body(),
            no_forms,
        )
        .pack(pack_voice::declaration(), pack_voice::body(), no_forms)
        .pack(
            pack_web_access::declaration(),
            pack_web_access::body(),
            pack_web_access::forms,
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

/// For a pack whose crate walks no form yet: at the door its verbs are read by shape or take `args_raw`.
fn no_forms(_: &mut host_node::forms::Forms) {}
