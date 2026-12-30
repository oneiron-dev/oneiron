# pack-sandbox-runner: the in-program fence

## START admission and evidence (SBX-N1, SBX-N2, SBX-N3)

The Gate serves the runner port with the host's local runner. A caller supplies its guest's origin beside START
(`runner::with_guest_origin`); omission means Foreign. No origin, setting or proof is read from guest bytes.
The Gate reads the fence, unproved-fence, payment-key and network settings in force, and passes them with the
pinned START to the interpreter. The port's stored forms are unchanged. Bare `load` still refuses every guest.

`InProgram::load_with_context` admits Own or explicitly permitted Foreign code, checks the guest, input and
imports against START, and spends load fuel from the step budget. `sandbox.fences` and admission share the
unproved-fence rule, labels, network and payment-key decision. No interpreter import lends a key by itself.
A missing host probe never counts as proof. The host checks `/dev/kvm` and installed runtimes and caches the
native interpreter's readiness result. The probe runs a bounded program, answers its named import locally,
checks the exact output and checks that the guest ended. It is not a test of a JS engine or a container launch.

On admission `sandbox.manifest` records the actual fence, proof status, step fuel, memory limit, effective
network, code hash and labels, never input or output. It lives on the Gate's START binding, not in a new vault
row. A caller can collect it beside the step with `with_manifest`. Refusal at load records nothing.

| Behaviour | Test |
|---|---|
| Own, fuel, bare load and the Foreign floor | `in_program_fence_admits_own_code_enforces_fuel_and_refuses_foreign_under_default_floor` |
| Probed fences and unproved labels | `sandbox_fences_reflects_probed_capabilities_and_omits_unproven_label_when_proved` |
| The admitted START's record | `sandbox_guest_start_records_manifest_with_fence_budget_hash_and_labels` |
| Policy and record agree | `load_with_context_policy_fails_closed_and_matches_recorded_manifest` |

## Historical notes: the first build and its first mend

The measurements and gate status below describe the original fail-closed implementation, before contextual START.

## The three numbers (on the builders' machine)

- SMALL CODE: the first build added 680 lines of Rust code (lib 139, forms 199, interpreter 186, body 119,
  declaration 50, less the old lib's 13) beside the 1,493 of the pure modules ported ahead (`PORTED.md`). The first
  mend adds 116 lines of code and 200 of tests (the crate's code 2,178 lines, its tests 2,150; the crate 4,328).
  `guest_frame` is split: the codec 256 lines, `proposal_receiver` 782.
- GOOD FOR CI: `cargo check -p pack-sandbox-runner` after a one-line edit 1.04 s, its tests 13.49 s
  (`tools/crate_seconds.sh`, three runs, the median, with the machine's load average between 38 and 60 at the time; the first build
  measured 0.26 to 0.28 s and 2.95 to 3.13 s on a quieter machine).
- UNTANGLED: the crate names `core-pack-api` and no other crate of the core (dev-dependencies: `proofs-host`, the core
  crates the tests name, `proptest`). Files opened outside the folder: 24 in the first build, 10 in the first mend.

## Where this pack stood at the first mend (runner join, J1)

The Gate serves the runner port (`gate.sandbox_runner`: start, resume, drop) itself, with the interpreters the host
hands it by fence name. This pack gives the fence inside the program ONE interpreter, `InProgram`
(`core_pack_api::runner::InProgramFence`), and its guest format (`forms::GuestProgram`). No verb of this pack starts a
guest (CHOICE[SBX-1]: the brief's fallback `sandbox.start` and `sandbox.resume` is not built). The interpreter is
handed code, input and fuel only: not the caller, not the START's imports, no Setting. So its load refuses every
guest until the core hands it those (`sandbox.fence_not_admitted_here`), and:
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
format is the pack's own and small; a caller that needs JavaScript waits for that engine. PLAINLY: the in-program
fence of this pack is its OWN interpreter (the plan's "Now" part), NOT a port of the old Wasm and JavaScript fence;
those, the small machine and the container are the strong fences of the host's process join (J5). A step that runs
out of fuel ENDS the guest between two ops: there is no safe point to resume from (old FIX 7703 kept the step and
resumed); an import answered before it stays answered once and the guest runs no further.

## The fence's decisions (every branch that decides "may this guest run here, behind what"; each fails closed)

| Branch | Where | Test |
|---|---|---|
| Own code gets the in-program fence, labelled unproved | `body::fence_for` | `the_pack_is_installed_and_used_with_no_step_by_hand` |
| Foreign code with no strong fence under the default floor: refused `sandbox.no_fence_here`, naming the key | `body::fence_for` | `sentence_4_the_packs_judgement_refuses_foreign_code_with_no_strong_fence_and_admits_the_in_program_fence_only_when_the_owner_lowers_the_key` |
| A floor of `microvm`, `microvm_else_container` or a value that does not read: refused | `fence_choice::ForeignFenceFloor::from_name`, `body::fence_for` | `sentence_4_...` (the loop of three) |
| The Owner's `in_program`: runs in-program with `sandbox.foreign_code_reaches_the_engine` | `body::fence_for` | `sentence_4_...` |
| The Owner's `none`: no fence (`sandbox.fence.none`), labelled `fence_unproven` and the taint line, never the in-program fence in its place; a strong fence still wins where one starts | `fence_choice::choose_fence`, `body::fence_for` | `the_owners_none_gives_no_fence_where_no_strong_fence_can_start`, `sentence_4_...` |
| No fence is no proved fence: `refuse` refuses it, the payment key needs the Owner's key | `body::fence_for` | `sentence_4_...` |
| A strong fence chosen on this core: refused (never reached: none stands here before J5) | `body::fence_for` match | `on_this_core_a_guest_gets_the_in_program_fence_or_none_at_all` |
| EVERY guest handed to the fence a host is given: refused `sandbox.fence_not_admitted_here`, no fuel spent, no guest step (FAIL CLOSED until SBX-N2, SBX-N3) | `InProgram as InProgramFence` | `the_in_program_fence_refuses_every_guest_until_the_core_hands_it_the_origin_and_the_keys`; through the host `a_start_that_skipped_sandbox_fences_under_the_default_keys_is_refused_and_no_guest_step_runs` |
| An unproved fence under `refuse` or a value that does not read: refused `sandbox.unproven_fence_refused`, own code too | `body::fence_for` | `sentence_4_...` (the loop of two) |
| The in-program fence is NOT proved in this build (its readiness probe is not run) | `body::IN_PROGRAM_PROVED` | `the_pack_is_installed_and_used_with_no_step_by_hand` |
| A payment key is lent only on a proved fence or with the Owner's key on | `body::fence_for` | `sentence_4_...` (default false, then true) |
| Network: own code none; foreign the key; a value that does not read `none` | `body::fence_for` | `the_pack_is_installed...`, `sentence_4_...` |
| The load links only the imports the program names; another is refused `sandbox.import_not_allowed` | `GuestProgram::read` | `sentence_5_...`, `the_load_refuses_...` |
| An import the START does not name: the Gate's `gate.runner_import_not_named`, the caller never handed it | the Gate | `sentence_5_part_an_import_the_start_does_not_name_is_refused_with_the_gates_word` |
| Not this format, a byte after the form, an import table naming one twice, a program past 64 MiB, past 2^20 ops or imports (counted while read): `sandbox.guest_unknown` | `GuestProgram::read`, `forms::bounded` | `the_load_refuses_what_is_no_program_of_this_format_and_an_import_it_does_not_link` |
| The load's fuel not covered: `sandbox.fuel_spent_at_load` | `InProgram::load_guest` | `the_load_refuses_...` |
| The input past the memory budget: refused at the load | `InProgram::load_guest` | `each_trap_of_a_step_ends_the_guest_with_its_word` |
| Fuel spent: out of budget between two ops, never inside an import, checked before the op is copied; the guest ends | `Guest::run_op` | `a_step_out_of_fuel_stops_between_two_ops...` |
| The stack past the memory budget, an empty stack, an answer not asked, args or output past 8 MiB, no `Done`, a step after the end | `Guest` | `each_trap_of_a_step_ends_the_guest_with_its_word`, the two properties |
| A refused import or one done and not at hand: the guest ends with the caller's word, never an empty output | `Guest::step` | `each_trap_of_a_step_ends_the_guest_with_its_word` |

## The gate, sentence by sentence (brief section 6)

| Sentence | Result | Test or need |
|---|---|---|
| 1. two import steps, then done | NOT PASSED through the host: the fence fails closed (no foreign code runs in this process on a default that must refuse it); the steps are proved on the interpreter alone (`a_guest_asks_one_import_twice_then_ends_with_both_answers`) | SBX-N2 |
| 1. one `sandbox.manifest` naming fence, budget, hash | NOT PASSED | SBX-N1 |
| 2. stop after the first import, start again, feed the journal: same output, effect once | NOT PASSED | G40's family (the caller's stable journal). What holds today (page 37): inside one open vault the Gate replays a re-run's guest and checks each import's digest; after a reopen nothing is kept. This pack's part: its guest is deterministic (property `a_guest_replayed_asks_the_same_imports`) |
| 3. a sandboxed BODY of a pack through the port, the Gate its caller | NOT PASSED | the declaration names `BodyForm::Compiled` only; the Gate is no caller of the runner for a body (G23's body half) |
| 3. after a close, a reopen and a tick no instance lives; the next call starts the guest again | PART: a guest left WAITING on an import is gone when its act ends and after a close, a reopen and a tick, and the next call starts it again (`sentence_3_a_guest_left_waiting_on_an_import_is_gone_when_its_act_ends_and_after_a_close_a_reopen_and_a_tick`, a guest of the test's own kind); with this pack's fence NOT PASSED (it admits no guest) | SBX-N2 |
| 4. foreign code with no strong fence: `sandbox.no_fence_here`; the Owner's `in_program` runs it with the taint line | PART: PASSED in this pack's judgement (`sentence_4_...`); NOT PASSED on the guest's path | SBX-N2; the strong fences J5; the receipt and the vault's status lines SBX-N2 |
| 5. a reader who may not read the caller's run gets no manifest | NOT PASSED | SBX-N1 |
| 5. an import not admitted is refused | PART: refused by the GATE's word `gate.runner_import_not_named` (the START's list; `sentence_5_part_an_import_the_start_does_not_name_is_refused_with_the_gates_word`), not this pack's: its load is not handed the START's list, so `sandbox.import_not_allowed` covers only the guest's own table (a unit test) | SBX-N3 |
| 6. erase the caller's run: its manifests gone | NOT PASSED | SBX-N1 (no manifest is written) |
| 7. a guest with a slip, the broker, a file of the host, payment keys | NOT PASSED | G123, G25, J5; the money half SBX-N2: the payment key rule is only the fences answer (`sentence_4_...`), not on the guest's path; it holds today only because the fence admits no guest |
| 8. nothing is written for a guest | PART: a guest's run through the Gate's runner writes no row by itself and leaves its input and output in none (`a_guests_input_and_output_stay_in_no_stored_row_after_its_run_with_the_body_switched_off`, a guest of the test's own kind: this pack's fence admits none) | |
| 8. what a foreign guest wrote to files comes back as proposals | NOT PASSED | J5 (a guest that writes files runs behind a strong fence; the port's `Done` carries output bytes only). The pure rules are ported (`proposed_change`, `overlay_entries`, `proposal_receiver::ProposalReceiver`) |

The four every pack owes: installed and used with no step by hand (`the_pack_is_installed_and_used_with_no_step_by_hand`);
close, reopen, tick (`sentence_3_...`); a second reader (the pack writes no row and its one verb answers no content:
nothing to withhold until the manifest exists, SBX-N1); what stays (`a_guests_input_and_output_stay_in_no_stored_row_after_its_run_with_the_body_switched_off`).

## Old lines

| Piece | Old | New |
|---|---|---|
| The fence inside the program, as this pack's OWN interpreter (the rules kept: link only the imports named, a fresh guest per start, no WASI; NOT kept: the stop at a safe point, a step past fuel ends the guest) | `AR/wasmtime_runtime/mod.rs` 688, `typed.rs` 400, `isolated.rs` 75, `AR/wasmtime_boundary.rs` 320, `AR/quickjs.rs` 103 (1,586; the engine itself not carried) | interpreter 186, forms 168 |
| The declaration, the port's shape | `SB/adapter.rs` 119, `SB/microvm/adapter.rs` 379, `SB/microvm/handle.rs` 244, `SB/mod.rs` 70, `SB/microvm/mod.rs` 70, `SB/contract.rs` 27 (REWRITE: the port is the core's) | lib 151, declaration 50, body 119 |
| The pure modules | `PORTED.md` (about 1,785) | 1,493 |

## What stays after an erase

This pack writes no row. A guest's input and output stay in no stored row and no large bytes after its run (scanned).

## What was NOT done at the first mend

- The manifest (SBX-N1), the foreign fence on the guest's path (SBX-N2), the budget as keys and link-time admission
  against the START (SBX-N3): not declared, so `sandbox.step.fuel`, `sandbox.step.memory`, `sandbox.step.deadline`
  (its default would be none, R4) are not keys of 0.1.0.
- The two strong fences and the guest share keys (`sandbox.guest.*`, `sandbox.bridge.wait`): J5.
- For J5: `container_run::CONTAINER_GUEST_UID` (10001) is the old code's one uid for every container guest. Issue
  #10493 asks for a DISTINCT uid for each guest, taken from a range that starts at 65536 and ends below 2^31 (the
  caller's leased range; one below 65536 refused). Nothing starts a container before J5; the container fence takes it
  then.
- The fail-closed fence: the in-program fence admits no guest until SBX-N2 (the START's origin, and the Gate applying
  this pack's decision with the taint on the receipt) and SBX-N3 (the START's imports and the Settings at the load).
- The Wasm engine and the JavaScript interpreter of the old fence inside the program: to be measured first (brief
  section 7); the readiness probe and the pin of `interpreter_pin` wait for them, so the in-program fence is unproved.

## Names others lean on

See `NAMES.md` in the job folder: the guest format, the interpreter, `sandbox.fences` and its forms, the four keys, the
words, the manifest's published form.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. The first five breaks were made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: Only a guest that exited 0 leaves proposals for the caller to collect; a failed guest's proposals are not kept. Guard: `container_run::tests::only_a_guest_that_exited_0_leaves_proposals_to_collect`. Break: in `src/container_run.rs`, `container_run_end`, `keep_proposals: exit.status == 0,` becomes `keep_proposals: true,`.
- **read/write beyond grant**: A guest path is canonical: no empty, dot or dotdot component, so it cannot climb out of its mount. Guard: `guest_path::tests::a_guest_path_with_a_dotdot_component_is_refused`. Break: in `src/guest_path.rs`, `parse_guest_path`, `if every().any(|part| part.is_empty() || part == "." || part == "..") {` becomes `if every().any(|part| part.is_empty() || part == ".") {`.
- **read/write beyond grant**: The small machine's root drive is read-only, so a guest cannot write the host's rootfs image. Guard: `microvm_launch::tests::the_machine_has_a_read_only_root_and_no_network_device`. Break: in `src/microvm_launch.rs`, `machine_config`, `"drives": [{"drive_id": "rootfs", "path_on_host": "/rootfs", "is_root_device": true, "is_read_only": true}],` becomes `"drives": [{"drive_id": "rootfs", "path_on_host": "/rootfs", "is_root_device": true, "is_read_only": false}],`.
- **read/write beyond grant**: A guest file proposal is kept only for a path under the workspace mount, one effect per path. Guard: `proposal_receiver::tests::a_guest_proposal_is_kept_only_under_the_workspace`. Break: in `src/proposal_receiver.rs`, `open_file`, `if path.mount() != GuestMount::Workspace || !self.occupied.insert(path.as_str().to_owned())` becomes `if !self.occupied.insert(path.as_str().to_owned())`.
- **sole-copy data lost**: A guest step error drops every proposal of the run and rolls its tree back to the snapshot. Guard: `proposal_receiver::tests::a_guest_step_error_drops_every_proposal_and_rolls_the_tree_back_to_the_snapshot`. Break: in `src/proposal_receiver.rs`, `receive`, `self.drop_proposals();` becomes `let _drop_proposals = ();`.
- **read/write beyond grant**: `InProgram::load_with_context` refuses foreign code unless `sandbox.foreign.fence` admits `in_program`. Guard: `tests/sandbox/main.rs::gate::in_program_fence_admits_own_code_enforces_fuel_and_refuses_foreign_under_default_floor`. Break: in `src/interpreter.rs`, `load_with_context`, `if choose_fence(origin, floor, FencesHere::default()) != Ok(Fence::InProgram) {` becomes `if false && choose_fence(origin, floor, FencesHere::default()) != Ok(Fence::InProgram) {`.
