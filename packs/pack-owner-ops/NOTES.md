# pack-owner-ops: notes

- Lines of Rust: 60 of code (`src/lib.rs`, `src/declaration.rs`), 295 of tests; 355 in all (467 before the second
  run: 59 and 408). The old code it stands for: 0 lines (no old code advises on runway, hiring or delegation).
- `cargo check -p pack-owner-ops` after a one-line edit: 0.17 s; its tests: 1.4 s (on the builders' machine, shared).
- Gate: 1 sentence PASSED, 6 NOT PASSED (the pack `skills` is not in the workspace; then G14); the table below.

## What it is
A pack of words and skills with no body (`BodyForm::None`): a declaration, `PACK.md` and five skill files. It
advises the Owner on delegation, authority and Grants, guard rails as risky and normal Settings, cash runway and
hiring, and gives nothing: no verb, kind, Setting, job, hook, port, heard kind, outside request, role preset or Grant
asked. Each skill says what to do, where to stop and ask, where its note goes, and names the core's verb through
which the Owner acts. What a skill proposes is written as a note of the pack `notes` (`notes.note.put`; CHOICE
OPS-1). The skills (CHOICE OPS-2): `owner-delegation`, `owner-authority`, `owner-guard-rails`, `owner-cash-runway`,
`owner-hiring`, each `skills/<name>/SKILL.md` with the fields `name` and `description`. The declared files are in
path order, the order the catalogue keeps.

## The gate, sentence by sentence
A sentence is PASSED or NOT PASSED. The last column says what is proved of a sentence that is not passed; each
such test can fail for a reason this pack's words own (a skill or `PACK.md` states the fact the test proves).

| # | sentence | result | what is proved today (tests in `tests/owner_ops/`) |
|---|---|---|---|
| 1 | installs with no body; files in the catalogue pinned by hash; no row, verb, power or arming | PASSED | `gate::the_pack_installs_with_no_body_its_files_pinned_by_hash_and_it_writes_no_row_declares_no_verb_asks_no_power_arms_nothing` |
| 2 | the skills are found by `skills`' find; gone after removal; notes made with them stay | NOT PASSED: `skills` is not in the workspace, then G14 | nothing through the Gate. On a bench, this pack's own reading of the form of each file (`src/tests.rs`): it is not `skills`' reading and proves no find |
| 3 | an agent with the skills prepares one delegation as a note; the Grant exists only after the Owner gives it; the agent alone cannot give it | NOT PASSED: `skills`, G14 | the Grant's half: an agent let in is refused `grant.give`, no Grant stands, the Owner's give makes it and `grant.show` reads it: `gate::an_agent_alone_cannot_give_a_grant_and_the_grant_exists_only_after_the_owner_gives_it` |
| 4 | the agent proposes to relax a risky Setting; refused for the agent and a member, made by the Owner; the receipt and the list of changes name him | NOT PASSED: `skills`, G14 | the Setting's half, and the rule the skill states: a member's and an agent's set of `line.cap` is refused `setting.risky_needs_owner`; the Owner's lands, receipt and entry naming him; the holder of his Grant that names `line.cap` raises it and nobody is asked: `gate::a_change_of_the_risky_line_cap_is_refused_for_a_member_and_an_agent_and_lands_for_the_owner_and_for_the_holder_of_his_grant_that_names_it` |
| 5 | after a close, a reopen and a tick the note and the Grant read back unchanged; nothing of the pack ran | NOT PASSED: `skills`, G14 | the Grant's half: `gate::after_a_close_a_reopen_and_a_tick_the_grant_the_owner_gave_reads_back_unchanged` |
| 6 | a member with no power reads no note the agent wrote; an erase removes it; the pack holds no row that remains | NOT PASSED: `skills`, G14 | the last clause, in sentence 1's test (one scan of the stored rows, after the install and after the removal) |
| 7 | the losses: no skill removes an Owner or takes a Grant back; a runway is advice; a cap is Line's | NOT PASSED: `skills`, G14 | the refusals of sentences 3 and 4; every verb a file names is in force and every Setting it names is a key `setting.list` answers: `skill_words::every_verb_a_file_of_the_pack_names_is_in_force_and_every_setting_it_names_is_a_key_of_the_same_vault` |

Also proved, for two things the skills say a verb does not show: the form `line.read` answers holds one line with
what is held and spent and no pace, and a Grant as `grant.show` gives it carries no use
(`gate::a_line_read_shows_what_is_held_and_spent_of_one_line_and_no_pace_and_a_grant_shown_carries_no_use`: its
patterns name every field, so a field added to either form stops the test compiling).

Under sentence 1: after an install only the path, the hash and the length of each file are in the vault. The
catalogue pins the files; it holds the bytes of none, and no door serves them (G14).

One run is owed when `skills` is on the trunk: its crate as a dev-dependency, sentence 2 through its find verb, and
the note halves of sentences 3 to 7 with an agent that holds a skill.

The four every pack owes: installed with no step by hand (sentence 1); close, reopen and tick (the Grant, sentence
5); a second reader who must not see: the pack has no row and its files are served by no door, so there is nothing
to show or hide; an erase: the pack has no body and no row (sentence 1's last scan).

## Each sentence that says who may do what, or what a verb shows, and the core's line it rests on
Paths are from the workspace root; `bodies/` stands for `core/core-gate-bodies/src/core_body/`.

| file | the sentence, in short | it rests on |
|---|---|---|
| PACK.md, guard-rails | a risky Setting is changed by the Owner, or by the holder of a Grant of his that names its key | `core/core-setting/src/mark.rs:74-93` (`may_change`); `core/core-decls/src/setting.rs:298-304` |
| PACK.md, guard-rails | such a holder changes it either way, relaxing included, and the Owner is not asked because the key is risky | `core/core-gate/src/call.rs:932-935` (the guarded effect is granted under the Owner's Grant); proved by sentence 4's test |
| PACK.md, guard-rails | moving a Setting's mark takes the Owner | `core/core-setting/src/mark.rs:96-99` (`move_mark`) |
| PACK.md, cash-runway | a Grant that names `line.cap` lets its holder raise the cap; `line.cap` is risky | `core/core-line/src/line.rs:17-30` (`KEY_CAP`, `cap_key().risky()`), with `may_change` above |
| guard-rails | each Setting carries one mark, risky or normal | `core/core-decls/src/setting.rs:294-304` (`SetBy`), `:402` (`KeyDecl::risky`) |
| guard-rails | a risky Setting guards one of four losses | `core/core-decls/src/setting.rs:254-261` (`Loss`); `core/core-line/src/line.rs:24` |
| guard-rails | on a hosted vault a change of a risky Setting or of a mark asks for more than a sign-in, unless switched off | `core/core-gate-read/src/judge.rs:972-974`, `:978-981`, `:1014-1019` |
| guard-rails | `setting.read` gives the value now; a read shows no mark | `bodies/setting.rs:46`, `:170-175` (`ValueInForce`: key, value, source, standing) |
| PACK.md, guard-rails | the Owner changes a Setting with `setting.set`; a refusal says why | `bodies/setting.rs:52`; `core/core-setting/src/mark.rs:86-91` (the refusal names the key) |
| authority | `grant.show` gives only the Grants within the reach the caller may read | `bodies/grant.rs:92`, `:186-192` |
| authority | a Grant shows its holder, role, powers and reach, and an end when its kind has one | `core/core-grant/src/types.rs:146-161`, `:88-96` |
| authority | the list does not say whether a power was used | `core/core-grant/src/types.rs:146-161` (no field of use); `bodies/grant.rs:53-55` |
| authority | no verb narrows a Grant in place | `bodies/grant.rs:24-30` (Grant's seven verbs) |
| PACK.md, all five | `grant.give` gives, `grant.take_back` takes back, on the same Grant | `bodies/grant.rs:24`, `:27`, `:63`, `:89`; `core/core-grant/src/fold.rs:154-156` |
| delegation | the agent gives no Grant; the Owner gives it | `bodies/grant.rs:63` (the power `grant.give`); proved by sentence 3's test |
| delegation | a person, an agent, a pack and a machine each act under a Grant | `core/core-decls/src/grant.rs:12-16` (`HolderKind`); `core/core-people/src/lib.rs:87-90` |
| delegation | `pack.list_verbs` shows the verbs and the power each asks; a Grant names powers | `bodies/pack.rs:34`, `:221-230` (`VerbListed.power`) |
| delegation | a reach is the whole vault or one place in it | `core/core-grant/src/types.rs:40-43` (`Reach`) |
| cash-runway | `line.read` shows what is held and spent of one line; no pace; no verb lists lines | `bodies/line.rs:17-21`, `:24-34`; `core/core-line/src/rows.rs:55-65` |
| cash-runway | no line has a cap until one is set | `core/core-line/src/line.rs:19-21` |
| PACK.md | `line.open` opens a line | `bodies/line.rs:17`, `:64` |
| all five | the note is written with `notes.note.put` | `packs/pack-notes/src/lib.rs:50` (the pack `notes`; not in this pack's test vault) |

Sentences that rested on nothing in the core and went out in the second run: "relaxing a risky Setting takes the
Owner"; a pace read from `line.read`; a power "that was never used"; "which Grant to narrow" as if a verb did it; a
reach of "one project, or one row"; "a service" as a holder; a Setting's mark as a thing a read shows; a cap "set by
the Owner" alone. The line on a vendor's term in the skill on hiring is advice to the Owner, not a statement about
the engine.

## Old lines
None: no old code names runway, hiring or delegation advice; nothing is carried or left.

## What stays after an erase or a removal
Nothing of this pack's: it writes no row. The core's catalogue row keeps the pinned declaration (with the files'
paths, hashes and lengths, no words of a file) after a removal, as the core keeps every pack's.

## What is NOT done
- Sentences 2 to 7 as wholes: they need the pack `skills` in the workspace and then G14 (a file of one pack read by
  another). No stand-in is built for either.
- Until then a person saves a skill of this pack by hand with the save verb of `skills`.
- No verb reads a Setting's mark (request OPS-MARK-READ): the skill on guard rails tells the agent to say that it
  could not read the mark.

## Names others lean on
The pack `owner-ops`; its files `PACK.md` and `skills/<name>/SKILL.md` for the five skills above. No verb, kind, port
or form.
