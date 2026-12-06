# pack-sandbox-runner: the first build

## The three numbers (on the builders' machine)

- SMALL CODE: this build adds 680 lines of Rust code (lib 139, forms 199, interpreter 186, body 119, declaration 50,
  less the old lib's 13) beside the 1,493 of the pure modules ported ahead (`PORTED.md`); tests added 533 (in the
  crate and through the host).
- GOOD FOR CI: `cargo check -p pack-sandbox-runner` after a one-line edit 0.26 to 0.28 s, its tests 2.95 to 3.13 s
  (`tools/crate_seconds.sh`, three runs); the crate 4,012 lines.
- UNTANGLED: the crate names `core-pack-api` and no other crate of the core (dev-dependencies: `proofs-host`, the core
  crates the tests name, `proptest`). Files opened outside the folder: 24.

## Where this pack stands in a guest's run (the core since the runner join, J1)

The Gate serves the runner port (`gate.sandbox_runner`: start, resume, drop) itself, with the interpreters the host
hands it by fence name. This pack gives the fence inside the program ONE interpreter, `InProgram`
(`core_pack_api::runner::InProgramFence`), and its guest format (`forms::GuestProgram`). No verb of this pack starts a
guest (CHOICE[SBX-1]: the brief's fallback `sandbox.start` and `sandbox.resume` is not built). The interpreter is
handed code, input and fuel only: not the caller, not the START's imports, no Setting. So:
- the manifest can not be written by this pack (nothing tells it of a START): SBX-N1;
- `sandbox.foreign.fence` is judged by `sandbox.fences` for a caller that asks, NOT on the guest's path (a START
  carries no origin): SBX-N2;
- an import the START does not name is the Gate's refusal (`gate.runner_import_not_named`); this pack's load refuses
  an import outside the guest's own table (`sandbox.import_not_allowed`).

## The guest format (`forms::GuestProgram`, version 1)

A stack machine: `Op::Input`, `Op::Bytes`, `Op::Concat`, `Op::Import(name)`, `Op::Done`. No loop, no branch, no file,
network, clock, random number or environment: a guest reaches nothing but its imports. Bounds: the program 64 MiB
(the old component bound), one import's arguments and the output 8 MiB (the guest protocol's frame), the guest's
data (its input and its stack) 64 MiB (the old `ComponentBudget.memory_bytes`, the interpreter's construction value);
2^20 ops and 2^20 imports, counted while the bytes are read (a ceiling that keeps the process alive: no program past it
could load under the Gate's 100,000 units of fuel). Fuel: one unit per op and
per KiB an op puts on the stack; the load spends one per op and per KiB of code (the Gate's runner gives a step
100,000). HONEST MEASURE: this is NOT the old Wasm engine with its JavaScript interpreter (`AR/wasmtime_runtime/`,
`AR/quickjs.rs`): no Wasm engine is in the workspace, and the brief (section 7) asks that it be measured first. The
format is the pack's own and small; a caller that needs JavaScript waits for that engine.

## The fence's decisions (every branch that decides "may this guest run here, behind what"; each fails closed)

| Branch | Where | Test |
|---|---|---|
| Own code gets the in-program fence, labelled unproved | `body::fence_for` | `the_pack_is_installed_and_used_with_no_step_by_hand` |
| Foreign code with no strong fence under the default floor: refused `sandbox.no_fence_here`, naming the key | `body::fence_for` | `sentence_4_the_packs_judgement_refuses_foreign_code_with_no_strong_fence_and_admits_the_in_program_fence_only_when_the_owner_lowers_the_key` |
| A floor of `microvm`, `microvm_else_container` or a value that does not read: refused | `fence_choice::ForeignFenceFloor::from_name`, `body::fence_for` | `sentence_4_...` (the loop of three) |
| The Owner's `in_program`: runs in-program with `sandbox.foreign_code_reaches_the_engine` | `body::fence_for` | `sentence_4_...` |
| The Owner's `none`: still the in-program fence, never no fence | `fence_choice::choose_fence` | `sentence_4_...` |
| A strong fence or no fence chosen on this core: refused (never reached: none stands here before J5) | `body::fence_for` match | `on_this_core_a_guest_gets_the_in_program_fence_or_none_at_all` |
| An unproved fence under `refuse` or a value that does not read: refused `sandbox.unproven_fence_refused`, own code too | `body::fence_for` | `sentence_4_...` (the loop of two) |
| The in-program fence is NOT proved in this build (its readiness probe is not run) | `body::IN_PROGRAM_PROVED` | `the_pack_is_installed_and_used_with_no_step_by_hand` |
| A payment key is lent only on a proved fence or with the Owner's key on | `body::fence_for` | `sentence_4_...` (default false, then true) |
| Network: own code none; foreign the key; a value that does not read `none` | `body::fence_for` | `the_pack_is_installed...`, `sentence_4_...` |
| The load links only the imports the program names; another is refused `sandbox.import_not_allowed` | `GuestProgram::read` | `sentence_5_...`, `the_load_refuses_...` |
| An import the START does not name: the Gate's `gate.runner_import_not_named`, the caller never handed it | the Gate | `sentence_5_an_import_not_admitted_is_refused_and_the_caller_sees_whose_word` |
| Not this format, a byte after the form, an import table naming one twice, a program past 64 MiB, past 2^20 ops or imports (counted while read): `sandbox.guest_unknown` | `GuestProgram::read`, `forms::bounded` | `the_load_refuses_what_is_no_program_of_this_format_and_an_import_it_does_not_link` |
| The load's fuel not covered: `sandbox.fuel_spent_at_load` | `InProgram::load` | `the_load_refuses_...` |
| The input past the memory budget: refused at the load | `InProgram::load` | `each_trap_of_a_step_ends_the_guest_with_its_word` |
| Fuel spent: out of budget between two ops, never inside an import | `Guest::run_op` | `a_step_out_of_fuel_stops_between_two_ops...`, `a_guest_past_the_fuel_of_a_step_ends_out_of_budget_through_the_host` |
| The stack past the memory budget, an empty stack, an answer not asked, args or output past 8 MiB, no `Done`, a step after the end | `Guest` | `each_trap_of_a_step_ends_the_guest_with_its_word`, the two properties |
| A refused import or one done and not at hand: the guest ends with the caller's word, never an empty output | `Guest::step` | `each_trap_of_a_step_ends_the_guest_with_its_word`; through the host `sentence_5_an_import_not_admitted_is_refused_and_the_caller_sees_whose_word` |

## The gate, sentence by sentence (brief section 6)

| Sentence | Result | Test or need |
|---|---|---|
| 1. two import steps, then done | PASSED (steps) | `sentence_1_a_guest_behind_the_fence_inside_the_program_calls_one_import_twice_and_returns` |
| 1. one `sandbox.manifest` naming fence, budget, hash | NOT PASSED | SBX-N1 |
| 2. stop after the first import, start again, feed the journal: same output, effect once | NOT PASSED | G40's family (the caller's stable journal). What holds today (page 37): inside one open vault the Gate replays a re-run's guest and checks each import's digest; after a reopen nothing is kept. This pack's part: its guest is deterministic (property `a_guest_replayed_asks_the_same_imports`) |
| 3. a sandboxed BODY of a pack through the port, the Gate its caller | NOT PASSED | the declaration names `BodyForm::Compiled` only; the Gate is no caller of the runner for a body (G23's body half) |
| 3. after a close, a reopen and a tick no instance lives; the next call starts the guest again | PASSED | `sentence_3_after_a_close_a_reopen_and_a_tick_no_guest_lives_and_the_next_call_starts_the_guest_again` |
| 4. foreign code with no strong fence: `sandbox.no_fence_here`; the Owner's `in_program` runs it with the taint line | PART: PASSED in this pack's judgement (`sentence_4_...`); NOT PASSED on the guest's path | SBX-N2; the strong fences J5; the receipt and the vault's status lines SBX-N2 |
| 5. a reader who may not read the caller's run gets no manifest | NOT PASSED | SBX-N1 |
| 5. an import not admitted is refused | PASSED, with the Gate's word `gate.runner_import_not_named` (the START's list) and this pack's `sandbox.import_not_allowed` (the guest's own table) | `sentence_5_an_import_not_admitted_is_refused_and_the_caller_sees_whose_word` |
| 6. erase the caller's run: its manifests gone | NOT PASSED | SBX-N1 (no manifest is written) |
| 7. a guest with a slip, the broker, a file of the host, payment keys | NOT PASSED | G123, G25, J5; the payment key rule of this pack is in `sentence_4_...` |
| 8. nothing is written for a guest | PART: PASSED for the in-program fence: a guest's run writes no row by itself and leaves its input and output in none (`a_guests_input_and_output_stay_in_no_stored_row_after_its_run_with_the_body_switched_off`) | |
| 8. what a foreign guest wrote to files comes back as proposals | NOT PASSED | J5 (a guest that writes files runs behind a strong fence; the port's `Done` carries output bytes only). The pure rules are ported (`proposed_change`, `overlay_entries`, `guest_frame::ProposalReceiver`) |

The four every pack owes: installed and used with no step by hand (`the_pack_is_installed_and_used_with_no_step_by_hand`);
close, reopen, tick (`sentence_3_...`); a second reader (the pack writes no row and its one verb answers no content:
nothing to withhold until the manifest exists, SBX-N1); what stays (`a_guests_input_and_output_stay_in_no_stored_row_after_its_run_with_the_body_switched_off`).

## Old lines

| Piece | Old | New |
|---|---|---|
| The fence inside the program (its rules: link only admitted imports, a fresh guest per start, fuel stop at a safe point, no WASI) | `AR/wasmtime_runtime/mod.rs` 688, `typed.rs` 400, `isolated.rs` 75, `AR/wasmtime_boundary.rs` 320, `AR/quickjs.rs` 103 (1,586; the engine itself not carried) | interpreter 186, forms 168 |
| The declaration, the port's shape | `SB/adapter.rs` 119, `SB/microvm/adapter.rs` 379, `SB/microvm/handle.rs` 244, `SB/mod.rs` 70, `SB/microvm/mod.rs` 70, `SB/contract.rs` 27 (REWRITE: the port is the core's) | lib 151, declaration 50, body 119 |
| The pure modules | `PORTED.md` (about 1,785) | 1,493 |

## What stays after an erase

This pack writes no row. A guest's input and output stay in no stored row and no large bytes after its run (scanned).

## What is NOT done

- The manifest (SBX-N1), the foreign fence on the guest's path (SBX-N2), the budget as keys and link-time admission
  against the START (SBX-N3): not declared, so `sandbox.step.fuel`, `sandbox.step.memory`, `sandbox.step.deadline`
  (its default would be none, R4) are not keys of 0.1.0.
- The two strong fences and the guest share keys (`sandbox.guest.*`, `sandbox.bridge.wait`): J5.
- The Wasm engine and the JavaScript interpreter of the old fence inside the program: to be measured first (brief
  section 7); the readiness probe and the pin of `interpreter_pin` wait for them, so the in-program fence is unproved.

## Names others lean on

See `NAMES.md` in the job folder: the guest format, the interpreter, `sandbox.fences` and its forms, the four keys, the
words, the manifest's published form.
