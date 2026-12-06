# pack-sandbox-runner: the pure modules ported ahead of the first build

Written before the first build (the first build's declaration, body and interpreter are in `NOTES.md`). The runner
port was then a name only in the core (need G23, since joined: J1); nothing below a host starts a process (the brief's
NEW line of section 5). What does not depend on the core is ported here, values in and values out.

Old paths are relative to the old repository at commit fc850abbb26. `AR/` is
`crates/oneiron-agent-runtime/src/code_sandbox/`, `SB/` is `crates/oneiron/src/code_sandbox/`. Every refusal is a
`&'static str` reason, the old one where the old code had one.

## One line per module

- `guest_frame` (the codec) and `proposal_receiver` (the receiver) | `AR/firecracker/protocol.rs` 1-700 (706) |
  `guest_frame_length([u8; 4]) -> Result<usize, &str>`,
  `decode_guest_frame(&[u8]) -> Result<GuestFrame, &str>`, `encode_host_frame(&HostFrame) -> Result<Vec<u8>, &str>`,
  `check_guest_start(component: &[u8], hello: &GuestFrame) -> Result<(), &str>`,
  `component_frames(&[u8]) -> impl Iterator<Item = HostFrame>`, `ProposalReceiver::new(base_files, tree: impl
  WorkspaceTree + Clone)`, `ProposalReceiver::receive(GuestFrame) -> Result<ReceiverStep, &str>` (steps: `OpenSpool`,
  `AppendToSpool`, `CloseSpool`, `DropSpool`, `Receipt`, `CredentialRead`, `Output`, `NoAnswer`,
  `Finished(GuestExit)`), `ProposalReceiver::spool_closed() -> Result<ReceiverStep, &str>` (the write is kept only
  after the caller's spool closed, as the old code finished the spool first; a step error or a nonzero finish rolls
  the tree back to the snapshot). KEPT since the first mend: the credential handle and operation checks of old
  `sandbox_credential.rs` (trimmed, not blank, no control character); the step is the read-only call |
  NOT KEPT: the deadline on each read and write and the cancel checks (the caller holds the stream, its deadline and
  its cancel); the 1 MiB bound on a program's source (the brief's section 9 does not carry it; the 8 MiB frame
  still bounds it); the broker call the old code built from the read (Secret's broker, G123); the shape of the tree (the guest contract's `WorkspaceShape`, which the brief says to read
  and not bring: the caller passes it in as `WorkspaceTree`, called at the old places in the old order); the lowering of each written file to an edit after `finish` (needs the spooled
  bodies: the spine calls `edit_lowering` per write, drops a write that lowers to no edit, and the run's "overlay
  dirty" is then `!changes.is_empty()`, not a field). A delete's "is in the base" is a set lookup (the old code
  scanned the base for each frame: quadratic).
- `guest_path` | `crates/oneiron-store/src/sandbox_path.rs` 10-150 (the part `protocol.rs` and `overlay.rs` call) |
  `parse_guest_path(&str) -> Result<GuestPath, &str>`, `GuestPath::{as_str, mount, relative}`,
  `GuestMount::{from_name, name}` | all rules kept in the old order; two NEW ceilings (rule 5): 4096 bytes a path and
  255 a component (the guest contract's own bounds).
- `edit_lowering` | `SB/proposal.rs` 129-243 (115) | `lower_whole_file_write(base: &[u8], body: &[u8]) ->
  Result<Option<WholeFileEdit>, &str>` | NOT KEPT: the base's content hash (the core's fingerprint, a1: the caller
  adds it); the reading in frames with a cancel point (the caller's); the spans are owned text (the old one kept views
  of the spool); the spooled variant for files larger than memory (`SB/proposal/spooled_edit.rs`) is the spine's.
- `proposed_change` | `SB/proposal.rs` 266-347 (82) and the path half of `AR/wasmtime_boundary.rs` 267-292
  (`validate_step_result`), one rule kept once | `ProposedChange::{Write, Delete, Rename, DirectoryOpaque}`,
  `check_proposed_change(CodeOrigin, &ProposedChange) -> Result<(), &str>` | NOT KEPT: the proposal's id and approval
  state (an id is the core's fingerprint; approval is Check-in's); the claim candidates of `validate_step_result`
  (`code-mode`'s and Memory's).
- `fence_choice` | `SB/microvm/backend.rs` 320-385 (66) | `choose_fence(CodeOrigin, ForeignFenceFloor, FencesHere)
  -> Result<Fence, &str>`, `choose_session_fence(CodeOrigin, FencesHere) -> Result<Fence, &str>`,
  `foreign_code_reaches_the_engine(CodeOrigin, Fence) -> bool`, `ForeignFenceFloor::from_name(&str)` (a value that
  does not read is the strictest) | NOT KEPT: the vendor branch (DROP row "rented sandboxes"); the probe of the
  virtualisation device (the host's; it hands `FencesHere` in); the development backend. A reading, marked
  `CHOICE[SBX-1-floor]`: `in_program` and `none` lower the floor, and a strong fence still wins where one can start.
- `microvm_launch` | `AR/firecracker/launch.rs` 213-276 (64), `AR/firecracker.rs` 455-466 (12),
  `AR/firecracker/config.rs` 72-160 (the checks that need no file, 89) | `check_guest_budget(GuestBudget)`,
  `check_jailer_settings(&JailerSettings)`, `check_executable_owner(uid, mode)`,
  `check_executable_ancestor(is_dir, is_symlink, uid, mode)`, `check_cgroup_controllers(&str)` (all `-> Result<(),
  &str>`), `machine_config(vcpus: u8, GuestBudget) -> serde_json::Value`, `jailer_arguments(vm_id, &JailerSettings,
  GuestBudget, cpu_millis) -> Vec<String>` | NOT KEPT: reading a file's metadata, `geteuid`, opening the device, the
  process's empty environment, closed standard streams and own process group (the host entry that starts the
  process, the NEW line of section 5, must keep them). The caller runs the two file checks after
  `check_jailer_settings`; the old code checked each program's path, then its file, in turn: only which reason wins
  differs.
- `overlay_entries` | `SB/microvm/overlay.rs` 196-390 (195) | `OverlayChanges::new(GuestMount)`,
  `OverlayChanges::folder_is_opaque(prefix) -> Result<(), &str>`, `OverlayChanges::entry(prefix, name: &[u8],
  EntryKind) -> Result<EntryStep, &str>`, `OverlayChanges::into_changes() -> Vec<ProposedChange>`,
  `opaque_from_attributes([Option<&[u8]>; 2]) -> Result<bool, &str>` | NOT KEPT: the walk itself, the root's checks
  and the reading of the attributes (files: the host's); the entry's name inside a reason (reasons are fixed text;
  the caller adds the name); a file's spool is opened by the caller after `EntryStep::SpoolFile` (the old code spooled
  before the conflict check; both refuse), and its write is kept only after `OverlayChanges::spool_closed(&path)`, as
  the old code kept it only after its spool. NEW ceiling: a folder past 4096 bytes of path is not walked.
- `container_run` | `AR/microvm/container.rs` 189-238 and 321-365 (95) | `container_guest(GuestBudget, relay_armed:
  bool) -> Result<ContainerGuest, &str>`, `container_run_end(Result<GuestExit, ExchangeRefusal>, abandoned: bool,
  output_failed: bool) -> ContainerRunEnd` (`Abandoned`, `Refused`, `Exited { exit, keep_proposals }`) | NOT KEPT: the
  check that a run is armed and not yet consumed (state of the process: the port's instance, G23); starting the
  container, its standard streams, the two copying threads and the watcher that holds it until its input closes and
  ends an abandoned one (FIX 8013, 8674): the host entry of section 5; the manifest's pressure record (the host's).
- `step_output` | `AR/wasmtime_runtime/mod.rs` 239-281 and 560-660 (144) | `HeldOutput::take(StepStream, &[u8]) ->
  Result<(), &str>`, `HeldOutput::into_deadline_outcome(&[&str]) -> Result<StepOutcome, &str>`,
  `HeldOutput::into_outcome(StepOutcome) -> Result<StepOutcome, &str>`, `step_deadline_observation(&[&str]) ->
  String` | NOT KEPT: the count of host calls in a step written to the log (FIX 8676: a notice, never a refusal; it is
  a figure, so it is the receipt's, not a meter of this crate). A file's frames are found by an index (the old code
  scanned the files for each frame). NEW ceiling: 64 MiB held for one step.
- `interpreter_pin` | `AR/quickjs.rs` 1-60 (60) | `check_interpreter_bytes(&[u8]) -> Result<(), &str>`,
  `check_readiness_probe(done, observation: &str, output_files: usize) -> Result<(), &str>` (a failure names which
  check failed in a fixed word, FIX 7262; the guest's own text is never in it), the probe's constants |
  NOT KEPT: the SHA-256 pin (hashing is the core's one place, a1: the caller compares the core's fingerprint with the
  pin); running the probe (it needs the engine); the probe's script still names the old host's imports
  (`vault.search`, `sandbox.fs.read_file`, ...): the spine names the port's imports there, with `code-mode`.

## Left for the spine (PORT rows, or parts of them, not taken here)

- The fence inside the program: `AR/wasmtime_runtime/mod.rs` (the engine, the store per request, the deadline at a
  safe point and not inside an import, FIX 7703), `typed.rs` (the import linker: the bridge to `code-mode`'s wire),
  `isolated.rs` (a process), `AR/wasmtime_boundary.rs` (the linker and the table of admitted imports: it needs the
  port's one shape, G23), `AR/quickjs.rs` (the compiled template kept once, a17). All of it calls the engine or the
  core; the Wasm engine is a dependency to measure first (brief section 7).
- The small machine: `AR/firecracker.rs` (boot, backend), `AR/firecracker/launch.rs` (run, watchdog, listener bound
  before boot, staging, custody), `AR/firecracker/config.rs` (file checks, artifact pins: hashing is the core's),
  `AR/firecracker/oci_session.rs`, `AR/firecracker/oci_mounts.rs`, `AR/firecracker/snapshot.rs` (files, processes,
  sockets): they wait for the host entry that starts a process (NEW line of section 5).
- The fenced container: the rest of `AR/microvm/container.rs` (a process, threads and the watcher of FIX 8013 and
  8674): the same host entry.
- The choice of fence: `SB/foreign.rs` (runs foreign code against a vault, an egress relay and credentials: the core
  and the broker, G25, G123).
- What a foreign guest wrote: `SB/proposal/body.rs`, `spool.rs`, `spooled_edit.rs`, `body/text.rs`,
  `SB/microvm/scratch.rs`, `SB/microvm/output.rs`, and the walk of `SB/microvm/overlay.rs` (files and spools).

## Numbers (on the builders' machine)

- Lines of Rust: code 1,493 (doc comments included), tests 1,306, in 11 files. The old lines these modules stand
  for: about 1,785.
- `cargo check -p pack-sandbox-runner`: 3.2 s cold (with `serde_json` and the contract below it).
- `cargo check -p pack-sandbox-runner` after a one-line edit: 0.17 s; `cargo test -p pack-sandbox-runner` after one:
  0.62 s (`tools/crate_seconds.sh`, median of 3). 49 unit tests.
- Outside crate: `serde_json` (the guest protocol's encoding, as the old code had it), from the workspace.
