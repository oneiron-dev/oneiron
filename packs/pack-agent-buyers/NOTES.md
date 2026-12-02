# pack-agent-buyers: notes of the first build and of its mend runs

- Lines of Rust: 66 of code (`src/lib.rs`, `src/declaration.rs`, unchanged by both mend runs), 455 of tests (387
  before the second mend run, 290 before the first); the old code it stands for: 0 lines (none was found).
- `cargo check -p pack-agent-buyers` after a one-line edit of `src/lib.rs`: 0.25 and 0.27 s; its tests, build and
  run: 3.0 s (second mend run: wall seconds of each cargo command, on the builders' machine, shared with other
  builders; `tools/test_change.py`: build 0.4 s, run 1.7 s).
- Gate: 2 sentences passed, 4 not passed (G14; G14 and `artifacts`; `artifacts`; AB-G1); the table below. The
  second mend run proves sentence 2 against the find of the real pack `skills` (on `rebuild` since landing 49) as
  far as it carries it, and says which half of sentences 3 and 4 passes now.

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
| 2 | The skills are found by the find verb of `skills`; after the pack is removed they are gone from the find, and every document made with them stays. | NOT PASSED, G14 (by the notes of `skills`: a pack with no body cannot hand its skill files in) | Proved through the base host against the REAL pack `skills` (`pack-skills`, a dev-dependency): after this pack's install the find of `skills` gives none of its four skills; each declared file, saved whole by the Owner with `skills.save`, is read by the real reader, lands in use under the hash the catalogue pins for that file and is found by its own line `<name>: <description>`; such a version is the Owner's (`Origin::Written`), so after the Owner removes this pack the find gives the same versions as before (`the_find_of_skills_gives_no_skill_of_this_pack_and_each_declared_file_saved_by_the_owner_is_in_use_under_its_pin`). The third half PASSES: a note written while the pack was installed reads back the same, whole, after the removal, the catalogue refuses the pack's files `pack.not_installed`, and the removal writes its catalogue row and the act's bookkeeping, nothing else (`removed_by_the_owner_its_files_are_refused_a_note_made_before_stays_and_no_row_of_it_remains`). Not proved: "found" and "gone from the find" for the pack's own shipping (G14); and `skills` keeps no rule that takes a removed pack's shipped skill out of its find (a line for the lead). |
| 3 | An agent with the skills writes one description of the owner's product for agents as an artifact at the project's place; nothing is published or served by this pack, and the artifact's own publish is `artifacts`' act. | NOT PASSED: the half of `skills` with G14, the half of `artifacts` waits for that pack (`// NAMES[artifacts]`, not on `rebuild`) | PASSES NOW: "nothing is published or served by this pack" (the declaration in force has no verb, port offered or outside request, and no receipt of the call, of the ticks in which the put ran or of the ticks after is of this pack), and the write at the project's place on a note: an agent let in as a member at a project the Owner started writes ONE note there (its record key, whole text and writer read back), none at another project of the same world (`an_agent_writes_one_note_at_the_projects_place_and_this_pack_has_no_verb_port_or_request`). The put waits for the Owner's yes under the default asking policy, answered through the core's verb. The half of `skills`, "an agent WITH the skills": G14 (the real find gives none of them after the install: the test of sentence 2). The half of `artifacts`: the description as an artifact and its publish as `artifacts`' act. |
| 4 | After a close, a reopen and a tick the artifact reads back unchanged; nothing of this pack ran in between. | NOT PASSED, `artifacts` alone (`// NAMES[artifacts]`); it needs nothing of `skills` | PASSES NOW: "nothing of this pack ran in between" (no receipt of those ticks is of a verb under the pack's name or has the pack as actor or as the one it was for), and the read back on a note (CHOICE AB-1): the Owner's same whole read of the notes at the project before the close and after the reopen and the ticks (`after_a_close_a_reopen_and_ticks_the_same_whole_read_of_the_note_and_no_act_of_this_pack`). Waits for `artifacts`: the artifact read back. G14 is no longer named here: the sentence needs no skill found. |
| 5 | A member with no power at the project's place reads no such artifact; an erase of the project removes it through `artifacts`, and this pack holds no row that remains. | NOT PASSED, AB-G1 (and `artifacts`) | Proved: two projects the Owner started in one world; a person let in with NO place whose one Grant, at the project (given by the Owner with the core's `grant.give`), names `notes`' put and archive and not its reads (her own put there is judged and, on the Owner's yes, applied: her Grant reaches the project), and a member of the other project, are refused every read of `notes` at the project, the list, the find and the digest's read, each `grant.missing_power`; the latter's list at her own project is empty; after the core's erase of the description's record, the exact record is not stored, the Owner's list at the project holds her note alone and no stored row holds the description's words (`one_with_a_grant_at_the_project_without_the_read_power_reads_no_note_and_after_its_erase_no_row_holds_it`); the removal leaves no row of the pack (the test of sentence 2). Not proved: an erase of a whole project (the core erases one row at a time); an artifact. |
| 6 | The losses: no payment is set up, offered or taken by this pack; no secret leaves, no data is lost, the owner is not locked out: it holds and deletes nothing. | PASSED | `no_payment_is_set_up_offered_or_taken_and_the_pack_holds_and_deletes_nothing` |

Also proved: `grant.give`, which every skill names, is the core's verb in force, and every other verb a skill names
in `allowed-tools` is a verb of `notes` in force, except `web.fetch`, named by the readiness check alone: it is the
read of the pack `web` (crate `pack-web-access`), not on `rebuild` yet, and the test asserts it as the one verb that
waits (`the_notes_verbs_and_grant_give_the_skills_name_are_in_force_and_web_fetch_waits_for_the_pack_web`). No file
holds a link or a mail address, and a declared file the test does not know fails it (`src/tests.rs`).

The four every pack owes: installed with no step by hand (sentence 1); close, reopen and tick (sentence 4, on a
note); a second reader who must not see (sentence 5: a person whose one Grant, at the project, names the writes
of `notes` and not its reads, and a member of another project of the same world); an erase (sentence 5: the exact record and a scan of every stored row
for the description's words).

## Old lines
None. No old code names agent payments, agent buyers or a description of a product for agents; nothing is carried
and nothing is left.

## What stays after an erase or a removal
Nothing of this pack's: it writes no row. The core's catalogue row keeps the pinned declaration (the files' hashes
and lengths, no word of a file) after a removal, as it keeps every pack's.

## What is NOT done
- Sentence 2 and the half of `skills` of sentence 3: they need G14 (the core serves one pack's declared file to
  another pack). The real pack `skills` is in the tree and proved against; no stand-in of it: the Owner's own save
  proves only that the real reader takes each file under its pin. When G14 lands, the test of sentence 2 fails at
  its first assertion: that is the run that turns it to PASSED, and it also needs `skills` to take a removed pack's
  shipped skill out of its find (it keeps no such rule today).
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
