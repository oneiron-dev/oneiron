# proofs-host

Pack and host tests share this crate as a development dependency. Start with
`Vault::open(Build::default().with_pack(declaration(), body()))`, then call
`vault.install(&declaration())`. Installation and permission changes go through
the same Gate as the behavior under test.

## Choosing a fixture

| Test subject | Entry point | Source |
| --- | --- | --- |
| Host lifecycle, store inspection, subprocesses | `Machine`, `open`, `output_of` (ph-10) | [lib.rs](src/lib.rs) |
| Calls, signatures, grants, held acts, settings and receipts | `Vault`, `Build`, `let_in`, `settled` | [vault.rs](src/vault.rs), [people.rs](src/people.rs), [openings.rs](src/openings.rs) |
| A metered act's hold, run and close, and subscriptions | `with_gate`, `with_subscriber`: the host is closed meanwhile | [vault.rs](src/vault.rs) |
| Persisted rows | `stored_rows` leaves the vault closed. `rows_and_reopen` returns a snapshot and reopens the vault. | [vault.rs](src/vault.rs) |
| Replication or restoration | `pair_a_second_machine`, `exchange_with`, `restore_on_a_new_machine` | [second_machine.rs](src/second_machine.rs), [archive.rs](src/archive.rs) |
| Power and role checks on a group of verbs | `Openings`, `overlaid`, `Steered` | [openings.rs](src/openings.rs), [steered.rs](src/steered.rs) |
| Agent runs and nested calls | `Runs`, `calling_any` | [running_pack.rs](src/running_pack.rs), [calling_pack.rs](src/calling_pack.rs) |
| Model requests and workers | `BodyAlone`, `TextServer`, `DecisionServer` | [models.rs](src/models.rs) |
| A separate host process, its doors and paired machines | `Home`, `Seat`, `Joined` | [program.rs](src/program.rs), [joined.rs](src/joined.rs) |
| Installed jobs and local scopes | `Served`, `Company`, `NativeLead`, `Trainer` | [seats.rs](src/seats.rs), [native_lead.rs](src/seats/native_lead.rs), [trainer.rs](src/seats/trainer.rs) |
| Kit, phone and resident programs | `Kit`, `Phone`, `House` | [kit.rs](src/kit.rs), [native.rs](src/native.rs) |

The integration tests in `tests/host_suite` exercise run cuts and proposals
through enrolled device keys. Their shared setup lives in [runs.rs](tests/host_suite/runs.rs).
The example packs retain their full declarations so grants and pins stay stable.
Each fixture implements the calls used by its scenarios.

## Example packs in `tests/example_packs/`

| Contract | Example | Where to see it in use |
| --- | --- | --- |
| Nested calls and holds | `model_hub.rs` | `held_cover_limits.rs` (approval amounts and scanning held and waiting inputs) |
| A heard change | `labels.rs` | `heard_change.rs` retains two ignored cases (ph-13, ph-14) |
| A pack reading another pack's rows | `shelf_watch.rs` | `heard_table_read_by_sources.rs` |
| Memory and Settings | `library.rs` | `memory_from_a_body.rs`, `setting_at_a_row.rs` |
| Admission and agent powers | `scouts.rs` | `pack_tap_narrowed.rs` |

## Points (`id | kind | weight | one line`)

ph-1 | CROSS-NOTION | medium | A call a paired machine makes of a pack's write verb is HELD for a person, and the ask it opens on that machine is not shown to the Owner on the first machine after the copies rest (nor to another person on the paired machine). So a test cannot yet have a person answer it: `as_this_machine` proves the proof of the machine and the hold, not what the body does after a yes. The failing sentence is kept as an ignored test of the mail pack (`fetch_callers::the_ask_of_a_paired_machines_held_fetch_reaches_the_owner_and_his_yes_lets_it_run_by_hand`).
ph-9 | SILENT | medium | A copy that joined brings the defaults of its build into force at its next open: before it, a person's Grant by a role is not in force on the paired machine (a call of theirs is refused for a missing power that the first machine finds). The helper does NOT hide it: the failing sentence is the ignored test `set_up::a_members_grant_is_in_force_on_a_paired_machine_once_the_copies_rest`. A test that needs a person on the second machine today calls `second.reopen()` after the exchange.
ph-2 | CONTRACT-GAP | light | MENDED in the core (need G1): a body that waited on a held inner act is now answered with the inner act's output once the act is approved; `fetch_callers::another_pack_is_handed_the_fetchs_output_once_the_owner_said_yes` of the mail pack passes without its ignore mark.
ph-3 | SILENT | light | A job that waits on a held inner act can outlive its try's lease: the next tick refuses once with `run.lease_over` and the work is taken again. `ticks` would fail on it; such a test uses `ticks_and_refusals` and allows that word alone.
ph-4 | SILENT | light | The calling pack's job is armed at its install and fires at that tick: `install` returns the report that holds its first receipt.
ph-5 | TYPE-GAP | light | "Who calls" is `Option<KeyHandle>`: `None` is the key this machine signs with (the Owner's on the vault's first machine, the machine's own on a paired one). A type that says so by name would read better; it is kept because seventy tests of the mail pack are written against it.
ph-6 | ORDER | light | The base host's tests name this crate, and this crate names the base host: a dev-dependency cycle, which Cargo allows. A check of `host-node` alone does not reach this crate.
ph-7 | SILENT | light | `holds` is `proofs_harness::recording::holds`: it panics on an empty value, where the mail pack's own copy answered false. No test passes an empty value.
ph-8 | SILENT | light | The machines of one test read one clock and share the keystore of the people's devices: a person let in on the first machine calls the second with the same key.
ph-10 | SILENT | medium | A test that runs another process and a test that closes and opens a vault must not meet: from its start until a moment after it runs its own program, the started process holds a copy of every lock file this process has open, so a keystore or a Store closed inside that moment is refused at its next open (`secret.keystore_locked`, "another process holds this keystore"). Seen in the host's tests, which run the host's program: 3 times in 140 runs with two test processes side by side. `output_of(command)` runs a process to its end under a lock that `open` and `Machine::closed_store` read (a lock held only while the process starts still failed once in 210 runs: the system lets the starter go on before the copies are closed). A test runs a process through it and never by `Command::output`; an open that goes round `open` is not kept apart.
ph-11 | SILENT | light | A vault of a test pairs ONE second machine (`pair_a_second_machine` asserts it): a second pairing would take the first pair's path and number two machines alike.
ph-12 | SILENT | medium | One run of a job leaves three receipts under the job's name in one tick: two whose actor is the machine (the try opened and closed) and one whose actor is the pack. A test that counts runs by the verb's name counts three; `tests/example_packs/heard_change.rs` counts the pack's own (`own_acts`). A helper of the crate for it is not built.
ph-13 | CROSS-NOTION | medium | In this set-up a row at a world (a note, a pack's label) does not reach the second paired machine after the exchange, while the Gate's own rows that name it do (the mark of what a pack was told, receipt lines): `pair_a_second_machine` pairs at the default of what a machine keeps. So "of two machines one labels" is proved only against a machine that never held the note; the stronger sentence is the ignored test `heard_change::on_two_paired_machines_that_both_hold_the_note_one_labels_not_both`.
ph-14 | CONTRACT-GAP | medium | A pack that hears is told nothing of the rows written before it came into force, and a hearing job cannot ask for them: the ignored test `heard_change::notes_written_before_the_pack_was_installed_are_told_to_it_at_its_first_tick`.
ph-15 | SILENT | light | After an Owner's erase the erased row's id stays in rows of the core's own (`gate.receipt_line`, `gate.receipt_line_here`, `gate.call`, `gate.measurement`, `memory.mark`, `replica.erase_carry`, `replica.erase_confirmation`); no content and no row or mark of a pack's stays. Ruled as intended: an id is a fingerprint of where a thing came from. `heard_change::a_note_the_owner_erased_...` names these tables.
ph-16 | SILENT | light | `done_or_confirmed` finds the ask by the held act's id, with the rule of `core_checkin::ask::ask_id` spelt in the helper (an ask's id is made from the held act and the effect). An act of the Owner's that is held because an INNER act is held has no ask under its own id: such a test answers with `confirm_the_one_open_ask`.
ph-6b | ORDER | light | The example pack that hears names the notes pack, so this crate's tests name `pack-notes`, whose tests name this crate: a second dev-dependency cycle of the kind of ph-6.
ph-17 | CONTRACT-GAP | medium | The base host has no door for the bring-in (`Gate::bring_in_archive` takes the Gate itself; `Host::gate` lends it to read): `restore_on_a_new_machine` opens the new machine's empty copy with the Gate's own `open`, as `Host::open` opens it, and closes it before the host opens it (`TRIAL[fo-c-proofs-1]`). A `Host::bring_in_archive` at the host's clock takes its place.
ph-18 | SILENT | light | A restored copy keeps no key of the Owner's (his key is made inside the first machine's keystore and no handle leaves it; the helper signs the bring-in with that keystore while the first vault is closed): a test reads the restored copy by the scan, not by his calls, and nothing here proves what it answers after a join.
ph-19 | SILENT | light | A member who holds no role and holds a Grant that names a risky key has her own signed `setting.set` go with no ask, as her other reversible work does (until 22 Dec 2026 it was HELD until the Owner's row "reversible work never asks"). Where a row of his asks, `set_signed` hands the hold back as the Gate answers it.
ph-20 | SILENT | light | `open_line_with_cap` names this machine as the line's issuer (no home is picked). Its test proves the line open and its cap standing as a row at the line's item; a paid act refused for want of room is a pack's sentence, as the core alone declares no paid verb.

## Trial points audited for Wave 0 strict marks gate

- **TRIAL[fo-c-gate-13c]** `proofs/proofs-host/tests/example_packs/import_admission.rs:36`: sync-install admission test ignored while pack-row values remain unsigned and do not travel.
