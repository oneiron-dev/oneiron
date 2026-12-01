# proofs-host

`cargo check -p proofs-host` after a one-line edit: 0.32 to 0.38 s. `cargo test -p proofs-host`: 2.4 to 2.6 s (5 tests, and one
ignored sentence; one of them makes keys and certificates for the stand-in over TLS). Lines of Rust: 915. Measured on the
builders' host with `tools/crate_seconds.sh proofs-host`, twice, while other builds ran. Before the second core wave:
0.2 to 0.4 s, 1.7 s (4 tests), 803 lines.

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
| `open_asks`, `answer_the_one_open_ask`, `confirm_the_one_open_ask`, `done_or_confirmed` (takes the verb; asserts one applied receipt after a confirm), `give`, `never_ask_for_reversible_work`, `erase`, `erase_confirmed`, `set`, `keep_what_was_sent` | `src/vault.rs` | the mail and notes packs' tests |
| `stored_rows`, `rows_of`, `tables_holding`: the scan of every stored row | `src/vault.rs` | the mail and notes packs' tests, `tests/set_up.rs` |
| `let_in`: a person invited, accepted, their key enrolled, a member's role given | `src/people.rs` | the mail and notes packs' tests, `tests/set_up.rs` |
| `pair_a_second_machine`, `exchange_with`, `this_machine`, `as_this_machine` | `src/second_machine.rs` | `packs/pack-mail/tests/mail/fetch_callers.rs`, `tests/set_up.rs` |
| `calling_pack::calling(verb)`: a pack whose one verb (and job) calls a verb by name | `src/calling_pack.rs` | `packs/pack-mail/tests/mail/fetch_callers.rs`, `tests/set_up.rs` |
| `Service`, `Route`, `Answer`, `Seen`, `Mode`, `Authority`, `Certified`, `an_address_that_refuses` of `proofs-outside-service`, joined in | `src/lib.rs` | the mail pack's and the host's tests |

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
