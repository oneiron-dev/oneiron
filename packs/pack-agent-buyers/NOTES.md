# pack-agent-buyers: notes of the first build

- Lines of Rust: 59 of code (`src/lib.rs`, `src/declaration.rs`), 532 of tests (217 of them the stand-in for
  `skills`); the old code it stands for: 0 lines (the brief found none). In all 591 lines.
- `cargo check -p pack-agent-buyers` after a one-line edit: 0.19, 0.22 and 0.19 s; `cargo check --workspace` after
  such an edit: 0.29 to 0.35 s; its tests, build and run: 3.5 to 5.8 s (`tools/crate_seconds.sh`, three runs on the
  builders' machine, shared with other builders).
- Gate: 3 sentences passed, 3 in part (G14; AB-G1); the table below.

## What it is
A pack of words and skills with no body (`BodyForm::None`): a declaration, `PACK.md` and four skill files. It helps
the owner make the product usable and payable by AI agents that act for their own users. It declares no kind, verb,
Setting, job, hook, heard kind, port, outside request, role preset, word or Grant asked for itself. Each skill says
what to do, where to stop and tell the owner, and names the core's verb through which the owner gives the power an
agent needs (`grant.give`); none gives a Grant or changes a Setting. What an agent writes with a skill is a note of
the pack `notes` at the project's place (`notes.note.put`; CHOICE AB-1: the brief leaves "an artifact or a note"
open; `artifacts` has not landed). The skills (CHOICE AB-2, the four of the brief's section 2), each at
`skills/<name>/SKILL.md` in the form the pack `skills` publishes:
- `agent-buyers-product-description`: one description of the product for AI agents.
- `agent-buyers-call-interface`: a plan of how an agent calls the product.
- `agent-buyers-payment-plan`: a plan of how an agent pays for its user; it sets up no payment.
- `agent-buyers-readiness-check`: the product as an agent sees it, from its public pages (`web.fetch`).
No payment is set up, offered or taken; no buyer is screened: a provider's or a network's terms are written in the
skills as defaults, each with its reason (the owner's rulings of 1 Dec 2026, as the brief's section 9 gives them).

## The gate (brief section 6), sentence by sentence
| # | sentence | result | test (in `tests/agent_buyers/gate.rs`) |
|---|---|---|---|
| 1 | installs with no body; files in the catalogue pinned by hash; no row, no verb, nothing armed | PASSED | `the_pack_installs_with_no_body_writes_no_row_declares_no_verb_and_arms_nothing`, `its_declared_files_are_in_the_catalogue_pinned_by_their_hashes`, `an_install_asks_no_power` |
| 2 | the skills are found by `skills`' find; gone after the pack's removal; the documents made stay | PART: each file has the form `skills` publishes and the hash the catalogue pins (stand-in for `skills`); found, and gone after a removal: NOT PASSED, G14 | `each_skill_file_has_the_form_skills_publishes` |
| 3 | an agent with the skills writes one description at the project's place; nothing published or served by this pack | PART: an agent of the vault writes the description as a note at the project's place (held for the owner's yes by Check-in, which the skills tell it to expect), and this pack publishes and serves nothing; the skills in the agent's hand: NOT PASSED, G14 | `an_agent_writes_one_description_at_the_projects_place_and_this_pack_publishes_or_serves_nothing` |
| 4 | after a close, a reopen and a tick the description reads back unchanged; nothing of this pack ran | PASSED (the description is a note, CHOICE AB-1) | `after_a_close_a_reopen_and_a_tick_the_description_reads_back_unchanged_and_nothing_of_this_pack_ran` |
| 5 | a member with no power at the project reads none; an erase of the project removes it; this pack holds no row that remains | PART: a person with no Grant and a member of another project are refused the list at the project; after the core's erase of the description's row no stored row holds its words; a removed pack holds no row; an erase of a whole project: NOT PASSED, AB-G1 | `a_member_with_no_power_at_the_project_reads_no_description_and_after_its_erase_no_row_holds_it`, `once_removed_this_pack_holds_no_row_that_remains` |
| 6 | the losses: no payment set up, offered or taken; no secret leaves; nothing held or deleted | PASSED | `no_payment_is_set_up_offered_or_taken_and_the_pack_holds_and_deletes_nothing` |

Also proved: every verb a skill names in `allowed-tools` is in force once `notes` is installed, and `grant.give`,
which every skill names, is the core's (`every_verb_a_skill_names_is_in_force_once_its_pack_is_installed`;
`web.fetch` is checked against the names file of `web-access`, which has not landed); no file holds a link or a
mail address (`src/tests.rs`).

The four every pack owes: installed with no step by hand (sentence 1); close, reopen and tick (sentence 4); a second
reader who must not see (sentence 5: in the same place with no power, and in another place with it); an erase
(sentence 5: a scan of every stored row for the description's words, asserted present before the erase).

## The stand-in for `skills`
`skills` has not landed. `tests/agent_buyers/skills_stand_in.rs` is the stand-in of the offer pack's tests as it is:
a test pack named `skills` with one verb, `skills.save`, whose forms are those of `skills`' published names
(`SaveArgs`, `Saved`, field order as published). It reads `SKILL.md` by the rules that names file states (the `---`
lines, one `key: value` a line, the keys, a key named twice, the bounds, a bare value with a sign of complex YAML,
the list keys as a JSON array or a plain list, `call:` only with `role: callable`, an empty text, the ceilings) and
refuses `skills.file_unreadable` or `skills.past_ceiling`. It answers `InUse` for the Owner's save, as the names say
for a fit file saved in an act a person started; it has no fit step, origin or admit. When `skills` lands it goes,
and `pack-skills` becomes a dev-dependency (one reader of the form, not one per pack). What only the core's G14 can
prove has no stand-in.

## Old lines
None. The brief's section 3: no old code names agent payments, agent buyers or a description of a product for
agents; nothing is carried and nothing is left.

## What stays after an erase or a removal
Nothing of this pack's: it writes no row. The core's catalogue row keeps the pinned declaration (the files' hashes
and lengths, no word of a file) after a removal, as it keeps every pack's.

## What is NOT done
- Sentences 2 (found, gone after a removal) and 3 (the skills in the agent's hand): G14. No stand-in for the core.
- Sentence 5's erase of a whole project: AB-G1.
- The interim road of `skills`' names (a set-up verb of the pack that hands the bytes to `skills.save`) needs a body
  and the power `skills.save`; this pack has no body by its brief, so it is not built. Until G14 a person saves a
  skill with `skills.save`.
- What the brief's section 9 leaves to a design (a body that serves the description, an interface for agents, a
  payment taken from an agent, how an outside agent is known): not built.

## Names others lean on
The pack `agent-buyers`; its files `PACK.md` and `skills/<name>/SKILL.md` for the four skills above. No verb, kind,
port or form.
