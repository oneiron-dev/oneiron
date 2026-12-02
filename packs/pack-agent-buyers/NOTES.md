# pack-agent-buyers: notes of the first build

- Lines of Rust: 61 of code (`src/lib.rs`, `src/declaration.rs`), 295 of tests; the old code it stands
  for: 0 lines (none was found). In all 356 lines.
- `cargo check -p pack-agent-buyers` after a one-line edit: 0.16, 0.16 and 0.18 s; its tests, build and run: 2.2 to 2.7 s
  (`tools/crate_seconds.sh`, three runs on the builders' machine, shared with other builders).
- Gate: 3 sentences passed, 3 not passed (G14, G14, AB-G1); the table below.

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
| 1 | The pack installs with no body: its files are in the catalogue, pinned by hash; the install writes no row, declares no verb and arms nothing. | PASSED | `the_pack_installs_with_no_body_writes_no_row_declares_no_verb_and_arms_nothing`, `its_declared_files_are_in_the_catalogue_pinned_by_their_hashes`, `an_install_asks_no_power` |
| 2 | The skills are found by the find verb of `skills`; after the pack is removed they are gone from the find, and every document made with them stays. | NOT PASSED, G14 | Proved: each skill file is declared at `skills/<name>/SKILL.md` and names itself (`src/tests.rs`); once the Owner removes the pack, the catalogue refuses its files `pack.not_installed` (`removed_by_the_owner_its_files_are_refused_not_installed_and_no_row_of_it_remains`). Not proved: a find of `skills` (not in this tree; the core serves no pack's file to another pack). |
| 3 | An agent with the skills writes one description of the owner's product for agents at the project's place; nothing is published or served by this pack. | NOT PASSED, G14 | Proved: an agent of the vault, a member at the project, writes the description as a note there (its put waits for the Owner's yes, as the skills tell it to expect); it is not at another place; the pack has no verb, port or request to publish or serve with (`an_agent_writes_one_description_at_the_projects_place_and_this_pack_publishes_or_serves_nothing`). Not proved: the skills in the agent's hand. |
| 4 | After a close, a reopen and a tick the description reads back unchanged; nothing of this pack ran in between. | PASSED | `after_a_close_a_reopen_and_a_tick_the_description_reads_back_unchanged_and_nothing_of_this_pack_ran` (the description is a note, CHOICE AB-1) |
| 5 | A member with no power at the project's place reads no description; an erase of the project removes it, and this pack holds no row that remains. | NOT PASSED, AB-G1 | Proved: a person with no Grant, and a member of another project, are refused the list at the project; after the core's erase of the description's row, a scan of every stored row finds no row with its words (seen there before the erase); a removed pack holds no row (`a_member_with_no_power_at_the_project_reads_no_description_and_after_its_erase_no_row_holds_it`, `removed_by_the_owner_its_files_are_refused_not_installed_and_no_row_of_it_remains`). Not proved: an erase of a whole project; the core erases one row at a time. |
| 6 | The losses: no payment is set up, offered or taken by this pack; no secret leaves, no data is lost, the owner is not locked out: it holds and deletes nothing. | PASSED | `no_payment_is_set_up_offered_or_taken_and_the_pack_holds_and_deletes_nothing` |

Also proved: every verb a skill names in `allowed-tools` is in force once `notes` is installed, and `grant.give`,
which every skill names, is the core's (`every_verb_a_skill_names_is_in_force_once_its_pack_is_installed`;
`web.fetch` belongs to the pack `web-access`, not in this tree yet); no file holds a link or a mail address
(`src/tests.rs`).

The four every pack owes: installed with no step by hand (sentence 1); close, reopen and tick (sentence 4); a second
reader who must not see (sentence 5: in the same place with no power, and in another place with it); an erase
(sentence 5: a scan of every stored row for the description's words).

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
- Sentence 5's erase of a whole project: AB-G1.
- A set-up verb that hands the skill files to `skills.save`: the pack has no body (`BodyForm::None`), so none is built.
- A body that serves the description, an interface of the product for agents, a payment taken from an agent, and how
  an outside agent is known: not built; no design gives the pack these.

## Names others lean on
The pack `agent-buyers`; its files `PACK.md` and `skills/<name>/SKILL.md` for the four skills above. No verb, kind,
port or form.
