# pack-local-inference: notes of the first build (the core wave)

THE THREE NUMBERS (on the builders' machine, loaded by other work; `tools/crate_seconds.sh`, one run of three
checks, the median): `cargo check -p pack-local-inference` after a one-line edit 0.95 s (the workspace's check after
it 6.64 s), its tests 7.49 s; 4,681 lines of Rust in the crate when measured. This build
added about 1,930 lines of code and 940 of tests (5,912 lines in the crate at the hand-in). 120 tests, all pure.
MEND RUN 1 (Sun 6 Dec 2026): +67 lines of code and +113 of tests (lines that are not blank, comments counted;
`hub_revision` lost its hub lookup, `weights_licence` gained the card's reader); the check after a one-line edit
0.46 s (median of 3); 134 tests, all pure.
MEND RUN 2 (Sun 6 Dec 2026): +56 lines of code and +79 of tests (same count); the check after a one-line edit 0.40 s
(median of 3, load about 40-50); 137 tests, all pure.

## What this build is

The pack's body is an ORGAN (`BodyForm::Organ`), one supervised process on each machine (the owner's ruling of
3 Nov 2026). The Gate calls no organ body yet (need G32), so NO verb of this pack runs in a vault, and none of the
nine sentences of the gate can pass. Built now, as the chief's plan for this pack says ("recipe/port ABI, pure
licence/hash/state/failover and offline-no-payment rules, organ-side logic in isolation"):

- the declaration whole (brief section 2), its names published (`NAMES.md` of the job), and validated by the core's
  own `core_pack::validate`;
- the forms: the pin of a model's weights (its recipe), the row of `local.weights`, the verbs' inputs and answers,
  and the forms of `model.slot`, named from the crates model-routing publishes them in (`forms-model-slot`,
  `forms-model-call`), where their bytes are kept;
- one module per rule, each naming its old file and lines: `weights_licence` (the licence line), `weights_pin` (the
  pin and the one outside request), `weights_state` (the hash and the state), `this_machine` (the process line),
  `slot_failure` (the failover line), `served_at_home` (the no-payment line);
- `organ_entry`: what each verb decides, as values (want, the fetch's steps, drop, status, serve's admission);
- `bundle_ustar`: a tagger bundle's ustar archive read header by header, every old refusal kept;
- `llama_launch_identity`: which launch answered (the one alias parser, the manifest's header check, a call's
  execution settings in canonical form);
- `drafter_load_set`: a drafter beside its target (identities, the fit, the load set's whole listing, which runtime
  takes a vault's draft);
- `evidence_tie`: an answer keeps its claim of verified artifacts only with this launch's manifest and epoch;
- `runtime_probe`: the one-token qualification, the speech runtimes' synthetic tone, and the judgement of a
  runtime's pins (ready, unverified, failed);
- `settings_read`: every declared key read into the value a rule takes (a test proves each key moves its reader and
  that the declared defaults are the ported modules' own numbers);
- the pure modules ported before (`PORTED.md`), unchanged but for one helper made visible to the crate.

No stand-in process, no loopback server, no private process cache.

## The gate, sentence by sentence (brief section 6)

| # | sentence | result | the pure part proved now |
|---|----------|--------|--------------------------|
| 1 | embed served by the organ's process; receipt names this machine; loopback not this machine | NOT PASSED: G32 | `this_machine::tests::a_server_on_loopback_is_not_taken_as_this_machine`, `no_host_is_this_machine` |
| 2 | the process ended from outside: served by the one started again, or `local.not_ready` and the walk goes on | NOT PASSED: G32 | `slot_failure::tests::a_call_during_a_start_is_answered_not_ready_and_the_walk_goes_on`, `this_machine::tests::an_answer_of_an_ended_process_is_not_this_processs` |
| 3 | want shows the licence; the job fetches; every hash matches, present; a wrong byte: `local.hash_mismatch`, nothing loaded | NOT PASSED: G32, G26, G67 | `weights_licence::tests::*`, `weights_state::tests::every_hash_matches_and_the_state_is_present`, `a_wrong_byte_ends_in_hash_mismatch_and_nothing_is_loaded`, `organ_entry::tests::a_wrong_byte_anywhere_ends_failed_and_asks_nothing_more` |
| 4 | a fetch cut by a close fires again after the reopen and checks every hash from the first byte | NOT PASSED: G32, G26, G67 | `weights_state::tests::a_new_fetch_run_after_a_cut_one_checks_every_file_again_from_the_first` |
| 5 | the process opens no socket, reads no file of the vault, is handed no key; the one request is a GET of a pinned path, no body | NOT PASSED: G32 (the fence is the organ host's), G67 | `weights_pin::tests::the_hub_address_of_a_pinned_file_and_of_nothing_else`, `a_checked_pins_request_stays_under_its_commit` |
| 6 | a second caller does not read the parked session of the first | NOT PASSED: G32, NEW (brief section 5) | none |
| 7 | an erase of the rows a session was made from leaves no snapshot | NOT PASSED: NEW (brief section 5), G32 | none |
| 8 | a call served at home reaches no verb that declares money | NOT PASSED: G32 (no call is served) | `served_at_home::tests::money_leaving_no_verb_of_the_pack_declares_money_and_the_serve_entry_calls_no_port` |
| 9 | drop removes the files and the row; want and one fetch bring the same hashes back | NOT PASSED: G32, G67 | `organ_entry::tests::a_drop_then_a_want_and_one_fetch_bring_the_same_hashes_back` |

The four every pack owes (installed and used; close, reopen, tick; a second reader; an erase with the body off):
NOT PASSED, G32: an organ pack's verbs are not called through the base host, and `proofs_host::Build` takes a
compiled body or none (`with_declaration` refuses a declaration with verbs).

## Old lines (code lines without tests)

| new module | lines | old file, lines it stands for |
|------------|-------|-------------------------------|
| `weights_licence` | 143 | `crates/oneiron-server/src/model_artifacts/licence.rs` (231) |
| `weights_pin` | 123 | `crates/oneiron-server/src/model_artifacts/manifest.rs` (213); `embedder/local/model_manager.rs` lines 31, 936-942 |
| `weights_state` | 78 | `crates/oneiron-server/src/model_artifacts/install.rs` lines 198-216, 499-530, 691-712 (about 75 of 799) |
| `this_machine` | 58 | DROP rows: `oneironer/endpoint.rs` lines 9-11, 154-170; the supervisor's "ready after the probe" |
| `slot_failure` | 69 | REWRITE (model-routing's closed list) |
| `served_at_home` | 14 | REWRITE |
| `organ_entry` | 98 | REWRITE of `embedder/local/mod.rs` (722), `oneironer/mod.rs` (659), `oneironer/wire.rs` (73): the decisions only |
| `bundle_ustar` | 200 | `oneironer/bundle/archive/ustar.rs` (278; the reads and the hasher left out) |
| `llama_launch_identity` | 106 | `models/llama_identity.rs` (408; about 150 of it) and `oneiron-model/src/llm/backend_identity.rs` lines 1-55 |
| `drafter_load_set` | 184 | `models/drafter_serving.rs` lines 60-188 (about 130 of 696); `oneiron/src/drafter/load_set.rs` lines 43, 55-68; `worker_host/drafter_binding.rs` lines 51-158 (about 80 of 385) |
| `evidence_tie` | 22 | `models/exl3_evidence.rs` (109; the tie, lines 1-82) |
| `runtime_probe` | 177 | `models/worker_host/probe.rs` lines 1-32, 61-87, 521-638 (about 180 of 714); `media_worker.rs` lines 13-21, 48-67, 318-325, 343-361, 425-442 (about 60 of 453) |
| `settings_read` | 107 | the old constants the keys replace (each module's own row) |
| `declaration`, `forms`, `lib` | 99, 318, 138 | the declaration (brief section 2); 190 lines of `forms` are model-routing's forms copied |

The pure modules of the earlier run: `PORTED.md`.

## What the port changed, rule by rule (a second reader's list)

- LICENCE (ruling (b) of the brief): the old code REFUSED a non-commercial or unknown licence without the owner's
  `models.install.allow_noncommercial_licences`, and a conditional one without a decision named in the manifest. Now
  each is answered `local.licence_shown` with the licence's one line, and the same want with the person's yes is
  taken. `local.licences.noncommercial` true, the default, takes a non-commercial or unknown licence with no yes; set
  to false it asks the yes. It never stood for a conditional one (as before). The table is kept row for row; the class
  still comes from the table alone.
- THE CARD'S READ (mend run 3): `card_licence` takes off ONE matched pair of the same quote; a stray quote, or a quote
  left inside after the pair, stays in the id (no table id: asked). A card names none (asked) when a second key a
  YAML reader reads as `license` stands in it (spaced, quoted, escaped, explicit, aliased, anchored or tagged), when
  the value goes on in an indented next line, or when the `license:` line sits inside a quoted or flow value an
  earlier line left open, or after a document end (`...`) or a directive (`%`). A "none named" card is still taken on the yes to that line, so no card is stuck.
- PIN: the old `class`, `format`, `quant` and `base_models` fields are not in the pin (the catalogue's model row and
  the organ's loader hold them). Added ceilings: 4,096 files, 256 bytes and no control character in a licence id.
  "Listed twice" is one ordered set (the old scan of the earlier files per file was quadratic).
- HASH: the old code resumed a partial file across runs and reused an installed directory whose stamps had not
  moved. Now a fetch run checks every file from its first byte (the brief: "a fetch that a crash cut is checked again
  from the first byte"); the organ's files and their partials are the organ's (G67).
- PROCESS: the old endpoint read a loopback server as on-device; now no route with a host is this machine.

### Mend run 1 (Sun 6 Dec 2026, on the two second readings)

- LICENCE FROM THE CARD: `want` classes the licence the hub's model card declares AT THE PINNED COMMIT (`README.md`,
  fetched by the declared resolve GET `weights_pin::card_path`; the want verb now calls `local.source.file`), never
  the id the caller put in the pin. A card that names none, or names one the table does not class, is `Unknown`:
  never taken as permissive; `local.licences.noncommercial` true (the default) takes it with no yes, as the old
  setting took an unknown licence, and false asks (shown with "none named on the card"). The card's bytes are bound to
  the commit by the GET's path (mend run 2: the want now checks that path itself, see below).
- ONE PIN A ROW, ONE PIN A MODEL: a want whose pin is not the standing row's is refused (`NotTheStandingPin`); a
  want of a model that another pin of this machine holds is refused (`ModelPinnedOtherwise`: drop the other first).
  `model.slot` names a model, not a revision, so describe calls two pins of one model never ready.
- WANT AND DROP, UNDONE HONESTLY: a want of present weights answers `Unchanged`: nothing written, nothing armed,
  nothing to undo. A want that is taken puts a new row, or wants again a row that holds no present weights (wanted
  or failed): its undo, drop, removes no weights it did not bring. Drop's answer is now the want that brings the
  row back (`local.form.want_asked`: the pin it dropped and the yes given to its licence line), the input of its
  undo `local.weights.want`; so drop stays undoable (the gate's sentence 9: a want and one fetch bring the same
  hashes back), not OneWay.
- A FETCH RUN: `file_held` and `fetch_next` take a `FetchRun`, which only `fetch_begins` makes and which clears the
  `checked` list: a list read back from a cut run makes nothing present and plans no later file.
- GRANTS: the pack's own Grant holds its fetch job only (serve and describe are answered for a caller). A member
  reads status only: the brief gives a member want and drop "on a machine they hold", and no act names its machine
  yet: NEEDS[GITB-N2] (filed by git-bridge). Until then want and drop are the Owner's.
- BACK-OFF: the fetch job backs off 5 s first, doubling, at most 60 s, the defaults of `local.fetch.retry_first_secs`
  and `local.fetch.retry_longest_secs`. A job cannot read a Setting for its back-off yet: a changed key changes no
  retry until it can (TAG-N1 in the needs list).
- WORDS: `local.no_such_weights` is no longer declared (no verb ended in it). `local.update` is declared and read by
  no code: no change hook of the season is declared, and no comment says one reads it.
- NOT THE PACK'S (the lead files them): NEEDS[LOCAL-FETCH-REDIRECT] (the hub answers the resolve GET with a redirect
  to its file host, which the host does not follow) and NEEDS[G67] (a weights file is larger than the base host's
  1 MiB answer). No follow of redirects and no chunked GET is written here.

### Mend run 2 (Sun 6 Dec 2026, on the reading of mend run 1)

- THE CARD IS THE PIN'S: `want` takes the card only as `organ_entry::CardFetched`, the request its body sent through
  `local.source.file` and the far side's answer. It classes the bytes only when that request is the GET of
  `weights_pin::card_path(pin)` (the same repository and commit as the weights) at the declared source host, with no
  query, header, body or login, and the answer is 200 (its bytes) or 404 (the commit holds no card: names none,
  asked). Another repository's or commit's card, another host's bytes, a range, a part, a redirect, a failure, and a
  want with no card read are refused (`CardNotOfThePin`, `CardNotFetched`), whatever yes it carries. If the hub
  answers the card's GET with a redirect, the want is refused until NEEDS[LOCAL-FETCH-REDIRECT] is built.
- A YES IS GIVEN TO A SHOWN ID: `WantAsked.licence_yes` is `Option<LicenceYes>`, the id the line showed (`None`: the
  line said the card names none). The want honours it only when the card it reads shows that same id (exact text);
  a yes to another id is answered with the line again. The row stores the yes that took this want in place of the
  old bool (`None` when no yes was needed); drop's answer carries it, so drop's undo is taken only while the stored
  pin's card still shows that id. No row of this form was ever stored (G32), so no old row needs reading.

## What stays after an erase

`local.weights` holds pins of public models (ids, a hub repository, a commit, file paths, digests and lengths, a
licence id) and states: no word of the vault, no person. An erase reaches none of its rows and needs to reach none.
The parked sessions, which are made from private text, are not built (sentences 6 and 7, the brief's NEW need).

## What is NOT done, and why

- Every verb's body in a vault: G32 (the organ host). The organ's binary, its engines (Candle, Core ML, MLX, the
  llama runtime, EXL3), the embedder's model code (COPY row): a leaf of the organ's build, measured on its own when
  the organ host is joined.
- The parked session's seal and open (on core-secret's seal) and its sealed format's declaration: nothing parks a
  session yet, so nothing is declared. Its capsule class is a question to the lead.
- `PACK.md` is written and declared as a file; it describes the verbs as they will run once the organ host is joined.
- The rest of the PORT rows: `PORTED.md`, "Left for the spine".

## Names other packs lean on

The port it fills, `model.slot` (`local.slot.serve`, `local.slot.describe`); its forms in `forms`; the provider row
for it: `filler = "local"`, no host, codec `local`; an offer's `wire_model` is the pin's `model`. The job's
`NAMES.md` has every form.
