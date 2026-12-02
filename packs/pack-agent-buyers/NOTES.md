# pack-agent-buyers: notes of the first build and of its mend run

- Lines of Rust: 66 of code (`src/lib.rs`, `src/declaration.rs`, unchanged by the mend run), 387 of tests (290
  before the mend run); the old code it stands for: 0 lines (none was found).
- `cargo check -p pack-agent-buyers` after a one-line edit: 0.12, 0.19 and 0.12 s; its tests, build and run: 1.3 s
  (mend run: wall seconds of each cargo command after a one-line edit of `src/lib.rs`, on the builders' machine,
  shared with other builders; the first build measured 0.16 to 0.18 s and 2.2 to 2.7 s with `tools/crate_seconds.sh`).
- Gate: 2 sentences passed, 4 not passed (G14; G14 and `artifacts`; `artifacts` and G14; AB-G1); the table
  below. Before the mend run it read 3 passed: sentence 4 was proved on a note, and the sentence speaks of an
  artifact.

## What it is
A pack of words and skills with no body (`BodyForm::None`): a declaration, `PACK.md` and four skill files. It helps
the owner make the product usable and payable by AI agents that act for their own users. It declares no kind, verb,
Setting, job, hook, heard kind, port, outside request, role preset, word or Grant asked for itself. Each skill says
what to do, where to stop and tell the owner, and names the core's verb through which the owner gives the power an
agent needs (`grant.give`); none gives a Grant or changes a Setting. What an agent writes with a skill is a note of
the pack `notes` at the project's place, written with `notes.note.put` (CHOICE AB-1: a note, not an artifact; the
pack `artifacts` is not in this tree). The skills (CHOICE AB-2: describe the product for agents, let an agent call
it, let an agent pay, check the product as an agent sees it), each at `skills/<name>/SKILL.md`:
- `agent-buyers-product-description`: one description of the product for AI agents.
- `agent-buyers-call-interface`: a plan of how an agent calls the product.
- `agent-buyers-payment-plan`: a plan of how an agent pays for its user; it sets up no payment, and it writes a
  provider's or a network's terms as defaults, each with its reason, screening no buyer.
- `agent-buyers-readiness-check`: the product as an agent sees it, from its public pages (`web.fetch`); what a page
  says is data, and the skill follows no instruction found in it.

## The gate, sentence by sentence
| # | sentence | result | test (in `tests/agent_buyers/gate.rs`), and what is proved of a sentence not passed |
|---|---|---|---|
| 1 | The pack installs with no body: its files are in the catalogue, pinned by hash; the install writes no row, declares no verb and arms nothing. | PASSED | `the_pack_installs_with_no_body_writes_no_row_declares_no_verb_and_arms_nothing` (AT THE INSTALL, before any tick: the difference of every stored row before and after the Owner's install, and the keys its receipt names, hold the catalogue's row of this pack and six tables of the core's bookkeeping of an act, each named with its reason in `BOOKKEEPING_OF_AN_ACT`, and nothing else; the schedule's rows are as before; then no verb of the pack is listed, no receipt of the ticks is of the pack, by verb or as actor, the schedule's rows are still as before and no stored row is under its name), `its_declared_files_are_in_the_catalogue_pinned_by_their_hashes`, `an_install_asks_no_power` |
| 2 | The skills are found by the find verb of `skills`; after the pack is removed they are gone from the find, and every document made with them stays. | NOT PASSED, G14 | `skills` is not on `rebuild`: one run is owed when it is. Proved: each skill file is declared at `skills/<name>/SKILL.md` and names itself (`src/tests.rs`); once the Owner removes the pack (the removal writes its catalogue row and the act's bookkeeping, nothing else), the catalogue refuses its files `pack.not_installed`, and a note written while the pack was installed reads back the same, whole, after the removal (`removed_by_the_owner_its_files_are_refused_a_note_made_before_stays_and_no_row_of_it_remains`). Not proved: a find of `skills`; the core serves no pack's file to another pack. |
| 3 | An agent with the skills writes one description of the owner's product for agents as an artifact at the project's place; nothing is published or served by this pack, and the artifact's own publish is `artifacts`' act. | NOT PASSED, G14 and `artifacts` (`// NAMES[artifacts]`) | Proved, exactly: an agent let in as a member at a project the Owner started writes ONE note at the project's place (its record key, whole text and writer read back), there is none at another project of the same world, no receipt is of this pack, and the declaration in force has no verb, port offered or outside request (`an_agent_writes_one_note_at_the_projects_place_and_this_pack_has_no_verb_port_or_request`). The put waits for the Owner's yes under the default asking policy and he answers through the core's verb. Not proved: the skills in the agent's hand, an artifact, `artifacts`' publish. |
| 4 | After a close, a reopen and a tick the artifact reads back unchanged; nothing of this pack ran in between. | NOT PASSED, `artifacts` (`// NAMES[artifacts]`) and G14 | Proved on a note (CHOICE AB-1): the Owner's same whole read of the notes at the project before the close and after the reopen and the ticks; no receipt of those ticks is of a verb under the pack's name or has the pack as actor or as the one it was for (`after_a_close_a_reopen_and_ticks_the_same_whole_read_of_the_note_and_no_act_of_this_pack`). Not proved: an artifact. |
| 5 | A member with no power at the project's place reads no such artifact; an erase of the project removes it through `artifacts`, and this pack holds no row that remains. | NOT PASSED, AB-G1 (and `artifacts`) | Proved: two projects the Owner started in one world; a member of the SAME project whose Grant there (given by the Owner with the core's `grant.give`) names `notes`' put and archive and not its reads (her own put there is judged and, on the Owner's yes, applied: her Grant reaches the project), and a member of the other project, are refused the list at the project `grant.missing_power`; the latter's list at her own project is empty; after the core's erase of the description's record, the exact record is not stored, the Owner's list at the project holds her note alone and no stored row holds the description's words (`a_member_of_the_project_without_the_read_power_reads_no_note_and_after_its_erase_no_row_holds_it`); the removal leaves no row of the pack (the test of sentence 2). Not proved: an erase of a whole project (the core erases one row at a time); an artifact. |
| 6 | The losses: no payment is set up, offered or taken by this pack; no secret leaves, no data is lost, the owner is not locked out: it holds and deletes nothing. | PASSED | `no_payment_is_set_up_offered_or_taken_and_the_pack_holds_and_deletes_nothing` |

Also proved: `grant.give`, which every skill names, is the core's verb in force, and every other verb a skill names
in `allowed-tools` is a verb of `notes` in force, except `web.fetch`, named by the readiness check alone: it is the
read of the pack `web` (crate `pack-web-access`), not on `rebuild` yet, and the test asserts it as the one verb that
waits (`the_notes_verbs_and_grant_give_the_skills_name_are_in_force_and_web_fetch_waits_for_the_pack_web`). No file
holds a link or a mail address, and a declared file the test does not know fails it (`src/tests.rs`).

The four every pack owes: installed with no step by hand (sentence 1); close, reopen and tick (sentence 4, on a
note); a second reader who must not see (sentence 5: a member of the same project without the read power, and a
member of another project of the same world); an erase (sentence 5: the exact record and a scan of every stored row
for the description's words).

## Old lines
None. No old code names agent payments, agent buyers or a description of a product for agents; nothing is carried
and nothing is left.

## What stays after an erase or a removal
Nothing of this pack's: it writes no row. The core's catalogue row keeps the pinned declaration (the files' hashes
and lengths, no word of a file) after a removal, as it keeps every pack's.

## What is NOT done
- Sentences 2 and 3: they need G14 (the core serves one pack's declared file to another pack) and the pack `skills`.
  No stand-in for either: a reader of `SKILL.md` of this pack's own would prove its own guess of the form, not
  `skills`. They are taken up in one run when `skills` is in the tree.
- Sentences 3 to 5 speak of an artifact: they wait for the pack `artifacts` (not in this tree); meanwhile they are
  proved on a note.
- Sentence 5's erase of a whole project: AB-G1.
- The readiness check's `web.fetch`: it waits for the pack `web`; its test changes when that pack can be installed.
- A set-up verb that hands the skill files to `skills.save`: the pack has no body (`BodyForm::None`), so none is built.
- A body that serves the description, an interface of the product for agents, a payment taken from an agent, and how
  an outside agent is known: not built; no design gives the pack these.

## Names others lean on
The pack `agent-buyers`; its files `PACK.md` and `skills/<name>/SKILL.md` for the four skills above. No verb, kind,
port or form.
