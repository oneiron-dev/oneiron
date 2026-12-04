# Draft of a heal: a fix of a model finding's producer

Read by `recipes/issues.md`. From old `crates/oneiron/src/dreamer_runner/maintenance/coach_diagnostic.rs` and the
author's `draft_producer_fix` in `coach_heal.rs`.

1. The producer (a policy file or a config) is bound by the engine from the finding's recorded links, at its exact
   revision. You never name it. A finding whose links prove none is `Unknown`: ask with `tasks.ask` which producer to fix.
2. Draft a change against that exact base revision, reading the cause as data.
3. The draft is filed for the owner, as the repair of the finding (`heal.observe`, `heal.repair.link`), and never
   applied by you. When you cannot draft, the finding files with its fix left out, saying so.
4. Whether a fix took effect is read later, by `issues` step 6 through `heal.diagnostics.list`, from the producer's
   revision in force, never from your word.
