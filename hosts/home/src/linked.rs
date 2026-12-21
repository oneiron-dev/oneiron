//! The packs this program links: each declaration with its body and forms, or a declaration alone.
//! The Gate keeps each linked body inert until the Owner installs it with `pack.install`.

use core_pack_api::{FormWalker, WorkTry};
use host_node::program::Linked;
use pack_model_wire::Wire;

/// The packs of M1: talk, notes, recall, consolidation, the Dreamer, model routing, the Chat wire,
/// and claim extraction. Home also links the Responses and Messages wires.
/// Of M2 (the builders move in): agent definitions, the saved recipe an agent is made from, and the
/// agent loop, our own seat (one try at the door: `loop.try`). And tasks: the lane's table in the vault, a row of work as a task.
/// And `program`: a builder's program run in its worktree and the run kept (`program.run`, `program.read`). And `git`, the
/// git bridge: a seat's worktree of a repository on the machine (`git.worktree`), made by stock git through `program`'s port. And `codemode`: a program
/// that calls the vault's verbs, run behind the sandbox runner's fence where the host admits it.
/// Of M3 (the build moves in): `workspace`, a folder is a row (`workspace.folder.fill`, `.save`, `.read`), and `code`,
/// whose verbs `workspace` names.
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
        )
        .pack(
            pack_keepsake::declaration(),
            pack_keepsake::body(),
            pack_keepsake::forms,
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
