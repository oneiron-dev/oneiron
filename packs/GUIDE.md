# The pack builder's guide

You build ONE pack of the engine: one crate under `packs/`. This page is for a builder who has never seen this tree.
It was written after the core and one pack (mail) were built, from what building them taught. Read it whole, then your
pack's brief, then the examples: `proofs/proofs-test-client/` (small: the test client tests install), `packs/pack-mail/` (a wire, a job, a send, its outcome),
`proofs/proofs-host/tests/example_packs/` (a port between packs, a heard change; `library.rs`: Memory's moves, large
bytes, a Setting at a row). Where this page and the code differ, the code wins, and that is one line for your lead.

## 1. What a pack may touch, and what it may not
- YOURS: the folder `packs/pack-<name>/` and nothing else. A new folder joins the workspace by itself (`packs/*`); the
  one file outside it that changes is `Cargo.lock`, which cargo writes. That is not a broken rule.
- Your crate names ONE crate of the core as a normal dependency: `core-pack-api` (with `serde` and `postcard` from the
  workspace). It gives you the contract and, named again, the values it is made of (`core_pack_api::base`, `rows`,
  `decls`). Dev-dependencies may name what your tests open: `proofs-host` (part 6), the core crates whose forms your
  tests name, `proptest`, and a pack whose port you fill or whose kind you hear.
- What ANOTHER PACK PUBLISHES you name by its crate of forms (`packs/forms-*`, one a port): `forms-tasks = { path =
  "../forms-tasks" }`, a normal dependency. Its types are the forms; you spell none of them again.
- NOT YOURS, ever: `core/`, `hosts/`, `proofs/`, `tools/`, the root manifest, another pack. You copy no type of the
  core, name no second crate of the core to reach a type, and keep no table of your own in place of Memory's rows.
- A library the old code leaned on for parsing or encoding (charsets, base64, dates, an HTML tree) is BROUGHT, in your
  own `Cargo.toml`, at the old lock file's version; never its twin by hand (mail's date reader overflowed, three
  scans were quadratic). Measure its first build. No outside crate reads a clock, opens a socket or starts a thread.
- A pack's code has no clock, no random number, no thread, no timer, no file, no socket, no credential and no state
  kept by the process. The moment is `cx.at`. Work for later is a declared job, declared work or an effect outside.

## 2. What a pack is
- Two functions in `src/lib.rs`: `pub fn declaration() -> Declaration` (data: the core installs it, pins it by name,
  version and content hash, shows its verbs, arms its jobs, judges every call from it) and `pub fn body() -> YourBody`
  (code, which implements `core_pack_api::CompiledBody`). The core never reads your code to decide anything; your
  body runs only after the Gate has judged the call.
- The three rules, as they bind a body. (1) A body does not write: it is handed a context, a view the Gate has
  narrowed, and its input, and it ANSWERS with output bytes and a `Batch` of the rows it wants changed; the Gate
  applies the batch whole or refuses it. (2) A body judges no permission: the power was judged before it ran; it
  asks nobody and grants nothing. (3) A body starts nothing.
- The folder, as mail has it: `Cargo.toml` (`[package.metadata.order] layer = "pack"`), `PACK.md` (text for models),
  `NOTES.md` (your hand-in), `CORE-CHANGE-REQUESTS.md` (empty is the goal), `src/lib.rs` (EVERY name the pack
  declares, as constants), `src/declaration.rs`, `src/forms.rs`, `src/body/` (one module per group of verbs; no file
  over about 800 lines), pure logic in modules of its own, `src/tests.rs`, ONE test target under `tests/` (part 6).

## 3. The declaration, item by item
Start with `Declaration::new(PACK, VERSION)`; `d.body = BodyForm::Compiled`. Test it first: it validates, its pin is
stable, every name it uses resolves. Declare nothing that no code ends in, reads or writes.

ROWS (`d.kinds`, `KindDecl::new(name, table, Shape)`):
- CONTENT goes into a Record of Memory's (`Shape::Record` in Memory's own table, `indexed`, erased with its lineage
  and archive mark), written with Memory's move (`core.memory().put_record(...)`), which brings the index rows. It
  is found by the core's search and reached by an erase with your body switched off. A record's content is not
  replaced: write a new record.
- AN ENTITY WITH A DOCUMENT (`Shape::Entity { document: Some(DocumentForm::Text) }` in `TABLE_ENTITY`) is written
  with `core.memory().put_entity(view, kind, &writer, NewEntity { .. })`, A CLAIM WITH SOURCES (`Shape::Claim` in
  `TABLE_CLAIM`) with `state_claim(view, kind, &writer, NewClaim { .. })`: each answers the id and a batch. A source
  (`written_from`) your act is not shown is refused, whatever view you hand in. Copy the calls from `library.rs`.
- IDS, STATES AND MOMENTS go into rows of a table of your own (`Shape::Table`, a table named under your pack).
- A TABLE WITH A READER RULE: `KindDecl::new(CARD, CARD, Shape::Table).read_by(ReaderRule::ReadersOfSources)` (or
  `AnyoneInThePlace`; `SubjectAndOwner` is refused at the install). Write its row and the lineage in one call that
  names the sources: `core.memory().put_table_row(view, kind, &writer, draft, &[source_key])`. The view then gives
  the row only to the readers the rule admits. A bare draft of such a row is refused (`memory.no_source_named`); so
  is a delete of a row your act's view did not give (`memory.not_shown`). A table with NO rule is given whole.
- ROWS THAT GO WITH AN ERASE: the source's kind names the derived kind
  (`page.erased_with = vec![CARD, KIND_LINEAGE, KIND_ARCHIVE_MARK]`), and the derived row's key is the stored id of
  its source, then a part that begins with `/` (`<id>/card`; a new key `<id>card` is refused). An erase and a delete
  of the source take the declared rows and their large bytes; an erase also takes a row that names it as a source.
- EVERY OTHER ROW of a table of yours is reached by no erase: put no word of content, no address and no name into
  it. Ruled: an erase leaves no content anywhere and no row and no mark of the pack's. A row you keep on purpose
  (mail's fence that stops an erased message from landing again) holds no content; your notes say it stays and why.
- PERSONAL ROWS (a mailbox): `.personal_rows_exported_under(setting)`, a risky key of yours, off, lets the Owner's
  export carry a member's rows. NOT JOINED YET: today an export leaves EVERY row of such a kind out, his own too.
- A row of your own table is written in the stored form by name (`Draft::in_form`, read with `read_in_form`) when
  you may ever add a field to it: a row written positionally (`Draft::of`) cannot take a field with a default later.
- A record's origin is a fingerprint (`Id::of(PURPOSE, &[...])` of who named the thing and by what), never the
  content or a field's value: Memory refuses an id made from content.
- A row of your own table that a verb reads by an id: cut to the call's place yourself (`row.place.is_inside`) and
  answer a row out of reach as one that is not there. The view narrows Memory's rows and a table with a reader rule.
- YOUR SEALED FORMATS (`core_pack_api::decls::secret`): `d.sealed_formats = vec![SealedFormatDecl { purpose, class }]`,
  one per purpose your capsules are sealed for; the purpose is under your pack's name, in `d.words.purposes`, once.

VERBS (`d.verbs`): `VerbDecl::read(name, input, output)`, `VerbDecl::write(name, input, output, class, undo, &effects)`.
- The class is a constant of the contract (`core_pack_api::decls::checkin::classes`): `REVERSIBLE_WORK` for work that
  can be taken back, `OUTBOUND_SEND` for a send, `STANDING_GRANT_WORK` for an entry only the core calls (the entry
  that hears, an `on_outcome` entry, a work's entry). Say the class that is TRUE. A send asks every time unless a
  row of the Owner's says otherwise (by the shipped table an Owner's own send goes with no ask; a member's asks).
- The undo is true too: `Undo::ByVerb` names a verb that really undoes this one; a send is `OneWay`; where you can
  name none, `Unstated`. `OneWay` and `Unstated` hold on silence. Never name a verb as an undo to make a test pass.
- A write's answer is KEPT by the Gate for a repeat of the call, bytes and all, and an erase does not reach it. A
  write answers ids, counts and states, never words. The rare write that must answer content says
  `answer_not_kept: true`. A read's answer is not kept.
- A READ THAT IS RECORDED: `VerbDecl::read(..).logged_in(KIND)`, KIND a plain table of yours. The Gate leaves one row
  per answered call (`ReadLogged::read(&row)`: who read, for whom, when, what was asked); your body does nothing.
- The power a caller needs is the verb's own name. `words.role_presets` gives your own verbs to a role (`member`,
  `admin`, `delegate`), except a power that a verb reaching a guarded effect is under.

SETTINGS (`d.keys`, `KeyDecl::new(name, default, strictest, rule)`):
- EVERY number, wait, cadence, pace, page size, parser bound and switch the old code held as a constant is a key whose
  default is today's value, read from the old code and not from memory. A value has no fraction.
- EVERY key carries one mark, NORMAL by default. `.risky()` marks a key that only the Owner (or a Grant of his that
  names it) may change: a guard before data with no copy, money leaving, a secret leaving or the owner locked out;
  who can reach his accounts; who may read another person's data (mail's two: members' mailboxes in the export, the
  search across every mailbox). One person's choice about their own data is NORMAL, at `PlaceKind::Person`.
- ON A VAULT WE HOST a member may be proved by a sign-in alone. `cx.actor` is that member all the same: a body cannot
  tell and must not try. Such a person changes no RISKY key, by their own call or through your body's: the act is
  refused `people.owner_key_asked` (the Owner's key is asked for). Reading a key is unchanged.
- Offer a key only at a place where your code reads it. A job reads the values of its ONE act, so a key the job reads
  sits at the vault alone; a value kept at a person's place that the job never applies is a promise you do not keep.
- ONE VALUE PER ROW of a kind of your own: `.at(&[PlaceKind::Vault, PlaceKind::Row]).rows_of(&[KIND])` with
  `.sync(Sync::Install)` (another sync is refused at the install; `PersonAtRow` adds one per person). A body reads it:
  `core.setting_at_row(&KEY, &KIND, &row_key, None)?` (`Some(person)`: only for the act's caller or the one it is
  for); a row the act's view does not give reads as no row. A PERSON sets it, with the core's verb
  `setting.set_at_row`, in an act at the row's own place. It is never signed, it is KEPT ON THE MACHINE WHERE IT
  WAS SET (a second machine reads the default), and it goes with its row.
- Do not write a "never". A check that refuses names the key that would let the act through. Add no ask, cap, wait or
  expiry your brief does not name. A vendor's limit is a default with its reason in one line, never a refusal of ours.

JOBS (`d.jobs`, `JobDecl::new(name, When::Setting(cadence_key))`): the cadence is a key. A job that runs once per vault
says `.on_the_home_machine().may_be_taken_again()`. A job is also a write verb of the same name (declare it), and its
power is in `d.grant_asked`, the Grant the pack asks for ITSELF with the install. It fires at the first tick after the
install, then at its cadence; with no ask only when it is reversible work, reaches no guarded effect, is not `OneWay`.
- The job's verb can also be called BY HAND: by a person, a machine, another pack's nested call. Ask
  `cx.is_own_act_of(&PACK)`: true only for an act the core started for your pack under its own Grant (a job's firing,
  a try of your work, the entry that hears, an outcome entry). Every other call is cut to the call's place, and a
  row the caller is not shown is not "gone". A fill inside another pack's own job is the CALLING pack's own act.
- ARM A JOB FOR ONE ROW AND TIME: declare `JobDecl::new(EXPIRE, When::PerArming).at_its_subject().under_power(POWER)`
  and its verb. A WRITE of yours answers `Answer { batch, ..Answer::default() }.arming(EXPIRE, row_key, Moment(due))`
  (or `.disarming(EXPIRE, row_key)`); arming again replaces the time. It fires once, as your own act at the row's
  place, and its verb reads the row's key: `armed_about(input)?`. The row is of a kind of yours, and your batch puts
  it or it sits inside the act's place: else the act is refused. The arming ends with its row. ON ONE MACHINE: it
  fires where its due row is; a job that also says `.on_the_home_machine()`, armed on another machine, never fires.
- WORK OF YOUR OWN WITH ITS TRIES: `d.work.push(WorkDecl::new(STEP))` (`.may_be_taken_again(&[words])`: a next try
  needs no person) and the verb STEP as its entry: a write of class `STANDING_GRANT_WORK`, `Undo::Unstated`,
  `callers: Callers::CoreOnly`, its power in `d.grant_asked`. A write of yours answers `.enqueuing(STEP, key, bytes)`:
  the same kind and key is ONE piece of work. The entry reads `WorkTry::read(input)?` (`key`, `bytes`, `number`,
  `left`) and answers `.then(NextMove::TryAgainAfter { after_ms, left })` or `NextMove::GiveUp { word }`; with no
  `.then` the work is done. A try cannot wait on a held act yet: it may call no verb that asks, and it cannot send.
- A HEARD CHANGE (`labels.rs`): list the kinds in `d.hears` (your own, another pack's, the core's) and declare ONE
  job, `JobDecl::hearing(name).under_power(power)` (a power of `d.grant_asked`), and the verb of that name as a write
  of class `STANDING_GRANT_WORK`, `Undo::Unstated` (one-way is refused at the install), `callers: Callers::CoreOnly`.
  It runs on the home machine, at the vault's level, under your own Grant; never held, no guarded effect (part 4).
  It is told only what changes after its install: hearing from the start is not built.

PORTS AND REQUESTS (a pack with a wire, or a port between packs):
- `d.ports_offered`: one port, its operations each with a reach (`Reach::ReadOutside` or `Reach::EffectOutside`):
  `PortOperation::new(name, reach, request_form, answer_form)`; `look_up: true` on an effect whose far side can be
  asked what became of it. A verb lists the operations it may call (`.calling(port, operation)`); any other stops it.
- `d.requests`: one row per request your wire shapes (`RequestShape { host, method, path, class }`), each unambiguous.
  A request through a read operation leaves only when a row sorts it as a READ. The base host fills every declared
  port that leaves the vault: you name the far side by host in the request, and no TLS anywhere (the host's row for
  that destination says how the request leaves).
- A PAID READ (one search a provider charges for): the same call through a read operation, its row of the class `Pay`,
  from a verb declared a write. It leaves ONCE for its act, and a repeat of the act is given the first answer, kept
  even when the verb says `answer_not_kept`. State what it cost in `Answer::cost`: the receipt says it.
- A PORT BETWEEN PACKS (`platforms.rs`) has operations of reach `Reach::Inside`. ONE pack fills an operation for one
  call, and the caller names it: the offering pack keeps the filler's name in a row or a Setting of its own (no call
  of every filler, no default in the core). THE FILLER (`platform_filler.rs`) declares ONE verb per operation it
  fills, a read or a write with `.filling(port, operation)`, the port in `d.ports_filled` and the entries' names in
  `d.grant_asked.powers`; it needs no role preset. An entry for an operation that leaves the vault is refused.

## 4. The body
`CompiledBody::call(name, cx, view, input, core)` runs a verb or a job by name. The input is the core's whole frame:
read it with `core_pack_api::read_input(verb_decl, &cx.place, input)` and decode `frame.args` as your form. Settings
come as values in `cx.settings`. Reads go through the `view` and `core.memory()`; you rank what you are handed and
never widen. A second verb: `core.call_verb(...)` gives done, refused or HELD; a held inner act is no refusal (answer
`Answer::waiting_on(id)` if you cannot finish without it; else write your rows, label the state honestly and go on).
`InnerCall::DoneNotAtHand` (your act ran again; the inner act was applied before) is done once and no empty answer.
- A REQUEST THAT LEAVES THE VAULT: build a `RequestFrame { host, method, path, query, headers, body, login, look_up }`
  and call `core.call_port(&PortCall::new(port, operation), &frame.encode(), envelope)`. Three answers:
  `Answered(bytes)` for a read (sent inside your act; the bytes are a `FarAnswer { status, body }` whatever the
  status: read a 401, a 404 and a 429 yourself and end in your own word); `Journalled(key)` for an effect (nothing
  has left; it leaves after your act's commit); `Refused`. An answer that would carry a kept value is WITHHELD: a
  read ends in `secret.answer_withheld`; an outcome entry sees the status and an empty body.
- A LOGIN is never in your hands. Your account row holds the HANDLE of a kept login (an id); the frame names it
  (`LoginUse { login, account, destination }`) and the broker places the value and renews it ahead of its end. A
  request that names an authorization header, or holds a value the keystore knows, ends the act; so does
  `secret.login_ended` (the issuer ended it: tell the person to connect the account again). The Owner binds a login
  once per verb that uses it: publish how an account's id is made; say in your notes when a version adds such a verb.
- A SEND TO PEOPLE names its recipients in the frame of the call (`ActInput::recipients`, `reads_recipients` on the
  verb) and hands `call_port` a `BoundEnvelope` (the APPROVED row and revision, every recipient, the account, the
  attachments). The Gate compares it at admission and before the request leaves: a row written since is a changed
  envelope and nothing is sent. Bind it to the row whose erase or edit must stop the send; carry the revision in.
- THE OUTCOME of an effect reaches the verb you name in `on_outcome` (declared `Callers::CoreOnly`), once, as an act
  of the pack's own, with `OutcomeTold` (sent with the far side's answer, failed with a word, not confirmed). There
  you settle your own row: "sent" only when the answer proves it, never on a caller's word, never by sending again.
  The request and the answer leave the Gate's rows in that commit: keep what you need later (the provider's id).
- AN UNKNOWN OUTCOME is looked up, never sent again blindly: you shape the question (`RequestFrame::look_up`, a
  read) and read its answer (`CompiledBody::read_look_up`: taken, not there, or cannot tell, the default, and then
  the Owner is asked). An id the far side must find again (a Message-ID) is made from `cx.act`. The Gate SENDS AGAIN
  on "not there": answer it only where the provider documents it as proof; a search that finds nothing proves nothing.
- LARGE BYTES (a file, an attachment): `let hash = core.stage_blob(&bytes)?;`, then put a row and bind them in the
  SAME batch: `Batch::new().put(row).use_blob(key, hash)`; keep the length in the row. Read a stretch with
  `core.read_blob(view, &key, &hash, ByteRange { from, len })?`: your act's view must give the row and the row must
  use those bytes (else `gate.no_such_large_bytes`, whatever the reason); a stretch past the end is refused. The
  bytes go with the LAST row that uses them (a delete, an erase; an archive keeps them). Answer bytes from a READ
  verb only; an act that read them keeps no answer. A second machine holds the row WITH its bytes, or not yet.
- A CALL OF A FILLER: `core.call_port(&PortCall::new(port, operation).filled_by(pack), &request, None)`. Four answers:
  `Answered(bytes)`, the entry's output; `Held(held)`: answer `Answer::waiting_on(held)`; `DoneNotAtHand`; `Refused`
  (`gate.not_a_filler`; `pack.route_halted`: not installed, or off). `.answered()` gives the bytes or a refusal.
- A FILLER'S ENTRY is handed the caller's request as the `args` of its frame, at the caller's place, with its own
  Settings and view: no row or Setting of the caller's pack, and not which pack called. Every holder on the way stays
  and narrows its view and its onward calls. A READ entry keeps no answer and may run twice.
- THE ENTRY THAT HEARS reads `HeardChanges::read(input)?`: one stretch in commit order (64 changes, or the job's
  `.in_stretches_of(n)`), for each row its `key`, `kind` and `how` (`HeardHow::Written`, `Changed`, `Archived`,
  `Erased`), never the row: read it with `view.get(&change.key)`. An archive is told once; an erase once, the key
  alone, and only of a row it was told of; nothing its own act wrote or deleted. ANSWERING ACKNOWLEDGES: the cursor
  moves in the commit of your batch, so a stretch is done once; a refusal moves nothing and it is told again.

## 5. When the core lacks something
You have no write access to the core and you do not need it. A need is ONE line in `CORE-CHANGE-REQUESTS.md`
(`id | the signature or behaviour you need | why, in ten words | which sentence it blocks`) and one line starting
`NEED-NOW` for your lead; then you go on and report the blocked sentence as NOT PASSED. The answer is a change by a
builder of the core, named to you as a branch to merge: never an edit of yours, a way round or a weakened sentence.
- File a need EVEN WHEN YOUR GATE PASSES WITHOUT IT. Mail's stand-in answered a look-up with a 404 that no mail
  service gives: the gate passed and the pack could not have worked. A stand-in shaped to fit the core is a request.
- A need your brief lists by its id is not filed again: say the sentence is not passed, with that id. Count honestly.

## 6. Tests, in seconds
- The loop: `cargo check -p pack-<name>` (mail: 0.3 s after a one-line edit) and
  `python3 -I tools/test_change.py pack-<name> > <log> 2>&1` (mail: 6.8 s after a one-line edit, 3 crates compiled, on
  the loaded builders' host). Not `cargo test -p pack-<name>`: Cargo gives shared crates the features of the members ONE
  command selects, and that command selects your pack alone, so after any other run it builds core-gate, 13 outside
  crates and every crate above them again (mail: 44.5 s, 14 crates); test_change.py selects what every run selects
  (`tools/README.md`). Build the tests under `tests/` as ONE binary (one `tests/<name>/main.rs` that names the
  other files as modules): each test file of its own is one more link. The first build of a FRESH build folder is
  slow (the workspace's crates are optimized for tests): copy a warm `target` folder into a new worktree.
- Before a hand-in: `python3 -I tools/test_change.py pack-<name> > <log> 2>&1`, then
  `python3 -I tools/check_test_names.py <log>`. It runs your pack's tests and those of a proof that names your pack,
  prints the line `members run:`, the seconds and the counts, and exits 1 naming the member that failed.
- Three kinds. (a) Pure parts and the declaration, in `src/tests.rs`, with `proptest` for ported rules: every numbered
  fix comment of an old file is a case a property can produce. (b) The pack in a real, rooted vault through the Gate:
  `open`, `call`, `tick` only, every row written through a verb. (c) A pack with a wire: against a service on
  loopback, one test per sentence of your gate, NAMED as the sentence, and one test of the whole path in one vault.
- THE SET-UP of (b) and (c) is ONE crate, `proofs-host`; its `NOTES.md` lists every helper, and you write none again:
  `let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));` `vault.install(&declaration());`
  `let out: Out = vault.owner(VERB, &args, place);`. A member, by your role preset: `let_in`, then `call_as`. A second
  machine: `pair_a_second_machine`, `exchange_with`. The stand-in: `Service::start(routes)` and `Build::reaching`;
  over TLS `Service::start_over_tls` and `Build::reaching_over_tls`. The Owner's erase with his own confirm: `erase`.
  A vault we host and a member with no key: `Vault::open_hosted`, `let_in_by_account`, `signed_in`.
- The four every pack owes: installed and used with no step by hand; close, reopen and tick with the same result
  once; a second reader who must not see does not see (try him in the same place without the power, and in another
  place with it); an erase reaches everything, with your body switched off.
- THE STAND-IN ANSWERS AS THE PROVIDER DOES. Read each route's request and answer shapes from the old wire's code or
  the provider's own pages, and say in your notes which. No real account, no real mailbox, nothing leaves the machine.
- Prove an erase by a scan of EVERY stored row for distinctive bytes (the words, an address, the encoded form of what
  was sent), and assert first where those bytes sit before the erase. A check that cannot see them proves nothing.
- Assert on the side that matters: "one send" is counted at the service, before the close and after the reopen.
- Nothing by hand: no test gives the pack a Grant or lifts a hold (`install` is the core's verb and one tick). No
  test door (`cfg`, feature, environment variable), no `#[ignore]` on a sentence of your gate: it is "not passed".
- Read first, in `hosts/node/tests/outside/`: `pack_port.rs`, `renewal.rs`, `looked_up_by_the_pack.rs`.

## 7. From the old code
Your brief marks every old file: COPY (the file and its tests, imports changed), PORT (the rule is kept and the code
around it is not: values in, values out), REWRITE (the old code is the list of cases, not the source), DROP (not
carried; its invariant is a test of yours). The new tree never names the old one.
- A PORT keeps every rule: bounds, refusals, the order of a precedence. A second reader will compare your file with
  the old one line by line; do it yourself first. The first port of mail's parsers took 14 minutes and dropped 35 rules.
- A mechanism the core holds once is not ported: hashing and ids (the fingerprint), time (`cx.at`), a job's retries
  and cursors (its declaration), a queue with its retries (declared work), a timer for one row (an armed job), "may
  this reader see it" (the view), a repeat-safe key (`cx.act`), a cache (none), an HTTP client (a declared request).
- Hostile bytes: no scan of the rest of the input per byte. A bound is a key's value, today's number its default.

## 8. The five beacons, as numbers you measure before you hand in
1. SMALL CODE: your crate's lines of Rust, tests apart, against the old lines each piece stands for (a table).
2. GOOD FOR CI: `tools/crate_seconds.sh pack-<name>`, three times on a shared machine, with the spread: the check
   after a one-line edit (budget 10 s; a pack should be under 1 s), the tests, the lines (budget 40,000).
3. UNTANGLED: `python3 -I tools/check_order.py` (0 faults), `python3 -I tools/lint_boundaries.py` (again AFTER
   writing your notes: it scans them), `python3 -I tools/check_budget.py`. Count the files opened outside your crate.
4. CAN BE ITERATED OVER: no figure needs a special build. 5. FAST AND EFFICIENT comes after: add no code for it.

## 9. The mistakes builders made or nearly made (1 to 10 mail's; 11 to 15 a port, a heard change; 16, 17 the core's)
1. A stand-in shaped to fit: the gate passed, and no request was filed "because no sentence is blocked". See part 5.
2. A test that passed for the wrong reason, twice: plain words searched for in a request that carried them encoded;
   a member "refused" for a key he could never have changed. Assert first that the thing you look for is there.
3. A door of the pack's own left open, twice: a row of its own table read by its id with no cut to the call's place;
   and "this is my own job" read as "the actor is no person", then as "the actor is a pack". Ask `cx.is_own_act_of`.
4. Writes that answered with content, or with large bytes. The Gate keeps a write's answer: an erase left the words
   in that row. A write answers the row's key and the hash; a read verb answers the bytes.
5. Content in a row of the pack's own table that hangs on no record, counting on the erase. Nothing reaches it.
   A row about a heard row is keyed by that row's key, holds no word of it, and is deleted on `Erased` and `Archived`.
6. A parser written by hand where the old code used a library, and a port that dropped the old file's rules.
7. A declaration that was not true: two verbs named as each other's undo that undo nothing; an entry only the core
   calls declared as reversible work; words and a kind no code used; a refusal with an undeclared word.
8. "Sent" written without proof, and "not there" answered without proof: a send settled from an answer with no
   provider id in it; a look-up that found nothing read as "it never arrived": the Gate would have sent the mail twice.
9. Trust kept across a change: a reconnect with another login went on from the old cursor; an approval did not name
   the account or the parent it was given for. What was approved, and what was checked, is bound to what it was.
10. Not reading the lead's answers for fourteen minutes; numbers from memory; one measurement on a loaded machine.
11. Narrowing every power of a pack that hears: its job fires at the vault. Narrow `memory.read`, not the job's power.
12. Counting your entry's runs by the verb's name: one run leaves three receipts; count the pack's (`HolderKind::Pack`).
13. Leaning, from the entry that hears, on a filler that can be held (a send): the entry is refused and the Owner is
    asked at EVERY stretch. One refusal stops the whole stretch: refuse only when nothing of it may be acknowledged.
14. Calling a filler otherwise when the act runs again: the n-th call of an operation in an act is bound to its first
    filler and request. And declaring a filler's entry that counts, sends or reserves as a read: it is a write.
15. Spelling another pack's form again. Its crate you cannot name; the crate of its published forms you can
    (`packs/forms-<port>`), and a form that changes there stops the build of every pack that uses it, where a copy
    reads a new value wrongly while the Engine runs. No crate holds the form yet: make it in the publisher's name,
    move the publisher's own type into it, and keep the bytes of each form (`kept_bytes.tsv`, `packs/kept_bytes.rs`).
    A form grows at its END alone. `python3 -I tools/check_forms.py --packs pack-<name>` finds a copy. A kind is
    named by the constant that crate holds (`forms_calendar::kinds::EVENT`); a port, and a kind no crate holds yet, is
    still named from its owner's `NOTES.md`: the build resolves each such name.
16. Arming a job for a row the caller named, at a place the act may not write to: the firing would run there under
    your Grant. It is refused: arm for a row your batch puts, or one inside the act's place.
17. Counting on a second machine. A value at a row stays where it was set; a job for the home machine armed on
    another never fires; a row your body DELETED comes back from the other machine (only an erase travels).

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
- A mistake of your own is the first line you write to your lead, with the time: said at once, it costs nothing.
- Your work is read a second time against the old code and your gate: expect findings, and a second run to mend.
