# The pack builder's guide

You build ONE pack of the engine: one crate under `packs/`. This page is for a builder who has never seen this tree.
It was written after the core and one pack (mail) were built, from what building them taught. Read it whole, then your
pack's brief, then the two living examples: `packs/pack-notes/` (small) and `packs/pack-mail/` (a pack with a wire, a
job, a send and its outcome), then `proofs/proofs-host/tests/example_packs/` (a port between packs, a heard change).
Where this page and the code differ, the code wins, and that is one line for your lead.

## 1. What a pack may touch, and what it may not

- YOURS: the folder `packs/pack-<name>/` and nothing else. A new folder joins the workspace by itself (`packs/*`); the
  one file outside it that changes is `Cargo.lock`, which cargo writes. That is not a broken rule.
- Your crate names ONE crate of the core as a normal dependency: `core-pack-api` (with `serde` and `postcard` from the
  workspace). It gives you the contract and, named again, the values it is made of (`core_pack_api::base`, `rows`,
  `decls`). Dev-dependencies may name what your tests open: `proofs-host` (part 6), the core crates whose forms your
  tests name, `proptest`, and a pack whose port you fill or whose kind you hear.
- NOT YOURS, ever: `core/`, `hosts/`, `proofs/`, `tools/`, the root manifest, another pack. You do not copy a type of
  the core into your crate, name a second crate of the core to reach a type, or keep a table of your own in place of
  Memory's rows.
- A library the old code leaned on for parsing or encoding (charsets, base64, dates, an HTML tree) is BROUGHT, in your
  own `Cargo.toml`, at the old lock file's version. Do not write its twin by hand: mail tried, and the hand-written
  date reader overflowed, the base64 took what the old one refused, and three scans were quadratic. Measure before you
  keep one: the first build of the new outside crates, and your check after a one-line edit (it must stay well under
  one second). An outside crate that reads a clock, opens a socket or starts a thread is not for a pack.
- A pack's code has no clock, no random number, no thread, no timer, no file, no socket, no credential and no state
  kept by the process. The moment is `cx.at`. Work for later is a declared job or an effect outside.

## 2. What a pack is

Two functions in `src/lib.rs`: `pub fn declaration() -> Declaration` (data: the core installs it, pins it by name,
version and content hash, shows its verbs, arms its jobs, judges every call from it) and `pub fn body() -> YourBody`
(code, which implements `core_pack_api::CompiledBody`). The core never reads your code to decide anything; your body
runs only after the Gate has judged the call.

The three rules, as they bind a body:
1. A body does not write. It is handed a context, a view the Gate has narrowed, and its input; it ANSWERS with output
   bytes and a `Batch` of the rows it wants changed. The Gate applies the batch whole or refuses it.
2. A body judges no permission. The power was judged before it ran. It asks nobody and grants nothing.
3. A body starts nothing.

The folder, as mail has it: `Cargo.toml` (`[package.metadata.order] layer = "pack"`), `PACK.md` (text for models),
`NOTES.md` (your hand-in), `CORE-CHANGE-REQUESTS.md` (empty is the goal), `src/lib.rs` (EVERY name the pack declares, as
constants under the pack's own name), `src/declaration.rs`, `src/forms.rs` (the input and output of each verb),
`src/body/` (one module per group of verbs; no file over about 800 lines), pure logic in modules of its own that take
values and give values (`src/parse/`, `src/wire/`), `src/tests.rs` (the declaration and the pure parts),
and ONE test target under `tests/` for everything through the Gate and the base host (part 6).

## 3. The declaration, item by item

Start with `Declaration::new(PACK, VERSION)`; `d.body = BodyForm::Compiled`. Test it first: it validates, its pin is
stable, every name it uses resolves. Declare nothing that no code ends in, reads or writes.

ROWS (`d.kinds`, `KindDecl::new(name, table, Shape)`):
- CONTENT goes into a Record of Memory's (`Shape::Record` in Memory's own table, `indexed`, erased with its lineage
  and archive mark). You write it with Memory's move (`core.memory().put_record(...)`), which brings the index rows.
  It is found by the core's search and reached by an erase with your body switched off.
- From the next landing: writing an Entity with a document and a Claim with sources.
- IDS, STATES AND MOMENTS go into rows of a table of your own (`Shape::Table`, a table named under your pack).
- As built, and until the next landing, no erase reaches a row of a pack's own table, and `erased_with` on a table
  kind is read by nothing. So put no word of content, no address and no name into a table row. Then "an erase leaves
  no content" holds with no code of yours. A row you keep on purpose after an erase (mail keeps the fence that stops
  an erased message from landing again) holds no content, and your notes say that it stays and why. Ruled: an erase
  leaves no content anywhere and no row and no mark of the pack's; the core's own rows about acts keep the row's id.
- A kind whose rows belong to the person their place names (a mailbox) says `.personal_rows_exported_under(setting)`,
  naming a risky key of yours, off by default: only while it is on does the Owner's export carry a member's rows.
- A row of your own table is written in the stored form by name (`Draft::in_form`, read with `read_in_form`) when
  you may ever add a field to it: a row written positionally (`Draft::of`) cannot take a field with a default later.
- A record's origin is a fingerprint (`Id::of(PURPOSE, &[...])` of who named the thing and by what), never the
  content or a field's value: Memory refuses an id made from content.
- A row of your own table that a verb reads by an id: cut to the call's place yourself
  (`row.place.is_inside(&cx.place)`) and answer a row out of reach with the same word and the same text as a row that
  is not there. The view narrows Memory's rows, not your tables.
- From the next landing: your pack's sealed formats, each with its capsule class (`SealedFormatDecl`, `CapsuleClass`).

VERBS (`d.verbs`): `VerbDecl::read(name, input, output)`, `VerbDecl::write(name, input, output, class, undo, &effects)`.
- The class is a constant of the contract (`core_pack_api::decls::checkin::classes`): `REVERSIBLE_WORK` for work that
  can be taken back, `OUTBOUND_SEND` for a send, `STANDING_GRANT_WORK` for an entry only the core calls (the entry
  that hears, an `on_outcome` entry). Say the class that is TRUE. A send asks every time unless a row of the Owner's
  says otherwise (by the shipped table an Owner's own send goes with no ask; a member's asks).
- The undo is true too: `Undo::ByVerb` names a verb that really undoes this one; a send is `OneWay`; where you can
  name none, `Unstated`. `OneWay` and `Unstated` hold on silence. Never name a verb as an undo to make a test pass.
- A write's answer is KEPT by the Gate for a repeat of the call, bytes and all, and an erase does not reach it. A
  write answers ids, counts and states, never words. The rare write that must answer content says
  `answer_not_kept: true`. A read's answer is not kept.
- The power a caller needs is the verb's own name. `words.role_presets` gives your own verbs to a role (`member`,
  `admin`, `delegate`); the presets of a pack in force join the role's row, except a power that a verb reaching a
  guarded effect is under.

SETTINGS (`d.keys`, `KeyDecl::new(name, default, strictest, rule)`):
- EVERY number, wait, cadence, pace, page size, parser bound and switch the old code held as a constant is a key whose
  default is today's value, read from the old code and not from memory. A value has no fraction.
- EVERY key carries one mark. NORMAL is the default. `.risky()` marks a key that only the Owner (or a Grant of the
  Owner's that names it) may change: a guard before data with no copy, money leaving, a secret leaving or the owner
  locked out; who can reach his accounts; who may read another person's data. Mail has two: the export of members'
  mailboxes and the search across every mailbox, both off. A key that is one person's choice about their own data
  sits at that person (`.at(&[PlaceKind::Vault, PlaceKind::Person])`) and is NORMAL.
- Offer a key only at a place where your code reads it. A job reads the values of its ONE act, so a key the job reads
  sits at the vault alone; a value kept at a person's place that the job never applies is a promise you do not keep.
- One value per row of a kind of your own, and per person there: `.at(&[PlaceKind::Vault, PlaceKind::Row,
  PlaceKind::PersonAtRow]).rows_of(&[KIND])`. DECLARE it today; a body reads and writes it from the next landing.
- Do not write a "never". A check that refuses names the key that would let the act through. Add no ask, cap, wait or
  expiry your brief does not name. A vendor's limit is a default with its reason in one line, never a refusal of ours.

JOBS (`d.jobs`, `JobDecl::new(name, When::Setting(cadence_key))`): the cadence is a key. A job that runs once per vault
says `.on_the_home_machine().may_be_taken_again()`. A job is also a write verb of the same name (declare it, with its
class, undo and effects), and its power is in `d.grant_asked`, the Grant the pack asks for ITSELF with the install. A
job fires once at the first tick after the install, then at its cadence. It goes with no ask only when its class is
reversible work, it reaches no guarded effect and it does not say `OneWay`.
The job's verb can also be called BY HAND: by a person, by a machine, by another pack's nested call (the chain's first
holder is then your body's actor). It is your own job only when `cx.actor` IS your pack's own holder: not "no person",
not "some pack" (`packs/pack-mail/src/body/fetch.rs`, `own_act`, shows how the holder is made). Every other call is
cut to the call's place, and a row the caller is not shown is not "gone".
- From the next landing: "this act is my own job's" as one function of the contract (until then the text above holds).
- From the next landing: arming a declared job for one subject and time.
- From the next landing: work of a pack's own with its try.
- A HEARD CHANGE (`labels.rs`): list the kinds in `d.hears` (your own, another pack's, the core's) and declare ONE
  job, `JobDecl::hearing(name).under_power(power)` (a power of `d.grant_asked`), and the verb of that name as a write
  of class `STANDING_GRANT_WORK`, `Undo::Unstated` (one-way is refused at the install), `callers: Callers::CoreOnly`.
  It runs on the home machine, at the vault's level, under your own Grant; never held, no guarded effect (part 4).
- It is told only what changes after its install; from the next landing: `JobDecl::hearing(name).from_the_start()`.

PORTS AND REQUESTS (a pack with a wire, or a port between packs):
- `d.ports_offered`: one port with its operations, each with its reach:
  `PortOperation::new(name, Reach::ReadOutside | Reach::EffectOutside, request_form, answer_form)`; `look_up: true` on
  an effect whose far side can be asked what became of it. A verb lists the operations it may call
  (`.calling(port, operation)`); an operation it did not declare stops the act.
- `d.requests`: one row per request your wire shapes (`RequestShape { host, method, path, class }`), each unambiguous.
  A request through a read operation leaves only when a row sorts it as a READ.
- The base host fills every declared port that leaves the vault. You name the far side by host in the request, and
  no TLS anywhere: the host's row for that destination says how the request leaves.
- A PORT BETWEEN PACKS (`platforms.rs`) has operations of reach `Reach::Inside`. ONE pack fills an operation for one
  call, and the caller names it: the offering pack keeps the filler's name in a row or a Setting of its own (no call
  of every filler, no default in the core). THE FILLER (`platform_filler.rs`) declares ONE verb per operation it
  fills, a read or a write with `.filling(port, operation)`, the port in `d.ports_filled` and the entries' names in
  `d.grant_asked.powers`; it needs no role preset. An entry for an operation that leaves the vault is refused.

## 4. The body

`CompiledBody::call(name, cx, view, input, core)` runs a verb or a job by name. The input is the core's whole frame:
read it with `core_pack_api::read_input(verb_decl, &cx.place, input)` and decode `frame.args` as your form. Settings
come as values in `cx.settings`. Reads go through the `view` and through `core.memory()`; you rank what you are handed
and never widen. A second verb, of the core's or another pack's: `core.call_verb(...)` gives done, refused or HELD; a
held inner act is no refusal (answer `Answer::waiting_on(id)` if you cannot finish without it; if your own rows are
right without it, write them, label the state honestly, and go on: the Gate resumes the held act after the answer).
`InnerCall::DoneNotAtHand` (your act ran again; the inner act was applied before) is done once and no empty answer.

A request that leaves the vault, a call between packs, a heard change:
- Build a `RequestFrame { host, method, path, query, headers, body, login, look_up }` and call
  `core.call_port(&PortCall::new(port, operation), &frame.encode(), envelope)`. Three answers: `Answered(bytes)` for a
  read (sent inside your act; the bytes are a `FarAnswer { status, body }` whatever the status: read a 401, a 404 and
  a 429 yourself and end in your own word); `Journalled(key)` for an effect (nothing has left; it leaves after your
  act's commit); `Refused`.
- A LOGIN is never in your hands. Your account row holds the HANDLE of a kept login (an id). The frame names it
  (`LoginUse { login, account, destination }`) and the broker places the value. A request of yours that names an
  authorization header, or holds a value the keystore knows, ends the act. A login that renews itself is the broker's
  work. The purpose of a login's use is the name of the verb that asks, so the Owner binds the login once per verb
  that uses it: publish how an account's id is made, and say in your notes when a new version adds such a verb.
- A SEND TO PEOPLE names its recipients in the frame of the call (`ActInput::recipients`, `reads_recipients` on the
  verb) and hands `call_port` a `BoundEnvelope` (the row and the revision that was APPROVED, every recipient, the
  account, the attachments). The Gate compares it at admission and again before the request leaves: a row written by
  another act since is a changed envelope and nothing is sent. Bind the envelope to the row whose erase or edit must
  stop the send, and carry the approved revision in the verb's input.
- THE OUTCOME of an effect reaches the verb you name in `on_outcome` (declared `Callers::CoreOnly`), once, as an act
  of the pack's own, with `OutcomeTold` (sent with the far side's answer, failed with a word, not confirmed). There
  you settle your own row. Write "sent" only when the answer proves it. Never settle on a caller's word, never send
  again yourself. The request and the answer leave the Gate's rows in that commit: write what you need later (the
  provider's id) into your own rows there.
- AN UNKNOWN OUTCOME is looked up, never sent again blindly. You shape the question (`RequestFrame::look_up`, a
  read) and you read its answer (`CompiledBody::read_look_up`: taken, not there, cannot tell; the default is "cannot
  tell", and then the Owner is asked). An id the far side must find again (a Message-ID) is made from `cx.act`.
  The Gate SENDS AGAIN on "not there": answer it only where the provider documents that answer as proof. A search
  that finds nothing proves nothing; mail answers "taken" or "cannot tell" and never "not there".
- Large bytes are not in a body's hands yet: an attachment is a description, read from the service on open.
- From the next landing: large bytes in a body's hands (`stage_blob`, `read_blob`).
- A CALL OF A FILLER: `core.call_port(&PortCall::new(port, operation).filled_by(pack), &request, None)`. Four answers:
  `Answered(bytes)`, the entry's output; `Held(held)`: answer `Answer::waiting_on(held)`; `DoneNotAtHand`; `Refused`
  (`gate.not_a_filler`; `pack.route_halted`: not installed, or off). `.answered()` gives the bytes or a refusal.
- A FILLER'S ENTRY is handed the caller's request as the `args` of its frame, at the caller's place, with its own
  Settings and view: no row or Setting of the caller's pack, and not which pack called. Every holder on the way stays
  and narrows its view and its onward calls. A READ entry keeps no answer and may run twice.
- THE ENTRY THAT HEARS reads `HeardChanges::read(input)?`: one stretch in commit order (64 changes, or the job's
  `.in_stretches_of(n)`), for each row its `key`, `kind` and `how` (`HeardHow::Written`, `Changed`, `Archived`,
  `Erased`), never the row: read it with `view.get(&change.key)`. ANSWERING ACKNOWLEDGES: the cursor moves in the
  commit of your batch, so a stretch is done once; a refusal moves nothing and the stretch is told again.

## 5. When the core lacks something

You have no write access to the core and you do not need it. A need is ONE line in `CORE-CHANGE-REQUESTS.md`
(`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`) and one line starting
`NEED-NOW` for your lead; then you go on with your next piece and report the blocked sentence as NOT PASSED. The answer
is a change made by a builder of the core, read a second time, landed, and named to you as a branch to merge. It is
never an edit of yours, never a way round inside the pack, never a weakened sentence.
- File a need EVEN WHEN YOUR GATE PASSES WITHOUT IT. Mail's first run filed nothing, because its stand-in answered a
  look-up with a 404 that no mail service gives; the gate passed and the pack could not have worked against a real
  provider. A stand-in shaped to fit the core is a core change request.
- Needs your brief already lists by their id are not filed again: build to the contract as written, say the sentence
  is not passed with that id.
- Every request is counted at your gate. Zero is the goal, and an honest count is the rule.

## 6. Tests, in seconds

- The loop: `cargo check -p pack-<name>` (mail: 0.26 s after a one-line edit) and `cargo test -p pack-<name>` (mail:
  5.5 s for 125 tests). Build the tests under `tests/` as ONE binary (one `tests/<name>/main.rs` that names the other
  files as modules): each test file of its own is one more link, and every change of the core reaches your tests.
- Before a hand-in: `python3 -I tools/test_change.py pack-<name>`. A change of the core runs the core's tests and two
  canary packs (`canary_packs` in the root manifest); every pack's tests run after the merge and never block it.
- Three kinds. (a) Pure parts and the declaration, in `src/tests.rs`, with `proptest` for ported rules: every numbered
  fix comment of an old file is a case a property can produce. (b) The pack in a real, rooted vault through the Gate:
  `open`, `call`, `tick` only, every row written through a verb. (c) A pack with a wire: against a service on
  loopback, one test per sentence of your gate, NAMED as the sentence, and one test of the whole path in one vault.
- THE SET-UP of (b) and (c) is ONE crate, `proofs-host`; its `NOTES.md` lists every helper, and you write none again:
  `let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));` `vault.install(&declaration());`
  `let out: Out = vault.owner(VERB, &args, place);`. A member, by your role preset: `let_in`, then `call_as`. A second
  machine: `pair_a_second_machine`, `exchange_with`. The stand-in: `Service::start(routes)` and `Build::reaching`;
  over TLS `Service::start_over_tls` and `Build::reaching_over_tls`. The Owner's erase with his own confirm: `erase`.
- Nothing by hand: no test gives the pack a Grant or lifts a hold; `install` is the core's own verb and one tick.
- The four every pack owes: installed and used with no step by hand; close, reopen and tick with the same result
  once; a second reader who must not see does not see (try him in the same place without the power, and in another
  place with it); an erase reaches everything, with your body switched off.
- THE STAND-IN ANSWERS AS THE PROVIDER DOES. Read each route's request and answer shapes from the old wire's code or
  the provider's own pages, and say in your notes which. No real account, no real mailbox, nothing leaves the machine.
- Prove an erase by a scan of EVERY stored row for distinctive bytes (the words, an address, the encoded form of what
  was sent), and assert first where those bytes sit before the erase. A check that cannot see them proves nothing.
- Assert on the side that matters: "one send" is counted at the service, before the close and after the reopen.
- No test door: no `cfg`, feature or environment variable changes what the crate compiles to. No `#[ignore]` on a
  sentence of your gate: a sentence the core cannot carry is a request and "not passed".
- The models to read first: `hosts/node/tests/outside/pack_port.rs` (a pack with a read and an effect),
  `renewal.rs` (a login that renews itself), `looked_up_by_the_pack.rs` (a look-up the pack shapes and reads).

## 7. From the old code

Your brief marks every old file: COPY (the file and its tests, imports changed), PORT (the rule is kept and the code
around it is not: values in, values out), REWRITE (the old code is the list of cases, not the source), DROP (not
carried; its invariant is a test of yours). The new tree never names the old one.
- A PORT keeps every rule: bounds, refusals, the order of a precedence. A second reader will compare your file with
  the old one line by line; do it yourself first. The first port of mail's parsers took 14 minutes and dropped 35 rules.
- A mechanism the core holds once is not ported: hashing and ids (the fingerprint, with a declared purpose), time
  (`cx.at`), retries and cursors of a job (the job's declaration), "may this reader see it" (the view), a key that
  makes a call safe to repeat (`cx.act`), a cache (none), an HTTP client or a token refresh (a declared request).
- Hostile bytes: no scan of the rest of the input per byte. A bound is a value handed in, with today's number as the
  default of a key.

## 8. The five beacons, as numbers you measure before you hand in

1. SMALL CODE: lines of Rust of your crate, tests apart, against the lines of old code each piece stands for (a table
   in your notes). Mail: 2,335 lines of its own for about 12,000 old lines; 1,755 lines of parsers for about 2,300.
2. GOOD FOR CI: `tools/crate_seconds.sh pack-<name>`: seconds of the check after a one-line edit, seconds of the
   tests, lines. Measure three times on a shared machine and give the spread. Budget: check under 10 s (a pack should
   be under 1 s), crate under 40,000 lines.
3. UNTANGLED: `python3 -I tools/check_order.py` (0 faults: you name `core-pack-api` alone),
   `python3 -I tools/lint_boundaries.py` (run it AFTER writing your notes too: it scans them),
   `python3 -I tools/check_budget.py`. Count the files you opened outside your crate.
4. CAN BE ITERATED OVER: no figure needs a special build. Name the places where a counter would hang; build none.
5. FAST AND EFFICIENT comes after. You add no code for it.

## 9. The mistakes the first builders made or nearly made (1 to 10 mail's; 11 to 15 a port and a heard change)

1. A stand-in shaped to fit: the gate passed, and no request was filed "because no sentence is blocked". See part 5.
2. A test that passed for the wrong reason, twice: plain words searched for in a request that carried them encoded;
   a member "refused" for a key he could never have changed. Assert first that the thing you look for is there.
3. A door of the pack's own left open, twice: a row of its own table read by its id with no cut to the call's place;
   and "this is my own job" read as "the actor is no person", then as "the actor is a pack". Compare the whole holder.
4. Writes that answered with content. The Gate keeps a write's answer; an erase left the words in that row.
5. Content in a row of the pack's own table, counting on the erase. Nothing reaches it. Content lives in the record.
   A row about a heard row is keyed by that row's key, holds no word of it, and is deleted on `Erased` and `Archived`.
6. A parser written by hand where the old code used a library, and a port that dropped the old file's rules.
7. A declaration that was not true: two verbs named as each other's undo (or one as its own) that undo nothing; an
   entry only the core calls declared as reversible work; words, a kind and a mode declared before any code used
   them; a refusal with a word the pack did not declare. Nothing checks it but you.
8. "Sent" written without proof, and "not there" answered without proof: a send settled from an answer with no
   provider id in it; a look-up that found nothing read as "it never arrived": the Gate would have sent the mail twice.
9. Trust kept across a change: a reconnect with another login went on from the old cursor; an approval did not name
   the account or the parent it was given for. What was approved, and what was checked, is bound to what it was.
10. Not looking at the lead's answers for fourteen minutes (ten commits in a form the lead had just changed); numbers
    written from memory where the old code had them; one measurement on a loaded machine taken for the figure.
11. Narrowing every power of a pack that hears: its job fires at the vault. Narrow `memory.read`, not the job's power.
12. Counting your entry's runs by the verb's name: one run leaves three receipts; count the pack's (`HolderKind::Pack`).
13. Leaning, from the entry that hears, on a filler that can be held (a send): the entry is refused and the Owner is
    asked at EVERY stretch. One refusal stops the whole stretch: refuse only when nothing of it may be acknowledged.
14. Calling a filler otherwise when the act runs again: the n-th call of an operation in an act is bound to its first
    filler and request. And declaring a filler's entry that counts, sends or reserves as a read: it is a write.
15. Spelling another pack's port, kind and forms from memory: your crate cannot name its crate. Copy them from its
    `NOTES.md` and compare one request and one answer, byte for byte, in a test with that pack as a dev-dependency.

## 10. Your hand-in

- Work through EVERY piece of your list in the order given; time left is for the next piece, not for an early hand-in.
  When nothing more can be built on the core as it is, say why, item by item, and stop: do not make work.
- Small commits. Subject: `pack-<name>: <what this commit changes>`, imperative, at most 72 characters, no full stop.
  The why, what was measured and the brief or card it answers go in the body. No attribution line, no signing, no push.
- Everything you commit is public. No secret, key, token, private address, private path, machine name, account name
  or person's name in a commit, a note, a comment or a test; a made-up login is visibly made up; test addresses are at
  example domains. Notes say "on the builders' machine", never its name.
- `NOTES.md`: the three numbers at the top; the table of your gate, sentence by sentence (passed, or not passed with
  the request's id, and the test); the table of old lines; what stays after an erase and why; what is NOT done, each
  with its reason; the names other packs lean on (your send verb, the kinds others hear, a port's forms).
- A mistake of your own is the first line you write to your lead, with the time. Every builder made one; the ones who
  said so at once cost nothing.
- Your work is read a second time against the old code and your gate's sentences. Expect findings on a pack that
  passes its gate (mail: 5 heavy and 26 medium on 2,000 lines), and a second run to mend them.
