# core-pack-api: notes of builder b02 (wave 0)

The fan-out, the Owners (the packs' needs CRIT-OWNER, HEALTH-OWNER-ID, SPKR-N1, VIEWS-N6). Three numbers now (`RUNS=3 JOBS=5 tools/crate_seconds.sh`, on the builders' host, other builders on the machine, Wed 2 Dec 2026): `cargo check -p core-pack-api` after a warm one-line edit **0.93 s** | `cargo test -p core-pack-api` **0.95 s** | **2,914** lines of Rust. Added: `CoreCalls::owners` (a default body: none) and `ActContext::actor_is_owner`.
- fo-cc1-e | CONTRACT-GAP | heavy | `CoreCalls::owners` is filled by the Gate only once its holder takes the patch handed in with this piece; until then the real Gate answers the default, no Owner, and `actor_is_owner` is false for everyone.
- fo-cc1-f | CONTRACT-GAP | medium | `actor_is_owner` says who STARTED the chain of calls: a verb another pack's body calls inside an Owner's act is told "an Owner". The contract has no way to declare a verb "by hand only".
- fo-cc1-g | TYPE-GAP | light | Not a field of `ActContext`: packs build that struct by its fields in their tests, so a new field breaks each of them. A hook is handed no `CoreCalls` and cannot ask.


Need G2, a heard change reaches a body, with the mends of need G1 (the second core wave, Tue 1 Dec 2026). Three numbers now (`RUNS=3 JOBS=5 tools/crate_seconds.sh core-pack-api`, on the builders' host, other builders on the machine): `cargo check -p core-pack-api` after a warm one-line edit **0.29 s** | `cargo test -p core-pack-api` **0.77 s** | **2,376** lines of Rust. Added: `HeardHow`, `HeardChange`, `HeardChanges` with `HeardChanges::read` (what the entry that hears is handed: keys and what happened, never a row's bytes); `AnswerNotAtHand`, `InnerCall::DoneNotAtHand`, `PortAnswer::DoneNotAtHand`.
- cw2-g2-a | CONTRACT-GAP | medium | `CompiledBody` gains no entry: the entry that hears is the verb named by the pack's one job declared with `JobDecl::hearing`, called through `CompiledBody::call` with the stretch as the `args` of its input frame.
- cw2-g2-b | TYPE-GAP | light | `InnerCall` and `PortAnswer` gained a case; a `match` on either outside this crate needs the arm (three sites outside the core were mended).

Need G1 (the second core wave, Tue 1 Dec 2026). Three numbers now (`RUNS=3 JOBS=5 tools/crate_seconds.sh core-pack-api`, on the builders' host, other builders on the machine): `cargo check -p core-pack-api` after a warm one-line edit **0.33 s** | `cargo test -p core-pack-api` **0.73 s** | **2,297** lines of Rust. Added: `PortCall::filler` with `PortCall::new`, `filled_by` and `line`; `VerbDecl::fills` with `VerbDecl::filling`; `PortAnswer::Held`. A declaration that uses none keeps its bytes and its pin.
- cw2-g1-a | TYPE-GAP | medium | `PortCall` is one type for a line of a declaration (no filler) and for a call (one filler for an operation inside); a line that names a filler is refused at install (`pack.filler_entry`), not by the type.
- cw2-g1-b | CONTRACT-GAP | medium | `PortAnswer::answered()` turns a held filler into a refusal with `pack.port_answered_otherwise`: a body that calls an operation inside matches on the answer and answers `Answer::waiting_on`.

Three numbers (the builders' host, 8 jobs, load average 3 to 5, median of 3, measured by hand with `measure_crate_seconds.py` of
my job folder because `tools/crate_seconds.sh` is not there yet):

- `cargo check -p core-pack-api` after a warm one-line edit: **0.26 s**
- `cargo test -p core-pack-api` after a one-line edit, build and run: **0.61 s** (9 tests)
- lines of Rust: **1,728** (source 1,273; tests 455). Budget 40,000 lines and 10 s: far under both.

The whole workspace checks again in 1.14 s after a one-line edit here. `cargo tree -p pack-notes -e normal` still
shows no crate of the core but this one, `core-base` (with its derive), `core-rows` and `core-decls`.

## What stands for what (lines at fc850abbb26 against lines here)

| old piece (brief 02) | old lines | here | lines here |
|---|---:|---|---:|
| the declaration: `oneiron-verb-wire/src/verbs/mod.rs`, `pack_byte_map/types.rs`, `verb_table.rs` | 673 | `src/declaration.rs` | 805 |
| the declaration, one type: `pack_catalog/manifest.rs`, `verbs/connector_pack.rs`, `pack_catalog/admission_types.rs` | 721 | the same file | (the same 805) |
| the body: `oneiron-organ-protocol/` (21 files), `oneiron-sandbox-contract/` (5 files) | 6,232 | `src/body.rs` | 432 |
| the organ behind the body edge: `pack_catalog/organs.rs`, `organ-protocol/src/frame.rs`, `organ-host/src/process.rs` | 2,513 | not ported (not in my list of wave 0) | 0 |

7,626 old lines stand behind 1,273 lines of source here (the two files and the root). The crate started as the
trial's 951 lines; wave 0 added 777 (322 source, 455 tests).

## Where a meter of the engine will hang (none is built)

- `Declaration::encode`, `Declaration::decode`: declarations written and read, their bytes (a decode writes twice to compare).
- `read_input`: frames read, and frames refused by reason.
- `CoreCalls::call_verb`, `call_port`, `stage_blob`, `read_blob`: inner acts by result (done, held, refused), requests, bytes staged and read.
- `BoundEnvelope::binding`: envelopes bound.

## Marks

`CHOICE[T12]`, `CHOICE[recipients]`, `CHOICE[unsafe-switch]`, `CHOICE[T15]`, `CHOICE[T16]` (`declaration.rs`);
`CHOICE[T13]`, `CHOICE[inner-call]`, `CHOICE[bound-envelope]`, and the lead's `CHOICE[T14]` kept (`body.rs`). Old
forms kept beside them: `TRIAL[seam-recipients]` on
`Audience::Contact`, `TRIAL[seam-T16]` on `ActInput::encode`.

## Points (id | kind | weight | one line)

P02-1 | CONTRACT-GAP | heavy | The Gate's half of every new call is a refusal: `send_outside`, `stage_blob`, `read_blob`, a batch with `uses`, and a body that answers `waits_on` ends refused with `gate.nested_act_held` as in the trial. Each site is marked for brief 22.
P02-2 | CONTRACT-GAP | heavy | `OutsideAnswer` is a public value: holding one proves nothing. What keeps a caller from stating a settlement is that `settle` is an entry of its own which only the Gate calls, and that `validate` (brief 19) must refuse a `settled_by` that is also a verb. No check of that is in this crate.
P02-3 | CONTRACT-GAP | heavy | `Declaration::unresolved` is the build's check of card T15 and nothing calls it yet. The second half of the card (guarded effects read from what a commit does) is the Gate's.
P02-4 | TYPE-GAP | medium | `ActInput` stays positional (`TRIAL[seam-T16]`): a frame gained a field in this wave and every frame already made by `encode` reads, but a frame kept in a row would not survive the next field.
P02-5 | CONTRACT-GAP | medium | `core-pack` keeps the contract's words in a list by hand, which lacks `pack.no_settle_entry`. `words::ALL` here is the one list; `core-pack` should take it.
P02-6 | CONTRACT-GAP | medium | `#[derive(Words)]` writes `::core_base::register::Words`, which a pack that names this crate alone cannot resolve. Of the two mends I would take the attribute that names the crate (`#[words(crate = "core_pack_api::base")]`, default `::core_base`), serde's way; a relative path with a `use` in each deriving module breaks without a word when a module forgets the line.
P02-7 | DOCS-DIFFER | medium | An older build that reads a declaration with an item it does not know refuses it as not canonical (it would write it again without the item). That is the wanted default: a build must not run a declaration it reads in part.
P02-8 | CONTRACT-GAP | medium | T13's other two parts (a verb records the verdict of the test of installed code; a receipt has a place for a hook's note) are the Gate's and Pack's. Only the scope in the context is built here.
P02-9 | CONTRACT-GAP | light | T14, position: kept as the lead built it. The next step is finding 8: the Gate runs Memory's upkeep once per commit, and `MemoryCalls::put_record` then answers the id and the base row only, with no index rows in a body's hands.
P02-10 | TYPE-GAP | light | RESOLVED (row pack-declaration-owned-form-descriptions, ARCH-0053): `Declaration::forms`, one optional item, left out when empty, states the shape of a pack's own forms (`FormDecl`, `FormShape`) and moves no pin. A form that is not declared stays a name, as in T18's position.
P02-11 | CONTRACT-GAP | light | GONE in the mail wave with `LeavesStore` (card T12 says the reach once, on the port; only the core tells an outcome). Was: `AnswerOrigin::PortOrHolderOf` lets a declaration name the power under which a person states an outcome by hand. It is the named way past the default, as the rule on guards asks; the Gate's check of it is brief 22's.
MW-P1-1 | CONTRACT-GAP | heavy | The mail wave, card T12 (new file `outside.rs`): `RequestFrame` (host, method, path, query, headers, body, `login: Option<LoginUse>`), `LoginUse` (login, account, destination), `FarAnswer` (status, body), `RequestKey` (act, number), `PortAnswer` (answered, journalled, refused). `CoreCalls::call_port(&PortCall, request, Option<&BoundEnvelope>) -> PortAnswer` is the one way to call a port; `send_outside` is gone. `CHOICE[mail-3]`, `CHOICE[T12]`.
MW-P1-2 | CONTRACT-GAP | medium | `LeavesStore`, `AnswerOrigin`, `VerbDecl::leaves_store` and `VerbDecl::leaving_store` left the contract: that a verb leaves the vault is read from the reach of the port operations it lists. The golden declaration was frozen again (no vault holds a declaration yet).
MW-P1-3 | TYPE-GAP | light | `FarAnswer` carries no headers: the old Gmail wire reads none of the answer's. One that is needed comes as a field left out when empty; the form is the stored form (`core_rows::form`), which admits it without moving the bytes of an answer that has none.
MW-P1-4 | TYPE-GAP | light | A frame and an answer are read strictly (`core_rows::form::decode`): bytes that are not exactly what `encode` writes are no frame, so a pack's opaque request cannot read as a request that names a login by chance.
MW-P1-5 | CONTRACT-GAP | light | Helpers added for declarations: `PortOperation::new`, `PortDecl::with`, `VerbDecl::calling`. The value `Destination` is `core_decls::secret::Destination`; whether a host goes there is Secret's rule (`core_secret::broker::destination_admits`).
MW-P1-6 | ORDER | light | Three numbers after the mail wave's change (`RUNS=1 JOBS=6 tools/crate_seconds.sh core-pack-api`, on the builders' host): check 0.32 s, test 0.73 s, 2,081 lines of Rust.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: Plain HTTP reaches a literal loopback address alone; every other host needs TLS. Guard: `tests/named_frame.rs::plain_http_reaches_a_literal_loopback_address_alone`. Break: in `src/outside/named.rs`, `read`, `if !tls && !host.loopback {` becomes `if false && !tls && !host.loopback {`.
- **read/write beyond grant**: An endpoint base and a request path are plain segments with no dot segment. Guard: `tests/named_frame.rs::a_request_path_and_an_endpoint_base_have_no_dot_segment`. Break: in `src/outside/named.rs`, `plain_segment`, `plain && !segment.is_empty() && segment != "." && segment != ".."` becomes `plain && !segment.is_empty()`.
- **secret leaves**: Named endpoint `on_device` attestation defaults strictly to `false` and is accepted only on a canonical literal loopback host (`127.0.0.1` or `::1`). Guard: `tests/named_frame.rs::on_device_defaults_false_requires_canonical_loopback_and_affects_digest`. Break: in `src/outside/named.rs`, `Endpoint::parse`, `if on_device && !matches!(url.name.as_str(), "127.0.0.1" | "::1") {` becomes `if false && on_device && !matches!(url.name.as_str(), "127.0.0.1" | "::1") {`.
