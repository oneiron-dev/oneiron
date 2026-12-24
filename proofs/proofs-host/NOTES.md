# proofs-host

`cargo check -p proofs-host` after a one-line edit: 0.26 to 0.36 s. `cargo test -p proofs-host`: 3.6 to 4.2 s (33 tests, and
three ignored sentences; one test makes keys and certificates for the stand-in over TLS). Lines of Rust: 2,123, of which
the helpers under `src/` are 772 and the example packs with their tests under `tests/example_packs/` 1,100. Measured on the
builders' host with `tools/crate_seconds.sh proofs-host`, three times, while other builds ran. Before the example packs:
0.32 to 0.38 s, 2.4 to 2.6 s (5 tests), 915 lines. After the helpers packs asked for (archive and restore, the signed set, the line
with a cap): 0.30 s, 3.93 s, 3,675 lines as `tools/crate_seconds.sh` counts them, one run while other builds ran.

The set-up every pack's tests through the Gate share. A pack's tests name this crate in their dev-dependencies for the
machine, the vault, the calls and the stand-in service, and write none of it again. Nothing of the core, of the host
or of a pack names it outside its tests.

## What is here, and the test that uses each

| Helper | Where | Used by |
| --- | --- | --- |
| `Machine`: two folders, a set clock, `opening()`, `closed_store()`, `stored_rows()`, `a_stored_row_holds()` (body or key: "no row holds the login"), `a_stored_body_holds()` (bodies alone: "the pack kept the answer") | `src/lib.rs` | `hosts/node/tests/` (every test), `tests/set_up.rs` |
| `open`, `frame`, `owner_answer_on_host`, `owner_call` on a host a test holds itself | `src/lib.rs` | `hosts/node/tests/` |
| `output_of(command)`: runs another process to its end with no test's open beside it (ph-10) | `src/lib.rs` | `hosts/node/tests/host.rs` |
| `decode`, `done`, `refused`, `refused_with_receipt`, `holds` | `src/lib.rs` | the mail and notes packs' tests |
| `Build`: the packs compiled in, `with_pack`, `reaching` (a name led to the stand-in service), `reaching_over_tls` (the same over TLS, with the test's `Authority`) | `src/vault.rs` | the mail and notes packs' tests, `tests/set_up.rs` |
| `Vault`: a ROOTED vault opened through the base host; `owner`, `owner_answer`, `owner_frame`, `call`, `call_as`, `done_by` | `src/vault.rs` | the mail and notes packs' tests |
| `tick_after`, `ticks`, `ticks_and_refusals`, `tick_reports`, `close`, `reopen` | `src/vault.rs` | the mail and notes packs' tests |
| `install` (the core's verb and one tick; nothing by hand) | `src/vault.rs` | the mail pack's tests, `tests/set_up.rs` |
| `owner_person` (the proved actor of the Owner's own call, not the roster's first entry), `answer_the_ask_of(held)` (the ask of ONE held act, whatever else is open) | `src/vault.rs` | `tests/second_reading/` |
| `open_asks`, `answer_the_one_open_ask`, `confirm_the_one_open_ask`, `done_or_confirmed` (takes the verb; answers the ask of the held act it is handed and asserts that this call came back applied once), `give`, `never_ask_for_reversible_work`, `always_ask_for_reversible_work_of` (one person's; it gives the row's id) and `take_back_mode_row`, `erase`, `erase_confirmed`, `set`, `keep_what_was_sent` | `src/vault.rs` | the mail and notes packs' tests |
| `stored_rows`, `rows_of`, `tables_holding`: the scan of every stored row | `src/vault.rs` | the mail and notes packs' tests, `tests/set_up.rs` |
| `let_in`: a person invited, accepted, their key enrolled, a member's role given | `src/people.rs` | the mail and notes packs' tests, `tests/set_up.rs` |
| `pair_a_second_machine`, `exchange_with`, `exchange_after_an_erase_with`, `this_machine`, `as_this_machine` | `src/second_machine.rs` | `packs/pack-mail/tests/mail/fetch_callers.rs`, `tests/set_up.rs` |
| `joined::Joined`: two machines of one vault, each served by the program, the second joined at the level every joining machine starts with; `cut` and `mend` the link, `member` (a person both machines answer), `named` (wait until the second names a thing by its title) | `src/joined.rs` | `hosts/home/tests/mac_engine_join_and_serve.rs` |
| `calling_pack::calling(verb)`: a pack whose one verb (and job) calls a verb by name | `src/calling_pack.rs` | `packs/pack-mail/tests/mail/fetch_callers.rs`, `tests/set_up.rs` |
| `linking_pack::linking()`: a pack of entities linked by edges of its own, indexed for the graph; `node`, `held_node` (its holders alone read it) and `link` put them as the Owner | `src/linking_pack.rs` | `packs/pack-recall-ranking/tests/recall_ranking/walk.rs` |
| `keep_login`: a bearer login the Owner keeps for an account, bound to one host and the verbs named | `src/kept_login.rs` | `hosts/home/tests/limits_outside_packs.rs` |
| `Service`, `Route`, `Answer`, `Seen`, `Mode`, `Authority`, `Certified`, `an_address_that_refuses` of `proofs-outside-service`, joined in | `src/lib.rs` | the mail pack's and the host's tests |
| `archive` (the Owner's `replica.export`), `restore_on_a_new_machine(archive)` (a new machine's empty copy takes it in by the bring-in, proved by the Owner's key; read it by the scan) | `src/archive.rs` | need TASK-RESTORE (tasks), `tests/asked_by_packs/` |
| `call_signed` (a person's device signs each act the Gate asks of it, `gate.sign_this_first`, and the same call is told again), `set_signed` (a Setting set by the Owner or signed by a person; the Gate's answer as it is, its refusal included), `setting_key_power` (of `core-grant`: the power a Grant names a key by) | `src/vault.rs`, `src/lib.rs` | need PROOFS-SIGNED-SET (training-share), `tests/asked_by_packs/` |
| `open_line_with_cap(payer, unit, place, cap)` (`line.open` with this machine as its issuer, then `line.cap` at the line's item by `setting.set`), `LineId`, `Unit`, `UnitClass` of `core-line`, joined in | `src/vault.rs`, `src/lib.rs` | need CRIT-LINE-ROOM (critic-review), `tests/asked_by_packs/` |
| `Home::supplied()` (a vault the program serves on listeners it is handed, as `host update --now` starts one), `open_supplied` (the same vault served so again, after a stop), `ended` (the program ended well behind a stop the test told itself), `while_none_opens(work)` (starts programs while no test of the process opens a vault, ph-10) | `src/program.rs`, `src/lib.rs` | `hosts/home/tests/limits_core_and_hosts.rs`, `hosts/node/tests/update_live_swap.rs` |
| `definition(powers, dials)` and `Home::resident(folder, fields)` (a resident made from a definition, its wide admission given back), `Home::revoke(seat)` (every Grant of the seat's taken back), `Home::lose()` (the serving host is killed; `open` serves again), `Machine::rows_so_far()` (every row on the disk while a program of the door keeps it from answering) | `src/program.rs`, `src/lib.rs` | `hosts/home/tests/native_program_step.rs`; `src/seats/native_seat.rs` makes its resident so |
| `native::House::led_by_a_resident(dials, powers)` and `led_by(fields, powers)` (a resident leads P, of the usual definition with these dials or of one with these fields, and the profile a native clock wakes it by), `native::delivered(profile, turn)` (one wake of a native clock run in the test's own process), `native::in_a_house` (it prints each `told: ` line of the process it starts again, kills one that has not ended at its deadline and fails with what it printed, and a test started with `ONEIRON_STEP_PROFILE` has it on in its host), `native::in_a_house_within` (the same with a deadline of the test's own) | `src/native.rs` | `hosts/home/tests/native_program_step.rs`, `hosts/home/tests/native_program_connectors.rs`, `tests/a_test_run_again_has_a_deadline.rs` |
| `Home::reaching(name, service)` (a home that is served already leads a name to the stand-in service from now on) | `src/program.rs` | `hosts/home/tests/native_program_connectors.rs` |
| `seats::native_lead::NativeLead::of(line, grants)` (the native lead whose line is one act a step, a program, or a program in one fenced block; `open(grants)` is the first of them), `is_asked_of_the_tide` (the room, the notes and the task the classic question is answered from), `orders_ask_first`, `has_said`, `is_ended_by_hand`, `called(n)` (every call of the program of one ask, by its receipt) | `src/seats/native_lead.rs` | `hosts/home/tests/native_lead_program.rs` |
| `models::BodyAlone` (a body called by itself; its memory gives each row that the test laid out) | `src/models.rs` | `packs/pack-code-mode/tests/code_mode/calls_read.rs` |
| `cards::card_tool(nap, pid, mib)` (the cards' tool as a program that takes its time), `cards::cgroups_of(key, pid)` (one attempt's cgroup tree) | `src/cards.rs` | `hosts/node/src/outside/peaks.rs`, `hosts/home/tests/limits_core_and_hosts.rs` |

## The example packs (`tests/example_packs/`): the living examples of a port between packs and of a heard change

Built from a pack's seat (the contract `core-pack-api` and nothing of the Gate) and proved through the base host in a
rooted vault, by install, call and tick. Each test is named as the sentence it proves.

| Example | File | Lines | What it shows |
| --- | --- | --- | --- |
| `platforms`, a pack that OFFERS a port | `platforms.rs` | 191 | a port of two operations inside the vault; the row of its own that names the filler for a person; the call that names that one pack; the four answers of such a call |
| `platform-a`, `platform-b`, packs that FILL it | `platform_filler.rs` | 99 | one verb per operation filled, the port in `ports_filled`, the entries' powers asked for the pack itself; an entry as a read, as reversible work with a row of its own, and as a send |
| `labels`, a pack that HEARS | `labels.rs` | 163 | the kinds in `hears`, the one job and its verb that only the core calls, the stretch, reading the row through the view, answering to acknowledge; and asking a filler from that entry |
| `label-maker`, the filler an entry that hears leans on | `label_maker.rs` | 66 | a read entry, which never waits |

| Sentences | File | Tests |
| --- | --- | --- |
| a port between packs | `port_between_packs.rs` | 8 |
| a heard change | `heard_change.rs` | 11, and 2 ignored (ph-13, ph-14) |
| both together | `both_together.rs` | 5 |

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
