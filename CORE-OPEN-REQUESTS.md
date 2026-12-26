# Open core change requests

Scanned 97 `packs/*/CORE-CHANGE-REQUESTS.md` files before the Wave 0 move. Open: 660 requests.

One entry per pack and ID. Shared requests appear for each pack that describes a need; bare references to other lists do not count.
Partial answers retain the outstanding work. Completed, withdrawn and pack-only requests are excluded.
Sources refer to the pre-move tree (`f4ee7d752`). `NEW` is the label used in the source when no ID was assigned.

| ID | Pack crate | Request | Source |
| --- | --- | --- | --- |
| `CORE-WRITES-PACK-ROWS` | `pack-ads` | Let a bodyless pack write its own Claim kinds through the core with the proved writer class. | `packs/pack-ads/CORE-CHANGE-REQUESTS.md:7` |
| `G139` | `pack-ads` | Admit only the designated connector as writer of `ads.result`. | `packs/pack-ads/CORE-CHANGE-REQUESTS.md:12` |
| `G14` | `pack-ads` | `skills` reads a declared file of this pack at the pin in force, across an upgrade and a removal. | `packs/pack-ads/CORE-CHANGE-REQUESTS.md:15` |
| `AFFECT-N1` | `pack-affect` | Hear a change of EVERY claim, told `Written`/`Changed` when its approval or belief changes: e.g. `d.hears_tables = vec![TABLE_CLAIM]`. | `packs/pack-affect/CORE-CHANGE-REQUESTS.md:5` |
| `AFFECT-N4` | `pack-affect` | Let a hearing arm its pack's job for a visible row at a world's place, with the same checks as a write. | `packs/pack-affect/CORE-CHANGE-REQUESTS.md:8` |
| `G45` | `pack-affect` | Let a body supersede a claim through `MemoryCalls`. | `packs/pack-affect/CORE-CHANGE-REQUESTS.md:15` |
| `G11` | `pack-affect` | Search claims by a field instead of scanning every visible claim. | `packs/pack-affect/CORE-CHANGE-REQUESTS.md:16` |
| `AB-G1` | `pack-agent-buyers` | An erase of a project: the Owner's erase of every row at a project's place, through `memory.erase`'s path. | `packs/pack-agent-buyers/CORE-CHANGE-REQUESTS.md:5` |
| `G14` | `pack-agent-buyers` | Let a pack read another pack's file. | `packs/pack-agent-buyers/CORE-CHANGE-REQUESTS.md:7` |
| `G30` | `pack-agent-buyers` | Let a pack bring its own agent. | `packs/pack-agent-buyers/CORE-CHANGE-REQUESTS.md:7` |
| `ADEF-NEW-1` | `pack-agent-definitions` | Expose `grant.narrow` to pack bodies to keep selected powers and restrict reach, with a proposal option. | `packs/pack-agent-definitions/CORE-CHANGE-REQUESTS.md:8` |
| `ADEF-NEW-5` | `pack-agent-definitions` | A body reads the slice of the act's agent: the powers, places and tools its Grant holds at the act's place (`ActContext` or `CoreCalls`, read-only). | `packs/pack-agent-definitions/CORE-CHANGE-REQUESTS.md:12` |
| `ADEF-NEW-7` | `pack-agent-definitions` | `AdmitOfActArgs` gains the reach of the Grant, the core giving the admitted agent's Grant there instead of at the whole vault. | `packs/pack-agent-definitions/CORE-CHANGE-REQUESTS.md:14` |
| `ADEF-NEW-8` | `pack-agent-definitions` | A pack that hears `people.person` can tell a removal: `HeardHow::PutOut` (and `LetBackIn`), or the person row's form readable through `core-pack-api`. | `packs/pack-agent-definitions/CORE-CHANGE-REQUESTS.md:15` |
| `ADMIT-HELD-KEY` | `pack-agent-definitions` | The core applies a person's held `pack.admit_agent_of_act` after the yes. | `packs/pack-agent-definitions/CORE-CHANGE-REQUESTS.md:16` |
| `ADMIT-RETIRED-OUTCOME` | `pack-agent-definitions` | `CoreCalls::inner_outcome` found by the order of the body's call of the verb in its act (not its input), or a body's read of its own archived row. | `packs/pack-agent-definitions/CORE-CHANGE-REQUESTS.md:17` |
| `HEALTH-TRY-ROW` | `pack-agent-health` | A kind for a try of Run's that a pack's kind may be `erased_with` / `goes_with`, and a read of the try's doer and lineage (part of G15 and G76). | `packs/pack-agent-health/CORE-CHANGE-REQUESTS.md:7` |
| `HEALTH-FIXED-RANDOM` | `pack-agent-health` | The test set-up's `Build` hands the base host's `Opening::random` a fixed stand-in source. | `packs/pack-agent-health/CORE-CHANGE-REQUESTS.md:9` |
| `record_served` | `pack-agent-loop` | Expose `ActMemory::served_to` as a source so derived rows are erased with anything served to the act or its nested calls. | `packs/pack-agent-loop/CORE-CHANGE-REQUESTS.md:3` |
| `journal-before-send` | `pack-agent-loop` | Persist a journal row before an unkept model call or return its original result on replay. | `packs/pack-agent-loop/CORE-CHANGE-REQUESTS.md:4` |
| `CARRY-SEAT` | `pack-agent-loop` | Let a dispatched agent's seat forward calls within a carry session bound to that agent's run. | `packs/pack-agent-loop/CORE-CHANGE-REQUESTS.md:5` |
| `G95` | `pack-agent-voices` | Let a person read their own captured pack. | `packs/pack-agent-voices/CORE-CHANGE-REQUESTS.md:3` |
| `G35` | `pack-agent-voices` | Check the route before a clip leaves. | `packs/pack-agent-voices/CORE-CHANGE-REQUESTS.md:4` |
| `G7` | `pack-agent-voices` | Report the outcome of a filler's send. | `packs/pack-agent-voices/CORE-CHANGE-REQUESTS.md:4` |
| `AV-2` | `pack-agent-voices` | An erase of a person that takes a pointer row tells its pack (or runs a declared work) so the provider's copy is deleted through the port. | `packs/pack-agent-voices/CORE-CHANGE-REQUESTS.md:6` |
| `AV-3` | `pack-agent-voices` | A body reads the revision and time of the signed act that set a Setting key in force (`agentvoice.rights_confirmed`). | `packs/pack-agent-voices/CORE-CHANGE-REQUESTS.md:7` |
| `AV-4` | `pack-agent-voices` | A body gives back the money hold of an earlier act of its own pack (a make's act id) when that act's request is told not done after its commit. | `packs/pack-agent-voices/CORE-CHANGE-REQUESTS.md:8` |
| `AV-5` | `pack-agent-voices` | A pack's entry that fills its OWN operation, reached from another pack's own act, is shown that pack's rows under a reader rule at the fill's place. | `packs/pack-agent-voices/CORE-CHANGE-REQUESTS.md:9` |
| `APP-N1` | `pack-app-runtime` | Give `app.backend` and `app.state` the same readers as their source artifact. | `packs/pack-app-runtime/CORE-CHANGE-REQUESTS.md:6` |
| `APP-N2` | `pack-app-runtime` | Remove erased source keys from receipts, erase marks and replica delete marks. | `packs/pack-app-runtime/CORE-CHANGE-REQUESTS.md:7` |
| `G16` | `pack-artifacts` | Serve a declared verb at an address to outside callers without a Grant. | `packs/pack-artifacts/CORE-CHANGE-REQUESTS.md:6` |
| `G8` | `pack-artifacts` | Support public and link-holder audiences. | `packs/pack-artifacts/CORE-CHANGE-REQUESTS.md:6` |
| `G108` | `pack-artifacts` | Withhold a row until the bytes it pins arrive. | `packs/pack-artifacts/CORE-CHANGE-REQUESTS.md:7` |
| `ART-N1` | `pack-artifacts` | A body can ask what the Secret scan says of large bytes its act stages or reads: clean, tainted and the mark still live, or tainted and the mark stale. | `packs/pack-artifacts/CORE-CHANGE-REQUESTS.md:10` |
| `ART-N2` | `pack-artifacts` | A body is told whether its act's reader is shown a row's large bytes whole or masked. | `packs/pack-artifacts/CORE-CHANGE-REQUESTS.md:11` |
| `ART-N3` | `pack-artifacts` | `proofs_host::Vault::call_for(who, for_whom: Holder, verb, frame, place)`: one call whose request names who the act is for. | `packs/pack-artifacts/CORE-CHANGE-REQUESTS.md:12` |
| `ART-N4` | `pack-artifacts` | A body's Batch drops the byte uses of the row it rewrites (a Put that replaces a row's blob uses). | `packs/pack-artifacts/CORE-CHANGE-REQUESTS.md:13` |
| `ART-N5` | `pack-artifacts` | A take-back by a body that travels: a body's Delete that travels to the other machines at the exchange, or leave for a body to erase its own row. | `packs/pack-artifacts/CORE-CHANGE-REQUESTS.md:14` |
| `BOOK-N4` | `pack-booking` | A pack's row that holds back the erase of the row it goes with, by a named Setting (a hook before the core's `memory.erase` is not taken). | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:7` |
| `BOOK-N5` | `pack-booking` | A VERB declared to run on its pack's home machine only, refused on another machine by a word of the Gate's before the body runs. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:8` |
| `RECIPIENT-SOURCE` | `pack-booking` | Carry the address source row through every pack in `Recipient` so an erase reaches the draft. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:9` |
| `BOOK-N6` | `pack-booking` | A body whose act waits on a held inner act may keep its own pack's rows of that act's frame, or `CoreCalls::open_ask_binds(&RowKey) -> bool`. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:10` |
| `G24` | `pack-booking` | Admit a press that proves a token. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:12` |
| `G36` | `pack-booking` | Represent the public as an audience. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:13` |
| `G39` | `pack-booking` | Bind the Grant given at publication to one page. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:13` |
| `G58` | `pack-booking` | Record incoming payments and bounded refunds as line entries. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:13` |
| `G107` | `pack-booking` | Keep a declared kind on the home machine. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:14` |
| `G90` | `pack-booking` | Provide a class for opening something to the public. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:14` |
| `BOOK-N1` | `pack-booking` | Provide civil time through the contract. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:15` |
| `MW-1` | `pack-booking` | Support a paid model call. | `packs/pack-booking/CORE-CHANGE-REQUESTS.md:16` |
| `BROWSER-N1` | `pack-browser-automation` | A check-in class a pack declares with its shipped mode row, or a core class for a one-way act at an outside site that asks for a member and a delegate. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:5` |
| `BROWSER-N2` | `pack-browser-automation` | The outcome's entry is handed a failed effect's status and body (`OutsideOutcome::Failed` with the far side's answer, as `Sent` has it). | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:6` |
| `BROWSER-N3` | `pack-browser-automation` | Judge nested reversible verbs under the calling pack's Grant without asking again on vault start. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:7` |
| `BROWSER-N4` | `pack-browser-automation` | `MoneyRead` (or the frame a pay verb's body reads) carries the currency of the payer's line, and the amount the Gate holds in it. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:8` |
| `BROWSER-N5` | `pack-browser-automation` | `CompiledBody::read_look_up` is handed the request the look-up was sent for (its act and number, or the look-up frame), not the answer alone. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:9` |
| `G32` | `pack-browser-automation` | Run a process body as the browser guest with a wire to the driver. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:12` |
| `G5` | `pack-browser-automation` | Support using a secret by typing it. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:13` |
| `G173` | `pack-browser-automation` | Allow the person asked to settle a held act as done. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:14` |
| `G65` | `pack-browser-automation` | Let a body specify the class of a call. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:14` |
| `G4` | `pack-browser-automation` | Claim a run on one machine. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:15` |
| `G9` | `pack-browser-automation` | Support a typed decision for a routine choice. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:15` |
| `G80` | `pack-browser-automation` | Scope Settings to an origin. | `packs/pack-browser-automation/CORE-CHANGE-REQUESTS.md:16` |
| `BUDGET-N1` | `pack-budget-presets` | A reader rule that gives a row of `budget.told` to the payer of the line it names and to an Owner, and to nobody else. | `packs/pack-budget-presets/CORE-CHANGE-REQUESTS.md:5` |
| `BUDGET-N3` | `pack-budget-presets` | The host moment `TurnGenerate` fired before an agent's turn, with the line that turn is paid on. | `packs/pack-budget-presets/CORE-CHANGE-REQUESTS.md:7` |
| `BUDGET-N4` | `pack-budget-presets` | Commit a budget threshold mark with the act that crosses it or expose pending work to the hook. | `packs/pack-budget-presets/CORE-CHANGE-REQUESTS.md:8` |
| `BUDGET-N5` | `pack-budget-presets` | Give `BudgetHit` hooks the line key, place, payer and Settings at the line's place as well as the act's. | `packs/pack-budget-presets/CORE-CHANGE-REQUESTS.md:9` |
| `G108` | `pack-build-cache` | Fetch absent bytes at first use. | `packs/pack-build-cache/CORE-CHANGE-REQUESTS.md:4` |
| `BCACHE-N1` | `pack-build-cache` | A READ's answer can name an id in the caller's receipt (a word and an id the body gives, e.g. `buildcache.hit` and the run). | `packs/pack-build-cache/CORE-CHANGE-REQUESTS.md:7` |
| `BCACHE-N2` | `pack-build-cache` | A body can tell whether Secret marked the large bytes a row uses (or `read_blob` refuses marked bytes with Secret's own word). | `packs/pack-build-cache/CORE-CHANGE-REQUESTS.md:8` |
| `BCACHE-N3` | `pack-build-cache` | The Store reads a per-machine share of the disk for local copies of a pack's large bytes (a key `buildcache.disk.share`, per mille). | `packs/pack-build-cache/CORE-CHANGE-REQUESTS.md:9` |
| `BCACHE-N4` | `pack-build-cache` | Expose the proved run, run tree and fence status in `ActContext`. | `packs/pack-build-cache/CORE-CHANGE-REQUESTS.md:10` |
| `BCACHE-N5` | `pack-build-cache` | A compare rule for a Name key with a declared order. | `packs/pack-build-cache/CORE-CHANGE-REQUESTS.md:11` |
| `BCACHE-N7` | `pack-build-cache` | A call that tells whether the large bytes a shown row names are on this machine, opening none of them. | `packs/pack-build-cache/CORE-CHANGE-REQUESTS.md:14` |
| `BCACHE-N8` | `pack-build-cache` | Invalidate a held inner core verb if a bound row changes before approval. | `packs/pack-build-cache/CORE-CHANGE-REQUESTS.md:15` |
| `CAL-N2` | `pack-calendar` | Allow a single Memory move to touch the same key twice when updating an entity with claims. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:5` |
| `CAL-N1` | `pack-calendar` | Approve imported claims when the pack can show prior admission of their source. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:6` |
| `CAL-N3` | `pack-calendar` | Erase records written from a same-pack entity together with that entity. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:7` |
| `CAL-N4` | `pack-calendar` | Let a record inherit readers from a source row put in the same batch. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:8` |
| `CAL-N5` | `pack-calendar` | Run armed jobs on the home machine regardless of where armed, and support machine-local table rows. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:9` |
| `CAL-N6` | `pack-calendar` | Tell a body whether an account's import admission applies to a claim. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:10` |
| `CAL-N7` | `pack-calendar` | Expose or enforce which recipients a standing Grant covers. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:11` |
| `CAL-N8` | `pack-calendar` | A continuation of a read that the core keys to its query. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:12` |
| `CAL-N9` | `pack-calendar` | The large bytes a row used go when the row is put again without them; or the guide says that a delete and a put of one key in one batch is the way. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:13` |
| `CAL-N10` | `pack-calendar` | Extend an approval to one queued fill bound to the same row and revision. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:14` |
| `CAL-N11` | `pack-calendar` | A port's fill names more than one row: `BoundEnvelope` with further rows, or `ActInput::binds` for `CoreCalls::call_port`. | `packs/pack-calendar/CORE-CHANGE-REQUESTS.md:15` |
| `G189` | `pack-call-volume` | Provide the call volume tally. | `packs/pack-call-volume/CORE-CHANGE-REQUESTS.md:3` |
| `G9` | `pack-call-volume` | Expose `checkin.decide`. | `packs/pack-call-volume/CORE-CHANGE-REQUESTS.md:3` |
| `G207` | `pack-call-volume` | Allow declaring a range for a key. | `packs/pack-call-volume/CORE-CHANGE-REQUESTS.md:4` |
| `VOL-GRANT-COVERS` | `pack-call-volume` | Expose a decodable check for a holder's standing power at a place. | `packs/pack-call-volume/CORE-CHANGE-REQUESTS.md:9` |
| `VOL-ROLE-HOLDERS` | `pack-call-volume` | A read a pack's body can decode: the people who hold the role Admin at a place. | `packs/pack-call-volume/CORE-CHANGE-REQUESTS.md:10` |
| `CHID-N2` | `pack-channel-identity` | A nested `call_verb` of ANOTHER pack's reversible-work verb from a pack's own act goes with no ask, as a fill inside own work does. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:6` |
| `CHID-N3` | `pack-channel-identity` | A firing of an armed job that arms the same job and row again for the very moment it was due at is fired again. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:7` |
| `CHID-N5` | `pack-channel-identity` | A job's own verb can be declared reachable by its firing alone: today `Callers::CoreOnly` on it refuses the job's own firing (`gate.no_such_verb`). | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:9` |
| `CHID-N6` | `pack-channel-identity` | Keep one approval across retries and less restrictive nested acts of the same pack. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:10` |
| `CHID-N7` | `pack-channel-identity` | Expose whether an act runs on the home machine or start work there when a row arrives. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:11` |
| `CHID-N8` | `pack-channel-identity` | A put again of a plain row that names its sources REPLACES the sources it had. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:12` |
| `CHID-N9` | `pack-channel-identity` | Provide typed access to the kind and standing of a visible person. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:13` |
| `G20` | `pack-channel-identity` | Bind a Grant to one address row. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:17` |
| `G18` | `pack-channel-identity` | Place a login in custody through a pack verb and renew it while bound. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:18` |
| `G172` | `pack-channel-identity` | Apply a default send mode from a row about an individual address. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:19` |
| `G105` | `pack-channel-identity` | Support recurring charges. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:20` |
| `G73` | `pack-channel-identity` | Hold the provider's quote on the payer's line. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:20` |
| `G19` | `pack-channel-identity` | Allow provider requests to hosts known only at runtime. | `packs/pack-channel-identity/CORE-CHANGE-REQUESTS.md:21` |
| `CHAN-R2` | `pack-channels` | Apply the core undo-send window to pack sends, preserving the sender, audience and approved revision. | `packs/pack-channels/CORE-CHANGE-REQUESTS.md:6` |
| `CHAN-R4` | `pack-channels` | The audience of a send worked out by Scope from the place's roster, judged before the body's port call, with no list in the input. | `packs/pack-channels/CORE-CHANGE-REQUESTS.md:8` |
| `CHAN-R6` | `pack-channels` | Return status and headers with failures reported by an outside service. | `packs/pack-channels/CORE-CHANGE-REQUESTS.md:10` |
| `CHAN-R7` | `pack-channels` | Notify the pack offering a port when the wire owner's outcome commits. | `packs/pack-channels/CORE-CHANGE-REQUESTS.md:11` |
| `CHAN-R9` | `pack-channels` | Bind a send to both its turn and the thread binding in one envelope. | `packs/pack-channels/CORE-CHANGE-REQUESTS.md:12` |
| `CHAN-R10` | `pack-channels` | The erase of the row a fill is bound to, or of a row the calling act read, takes the answer the Gate keeps of the FILLER's done act under that fill. | `packs/pack-channels/CORE-CHANGE-REQUESTS.md:13` |
| `CE1-N1` | `pack-claim-extraction` | `HookOutcome::Enqueue` from a hook AFTER a read verb (today: only after a write). | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:5` |
| `CE1-N2` | `pack-claim-extraction` | A Memory move that deletes a record of the pack's OWN kind inside its batch (today `gate.not_your_table`). | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:6` |
| `CE2-N1` | `pack-claim-extraction` | Make a record put idempotent by kind, source and text even when an existing record is hidden. | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:7` |
| `CE3-N1` | `pack-claim-extraction` | Invalidate approval if the document of a bound entity changes while the act is held. | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:8` |
| `CE1-N3` | `pack-claim-extraction` | Memory's learning family declared by the core: a claim kind `learning.reliability` a named job writes (with G132). | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:9` |
| `CE4-N1` | `pack-claim-extraction` | A pack that hears a kind of entity hears an edit of that entity's document. | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:10` |
| `G41` | `pack-claim-extraction` | A nested call marked "do not wait": `model.generate`'s `nobody_waits` is read by no code. | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:14` |
| `MW-1` | `pack-claim-extraction` | A paid model call carried inside the act. | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:15` |
| `G109` | `pack-claim-extraction` | The route and the payer of the nested model call. | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:16` |
| `G2` | `pack-claim-extraction` | Hearing by the property "source content", not by kind. | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:17` |
| `G132` | `pack-claim-extraction` | A claim family only a named job writes. | `packs/pack-claim-extraction/CORE-CHANGE-REQUESTS.md:18` |
| `CLIP-N1` | `pack-clipboard` | Let a person's Grant and Settings authorize deletion of their rows by a pack job without an Owner prompt. | `packs/pack-clipboard/CORE-CHANGE-REQUESTS.md:1` |
| `CLIP-N2` | `pack-clipboard` | A delete of a row that expects its version (`memory.delete` taking an expected version, as a batch's `expect` does). | `packs/pack-clipboard/CORE-CHANGE-REQUESTS.md:2` |
| `CLIP-N3` | `pack-clipboard` | An answer that names the word its receipt ends in (`Answer::receipt_word`, one of the pack's declared receipt words). | `packs/pack-clipboard/CORE-CHANGE-REQUESTS.md:3` |
| `CLIP-N4` | `pack-clipboard` | Seal a row to its person and pack jobs operating under that person's Grant. | `packs/pack-clipboard/CORE-CHANGE-REQUESTS.md:4` |
| `CLIP-N5` | `pack-clipboard` | A row's position from the log's order, readable by a body beside `row.stamp.when`. | `packs/pack-clipboard/CORE-CHANGE-REQUESTS.md:5` |
| `CLIP-N6` | `pack-clipboard` | Allow withdrawal of a held inner act or recheck it when the Settings that chose it change. | `packs/pack-clipboard/CORE-CHANGE-REQUESTS.md:6` |
| `CLIP-N7` | `pack-clipboard` | A body reads how a held inner act of its own stands (waits, done, declined), by the `HeldAct` it was answered. | `packs/pack-clipboard/CORE-CHANGE-REQUESTS.md:7` |
| `COACH-ORDERED-NAME` | `pack-coach` | A pack's Setting key of type Name with a declared order whose stricter value wins (`wait` over `local_model` over `overdraw`). | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:4` |
| `COACH-RUNG-ON-RECEIPT` | `pack-coach` | `MadeWith` names the rung's place (local or far) and route beside the model. | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:6` |
| `COACH-GRANTS-OF-AGENT` | `pack-coach` | A read verb that shows an agent the Grants another holder holds, with their terms (`grant.show` shows the caller's own). | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:7` |
| `DREAM-WAKE-CAUSE` | `pack-coach` | No source gives a firing's own occurrence as `WakeArgs::cause`; a fixed cause is answered with the first wake. | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:13` |
| `DREAM-JOB-WAKE-FORM` | `pack-coach` | `JobWake { recipe, wrap_at, planned_share }`: no source gives the firing's moment; an Int key cannot fill a `u32`. | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:14` |
| `G30` | `pack-coach` | A pack that brings its own agent (the bodyless pack's agent, admitted at install). | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:16` |
| `G14` | `pack-coach` | A file of this pack read by another pack's body (the loop reads the recipe). | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:17` |
| `CORE-WRITES-PACK-ROWS` | `pack-coach` | The agent writes an entity of a bodyless pack's kind with its document and sources. | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:18` |
| `G64` | `pack-coach` | A call with no power becomes a proposal a holder applies. | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:19` |
| `G142` | `pack-coach` | A Grant over the class of Settings `engine.controls` that other packs declare. | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:20` |
| `G83` | `pack-coach` | The context names the run and the line that pays for work no person started. | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:21` |
| `G195` | `pack-coach` | The warning of what stops when the pack is switched off. | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:22` |
| `G207` | `pack-coach` | A key with a range (`coach.improve.min_outcomes` at 0 or above; a value below 0 asks for no outcome, as 0 does). | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:23` |
| `G76` | `pack-coach` | "not by the doer nor its lineage" on the crafts' check, judge and admit verbs. | `packs/pack-coach/CORE-CHANGE-REQUESTS.md:24` |
| `CODEH-N1` | `pack-code-history` | `MemoryCalls::read_rows` (or `read_rows_after`) that filters on one named field of an Entity, or an Entity's key under a prefix its pack chooses. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:7` |
| `CODEH-N2` | `pack-code-history` | Remove an erased person's identity from authorship stamps or expose that the actor was erased. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:8` |
| `CODEH-N3` | `pack-code-history` | A receipt of a pack's act can carry ids the pack names (a field of the Receipt the body's answer fills, kept with the receipt's word). | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:12` |
| `CODEH-N7` | `pack-code-history` | A pack rewrites the label and the fields of an Entity of its own kind in a batch (the old fields' history kept as Memory keeps it). | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:16` |
| `CODEH-N8` | `pack-code-history` | The door gives the length in bytes of a document's text at a version without the text (`read_len_at(view, document, version) -> Option<u64>`). | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:17` |
| `CODEH-N9` | `pack-code-history` | A body draws a value no reader can guess (a salt) that its batch keeps in a row it writes. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:18` |
| `G37` | `pack-code-history` | A document with versions, cursors and forks, and a read of many documents each at a named version as one moment. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:22` |
| `G86` | `pack-code-history` | A kind declares its rule of merge: `code.pointer` has one writer, and the write that gives way comes back as a change. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:23` |
| `G20` | `pack-code-history` | A Grant narrowed to a repository (a row) that carries paths. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:24` |
| `G192` | `pack-code-history` | A kind says when its document is indexed again. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:25` |
| `CODEH-N4` | `pack-code-history` | Activate a candidate pack upgrade after tests and any required approval. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:28` |
| `CODEH-N5` | `pack-code-history` | `rows::memory::record_id(kind: &Name, origin: &[u8]) -> RecordId`, the one rule `put_record` uses, as `entity_id` is for an entity. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:29` |
| `CODEH-N6` | `pack-code-history` | Allow a pack to write its own graph-indexed kinds through Memory's moves. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:30` |
| `CODEH-N10` | `pack-code-history` | Allow adding a source to an existing row so lineage and erase include it. | `packs/pack-code-history/CORE-CHANGE-REQUESTS.md:31` |
| `CMODE-NESTED-ANSWER` | `pack-code-mode` | Replay the original inner write answer by outer act and call number after a restart. | `packs/pack-code-mode/CORE-CHANGE-REQUESTS.md:5` |
| `CMODE-CATALOG` | `pack-code-mode` | A body's read of the core's catalogue for the act's caller: `CoreCalls::catalog(view) -> Vec<VerbOnScreen>`. | `packs/pack-code-mode/CORE-CHANGE-REQUESTS.md:6` |
| `CMODE-READ-OR-WRITE` | `pack-code-mode` | Expose whether the verb of a nested call reads or writes. | `packs/pack-code-mode/CORE-CHANGE-REQUESTS.md:7` |
| `CMODE-REFUSED-BY` | `pack-code-mode` | `InnerCall::Refused` saying whose the refusal is: the Gate's (Grant, ask, Setting, frame) or the called body's own typed refusal. | `packs/pack-code-mode/CORE-CHANGE-REQUESTS.md:8` |
| `CMODE-BODY-WROTE` | `pack-code-mode` | Record whether text came from a nested call or fill rather than the proved writer. | `packs/pack-code-mode/CORE-CHANGE-REQUESTS.md:9` |
| `CMODE-FENCE-LANGUAGE` | `pack-code-mode` | Bind a runner fence to the interpreter language and refuse a mismatch. | `packs/pack-code-mode/CORE-CHANGE-REQUESTS.md:10` |
| `FV-N1` | `pack-code-verification` | An `Undo::ByVerb` naming a verb under a pack NOT in the build waits for that pack, instead of refusing the build. | `packs/pack-code-verification/CORE-CHANGE-REQUESTS.md:3` |
| `G1` | `pack-code-verification` | Allow several fillers for a port. | `packs/pack-code-verification/CORE-CHANGE-REQUESTS.md:5` |
| `G110` | `pack-code-verification` | Allow asks only a human can answer. | `packs/pack-code-verification/CORE-CHANGE-REQUESTS.md:5` |
| `G14` | `pack-code-verification` | Let one pack read another's file. | `packs/pack-code-verification/CORE-CHANGE-REQUESTS.md:5` |
| `G23` | `pack-code-verification` | Run a guest beside a checker in a pinned image. | `packs/pack-code-verification/CORE-CHANGE-REQUESTS.md:5` |
| `G3` | `pack-code-verification` | Supply large bytes by digest. | `packs/pack-code-verification/CORE-CHANGE-REQUESTS.md:5` |
| `G4` | `pack-code-verification` | Support work with a try of the pack's own. | `packs/pack-code-verification/CORE-CHANGE-REQUESTS.md:5` |
| `G80` | `pack-code-verification` | Scope Settings to a row. | `packs/pack-code-verification/CORE-CHANGE-REQUESTS.md:5` |
| `NEW` | `pack-code-verification` | Reserve a command exit status for no verdict. | `packs/pack-code-verification/CORE-CHANGE-REQUESTS.md:5` |
| `CWS-N1` | `pack-code-workspace` | A job that fires when a machine starts (`When::MachineStart`, or a first-tick firing per machine with no cadence). | `packs/pack-code-workspace/CORE-CHANGE-REQUESTS.md:6` |
| `CWS-N2` | `pack-code-workspace` | The caller's try in `ActContext` (its task and try, proved), or a door that answers "the caller holds this try". | `packs/pack-code-workspace/CORE-CHANGE-REQUESTS.md:7` |
| `CWS-N3` | `pack-code-workspace` | Preserve an inner call's answer across outer batch failure or support caller-keyed changes with readable state. | `packs/pack-code-workspace/CORE-CHANGE-REQUESTS.md:8` |
| `C-3` | `pack-commitments` | The hearing of a pack that was told nothing ticks without `store.feed_gap` after an Owner's erase with a close and an open, and after quiet weeks. | `packs/pack-commitments/CORE-CHANGE-REQUESTS.md:5` |
| `C-4` | `pack-commitments` | Specify that `Row::stamp.who` identifies the proved writer even on replicated rows. | `packs/pack-commitments/CORE-CHANGE-REQUESTS.md:6` |
| `C-6` | `pack-commitments` | `put_table_row` (or one move like it) that names as a source a row put in the SAME batch, so that the derived row goes with it in an erase. | `packs/pack-commitments/CORE-CHANGE-REQUESTS.md:7` |
| `C-7` | `pack-commitments` | A move of `MemoryCalls` that supersedes a claim the pack stated. | `packs/pack-commitments/CORE-CHANGE-REQUESTS.md:8` |
| `CORE-WRITES-PACK-ROWS` | `pack-companion-care` | The Dreamer writes an entity of a bodyless pack's kind with its document, fields and sources in one batch. | `packs/pack-companion-care/CORE-CHANGE-REQUESTS.md:4` |
| `G82` | `pack-companion-care` | A power over rows about the caller: only the person gives the power to read their profile; the person's own key set by that person. | `packs/pack-companion-care/CORE-CHANGE-REQUESTS.md:5` |
| `COMP-CC2` | `pack-compliance` | A row a test can read for each hook that RAN before an act and went on, also for an act that is held. | `packs/pack-compliance/CORE-CHANGE-REQUESTS.md:8` |
| `COMP-CC3` | `pack-compliance` | Let a pack reserve removal of a table kind's rows to its own verbs. | `packs/pack-compliance/CORE-CHANGE-REQUESTS.md:9` |
| `COMP-CC4` | `pack-compliance` | A body is told that the proved actor of its act is an Owner (a field of `ActContext`, or a call of `CoreCalls`). | `packs/pack-compliance/CORE-CHANGE-REQUESTS.md:10` |
| `COMP-CC5` | `pack-compliance` | A hook that may stop an act is run for that act without its pack's own Grant holding the act's power: a blocking hook READS a send, it does not send. | `packs/pack-compliance/CORE-CHANGE-REQUESTS.md:11` |
| `BOARD-N1` | `pack-context-board` | A count of a text's tokens that a body can ask for (the old engine counted with an outside tokenizer, `o200k_base`). | `packs/pack-context-board/CORE-CHANGE-REQUESTS.md:4` |
| `BOARD-N2` | `pack-context-board` | A pack that folds may put again, or delete, a row with a reader rule that its act is not shown, when the row is of the called pack's own kind. | `packs/pack-context-board/CORE-CHANGE-REQUESTS.md:5` |
| `BOARD-N3` | `pack-context-board` | Keep erased person IDs out of the keys stored in Memory's erase marks. | `packs/pack-context-board/CORE-CHANGE-REQUESTS.md:6` |
| `BOARD-N4` | `pack-context-board` | A delete of a table row that was put with sources takes Memory's lineage row of it in the same commit (or a move of Memory's a body can call for it). | `packs/pack-context-board/CORE-CHANGE-REQUESTS.md:7` |
| `ARM-LAPSE-KEY` | `pack-context-folding` | A body's arming of a per-arming job declared `lapse_after(LapseAfter::Setting(key))` hands Schedule the act's values in force. | `packs/pack-context-folding/CORE-CHANGE-REQUESTS.md:6` |
| `FOLD-WORK-CANCELLED` | `pack-context-folding` | Allow re-enqueue of cancelled work after Grant restoration or expose its terminal state. | `packs/pack-context-folding/CORE-CHANGE-REQUESTS.md:9` |
| `FOLD-ONE-ASK` | `pack-context-folding` | Ask once for a pack's work and the inner paid call it waits on. | `packs/pack-context-folding/CORE-CHANGE-REQUESTS.md:10` |
| `FOLD-LAND-RUN-AFTER-HOLD` | `pack-context-folding` | `run_of_act()` names the work's run also for an act of the pack that its work's try called and that was held or waited and runs later. | `packs/pack-context-folding/CORE-CHANGE-REQUESTS.md:12` |
| `CF-READER-FLOOR` | `pack-context-folding` | A base-host way to make a reader whose sight floor is below RESTRICTED (every Grant, room and thread sight is RESTRICTED today). | `packs/pack-context-folding/CORE-CHANGE-REQUESTS.md:15` |
| `CORR-SETTLED-ASK` | `pack-correction-record` | `core_pack_api` gives a pack the readable form of a settled ask, or a read that answers it; and the act's view gives the body the ask's row. | `packs/pack-correction-record/CORE-CHANGE-REQUESTS.md:5` |
| `CORR-OFF-RECORD` | `pack-correction-record` | Tell a body when talk is off the record or guarantee that its rows will not persist. | `packs/pack-correction-record/CORE-CHANGE-REQUESTS.md:6` |
| `CORR-WITHHELD` | `pack-correction-record` | A read through the act's view tells the body how many rows (and sources) the view withheld from it, by reason, without the rows. | `packs/pack-correction-record/CORE-CHANGE-REQUESTS.md:7` |
| `G28` | `pack-correction-record` | Measure recorded edits at an earlier version. | `packs/pack-correction-record/CORE-CHANGE-REQUESTS.md:9` |
| `CORR-MADE-WITH` | `pack-correction-record` | Expose the `MadeWith` receipt for the act that wrote a specific version of a visible row. | `packs/pack-correction-record/CORE-CHANGE-REQUESTS.md:10` |
| `CRM-N2` | `pack-crm` | Allow a job to label and settle claims derived from vault rows under standing Owner authority. | `packs/pack-crm/CORE-CHANGE-REQUESTS.md:6` |
| `CRM-N3` | `pack-crm` | The pack that asked for another pack's send is told that send's outcome (or the sending pack's row of an outgoing message is a kind a hearer is told). | `packs/pack-crm/CORE-CHANGE-REQUESTS.md:7` |
| `CRM-N6` | `pack-crm` | Fire row jobs under the arming person's current Grant or expose a check of that person's power. | `packs/pack-crm/CORE-CHANGE-REQUESTS.md:10` |
| `G12` | `pack-crm` | Use the launcher's current Grant and line for a later send. | `packs/pack-crm/CORE-CHANGE-REQUESTS.md:13` |
| `G24` | `pack-crm` | Support a signed-link action by an outsider using a vault signing and verification key. | `packs/pack-crm/CORE-CHANGE-REQUESTS.md:14` |
| `G9` | `pack-crm` | Judge reply codes and copy through a typed question. | `packs/pack-crm/CORE-CHANGE-REQUESTS.md:15` |
| `G80` | `pack-crm` | Scope a Setting to a campaign. | `packs/pack-crm/CORE-CHANGE-REQUESTS.md:16` |
| `G93` | `pack-crm` | Install the shipped consultancy ladder as rows. | `packs/pack-crm/CORE-CHANGE-REQUESTS.md:16` |
| `DELIV-N3` | `pack-delivery-policy` | Return the UTC offset in minutes for an IANA zone at a given moment. | `packs/pack-delivery-policy/CORE-CHANGE-REQUESTS.md:6` |
| `DELIV-N5` | `pack-delivery-policy` | Ask the pack to validate a Setting value and return its refusal at write time. | `packs/pack-delivery-policy/CORE-CHANGE-REQUESTS.md:7` |
| `DELIV-N6` | `pack-delivery-policy` | The Gate keeps, on an act, the hooks it asked and what each answered, readable by a test through the receipt or the measurement row. | `packs/pack-delivery-policy/CORE-CHANGE-REQUESTS.md:9` |
| `CORE-WRITES-PACK-ROWS` | `pack-discovery` | A core verb that writes a Claim of a bodyless pack's kind with its sources, for a person or an agent; `discovery.call` human-only. | `packs/pack-discovery/CORE-CHANGE-REQUESTS.md:5` |
| `G14` | `pack-discovery` | A pack's declared file read by the pack that owns its kind: a skill by `skills`, the agent definition by `agent-definitions`. | `packs/pack-discovery/CORE-CHANGE-REQUESTS.md:6` |
| `G30` | `pack-discovery` | A pack brings its agent: the definition and the role asked for it, one ask at install. | `packs/pack-discovery/CORE-CHANGE-REQUESTS.md:7` |
| `G93` | `pack-discovery` | Install a shipped file as rows. | `packs/pack-discovery/CORE-CHANGE-REQUESTS.md:9` |
| `DOCED-FORK-TEXT` | `pack-document-editing` | Support editing a newly opened fork in the same batch beyond the `fork_at_and_edit` door. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:6` |
| `DOCED-CURSOR` | `pack-document-editing` | Locate a deleted character's cursor among the characters that remain. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:7` |
| `DOCED-IMPORT-BATCH` | `pack-document-editing` | Let later imports see earlier imports and edits in one batch, yielding one final version and index update. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:8` |
| `DOCED-LANDED` | `pack-document-editing` | `MemoryCalls::edit` answers, beside the line's version, where each change's text stands. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:9` |
| `DOCED-UNDO-BY-CASE` | `pack-document-editing` | Choose a verb's undo operation according to the actual result of the call. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:10` |
| `DOCED-ASK-LINE` | `pack-document-editing` | Show a pack-defined description or rendered arguments before a held act is approved. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:11` |
| `DOCED-WRITER` | `pack-document-editing` | For a version of a line, the writer of each operation and the rows it names as sources, given only where the reader is shown them. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:12` |
| `DOCED-VERSION-OF-LINE` | `pack-document-editing` | `MemoryCalls::read_at(view, document, Some(at))` refuses (`None`) a version that names an operation not of `document`'s line. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:13` |
| `DOCED-OPENER-LINEAGE` | `pack-document-editing` | Expose whether the actor answering a hold or issuing a verdict was in a given holder's run tree. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:14` |
| `DOCED-OWN-REOPEN` | `pack-document-editing` | A power the Gate scopes to a row's opener (`documents.reopen` of a fork its caller withdrew), given by the Member preset. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:15` |
| `DOCED-HISTORY-FLOOR` | `pack-document-editing` | Expose whether a version is above the line's history floor or refuse reads below it. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:16` |
| `DOC-POLICY` | `pack-document-editing` | Resolve the document policy for callers lacking power over the head rather than always refusing them. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:23` |
| `DOCED-OP-SOURCES` | `pack-document-editing` | Expose the source rows of the operations that wrote selected characters in a document. | `packs/pack-document-editing/CORE-CHANGE-REQUESTS.md:25` |
| `SEAL-N1` | `pack-document-seal` | A body reads the public key (or certificate) of a signing key Secret keeps, by the key's handle, with no use of the key. | `packs/pack-document-seal/CORE-CHANGE-REQUESTS.md:3` |
| `DREAM-MODEL-FROM-KEY` | `pack-dreamer` | Bind an agent's model to the model selected by its pack's Setting. | `packs/pack-dreamer/CORE-CHANGE-REQUESTS.md:5` |
| `DREAM-ACROSS-WORLDS` | `pack-dreamer` | A row derived from sources of two worlds is read by a reader who is shown every one of them. | `packs/pack-dreamer/CORE-CHANGE-REQUESTS.md:6` |
| `CORE-WRITES-PACK-ROWS` | `pack-dreamer` | Allow core writes of declared pack rows for findings and agent wiring. | `packs/pack-dreamer/CORE-CHANGE-REQUESTS.md:8` |
| `ROOM-N1` | `pack-dreamer` | Bind the derived rows to their sources for erase. | `packs/pack-dreamer/CORE-CHANGE-REQUESTS.md:8` |
| `DREAM-WAKE-CAUSE` | `pack-dreamer` | A source of a declared call that gives the firing's own occurrence as a row `dispatch.wake` takes as its `Cause`. | `packs/pack-dreamer/CORE-CHANGE-REQUESTS.md:10` |
| `DREAM-JOB-WAKE-FORM` | `pack-dreamer` | Supply a pinned file key, a firing-relative deadline and an integer share to `JobWake`. | `packs/pack-dreamer/CORE-CHANGE-REQUESTS.md:11` |
| `G16` | `pack-e-sign` | A caller from outside who proves a link and writes; the core's stamp names the link's recipient. | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:9` |
| `G8` | `pack-e-sign` | The audience "whoever holds this link" for a read. | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:10` |
| `G12` | `pack-e-sign` | A later step judged under the yes of the one who placed it. | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:11` |
| `G110` | `pack-e-sign` | An ask only a human may answer, and the act told that a human answered it. | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:12` |
| `G212` | `pack-e-sign` | A pack's verb naming a guarded effect of the core (`esign.binds_principal`), the Owner's row narrowed by a class. | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:13` |
| `ESIGN-RECORD-FROM-OWN-ROW` | `pack-e-sign` | `MemoryCalls::put_record` taking as a source a row of the calling pack's own plain table, also one put in the same batch. | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:17` |
| `ESIGN-ROUTE-ASK` | `pack-e-sign` | A call that tells a body whether a named pack fills an operation of a port here (`CoreCalls`, a value, no refusal). | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:18` |
| `ESIGN-CIVIL-DATE` | `pack-e-sign` | The civil date of a moment handed to a pack through `core-pack-api` (the core's own calendar). | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:19` |
| `ESIGN-DELETED-RECORD-WORD` | `pack-e-sign` | `MemoryCalls`: a call that tells a body a record at a key was DELETED, apart from "not shown to this act" and "never held here". | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:23` |
| `HOME-MACHINE-CLAIM` | `pack-e-sign` | Have one machine decide competing branches of a request. | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:25` |
| `CAL-N5` | `pack-e-sign` | Resolve where an armed expiry fires. | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:26` |
| `G32` | `pack-e-sign` | Run the organ that seals a PDF. | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:27` |
| `G72` | `pack-e-sign` | Support organ-based PDF sealing. | `packs/pack-e-sign/CORE-CHANGE-REQUESTS.md:27` |
| `G68` | `pack-egress-policy` | Let a hook ask and access `CoreCalls`. | `packs/pack-egress-policy/CORE-CHANGE-REQUESTS.md:3` |
| `G33` | `pack-egress-policy` | Select hooks by class and supply the content that would be shown. | `packs/pack-egress-policy/CORE-CHANGE-REQUESTS.md:4` |
| `G177` | `pack-egress-policy` | Allow a stop or hold to enqueue work. | `packs/pack-egress-policy/CORE-CHANGE-REQUESTS.md:5` |
| `G9` | `pack-egress-policy` | Support `checkin.decide`. | `packs/pack-egress-policy/CORE-CHANGE-REQUESTS.md:5` |
| `G95` | `pack-egress-policy` | Accept `SubjectAndOwner` for a plain table. | `packs/pack-egress-policy/CORE-CHANGE-REQUESTS.md:5` |
| `G168` | `pack-egress-policy` | Let a hook select who is asked first. | `packs/pack-egress-policy/CORE-CHANGE-REQUESTS.md:6` |
| `G84` | `pack-egress-policy` | Send a notice that requires no answer. | `packs/pack-egress-policy/CORE-CHANGE-REQUESTS.md:7` |
| `EGRESS-CR-4` | `pack-egress-policy` | A reader rule for a pack's plain table: the Owner and the holders of a named read power, the row still taken by the erase of the source it names. | `packs/pack-egress-policy/CORE-CHANGE-REQUESTS.md:12` |
| `ENTRES-N2` | `pack-entity-resolution` | A body reads the stored vector of a row its view gives, or the core's search scores named candidates against a given row's vector. | `packs/pack-entity-resolution/CORE-CHANGE-REQUESTS.md:4` |
| `ENTRES-CADENCE` | `pack-entity-resolution` | A daily cadence "at night": the zone rules of the base host know no zone a pack can name, or the vault's own zone is given to a key's default. | `packs/pack-entity-resolution/CORE-CHANGE-REQUESTS.md:5` |
| `ENTRES-N3` | `pack-entity-resolution` | Allow a move to cite source rows its own batch puts. | `packs/pack-entity-resolution/CORE-CHANGE-REQUESTS.md:6` |
| `ENTRES-N4` | `pack-entity-resolution` | Refuse an agent's `UserStated` label when writing an entity. | `packs/pack-entity-resolution/CORE-CHANGE-REQUESTS.md:7` |
| `ENTRES-N5` | `pack-entity-resolution` | `MemoryCalls::restore(view, cx, key)` of an archived row of the pack's own kind, or a put at an archived entity's key that restores it. | `packs/pack-entity-resolution/CORE-CHANGE-REQUESTS.md:8` |
| `ENTRES-N6` | `pack-entity-resolution` | Refuse or reopen an erased entity origin rather than returning an invisible entity ID. | `packs/pack-entity-resolution/CORE-CHANGE-REQUESTS.md:9` |
| `ENTRES-N7` | `pack-entity-resolution` | Permit reuse of an erased table key with live sources or return a distinct key-closed refusal. | `packs/pack-entity-resolution/CORE-CHANGE-REQUESTS.md:10` |
| `G11` | `pack-entity-resolution` | Search by exact field value including archived rows and the sounds-like field. | `packs/pack-entity-resolution/CORE-CHANGE-REQUESTS.md:12` |
| `G9` | `pack-entity-resolution` | Expose `checkin.decide`. | `packs/pack-entity-resolution/CORE-CHANGE-REQUESTS.md:12` |
| `EXP-N1` | `pack-experiment-loop` | A body reads a row that an inner act or a fill of ITS OWN act just committed (its view is the snapshot of the act's start). | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:7` |
| `EXP-N2` | `pack-experiment-loop` | A body is told whether an act it left held still waits, was refused, or ended on a changed row. | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:8` |
| `EXP-N3` | `pack-experiment-loop` | An agent's write under a Grant by name opens an ask the Owner is shown (or says whom it asks). | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:9` |
| `EXP-N5` | `pack-experiment-loop` | A fill names SEVERAL rows of the calling pack, each frozen at the ask (`BoundEnvelope::of_row` carries one). | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:10` |
| `G76` | `pack-experiment-loop` | Exclude a candidate's writer and their full lineage from exposure and confirmation, including cases beyond proved writer runs. | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:15` |
| `G149` | `pack-experiment-loop` | A revision of the goal record that a pack can pin and hear. | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:17` |
| `G10` | `pack-experiment-loop` | The pack's own one-way act asks a person each time until a mode row exists. | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:18` |
| `MW-1` | `pack-experiment-loop` | A paid request answered inside the act. | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:19` |
| `G56` | `pack-experiment-loop` | Child lines with caps of their own. | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:20` |
| `G9` | `pack-experiment-loop` | A typed decision a pack can call (`checkin.decide`). | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:21` |
| `G2` | `pack-experiment-loop` | The body is called with what it heard. | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:22` |
| `G188` | `pack-experiment-loop` | A mark written once before a nested call. | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:23` |
| `EXPLOOP-ROUTE-G6` | `pack-experiment-loop` | The Gate binds and checks the route a call that leaves would take (`Route::check_all` at the model verb). | `packs/pack-experiment-loop/CORE-CHANGE-REQUESTS.md:24` |
| `GITB-N1` | `pack-git-bridge` | Let a body declare a guarded effect for one call, judged before applying the batch. | `packs/pack-git-bridge/CORE-CHANGE-REQUESTS.md:3` |
| `GITB-N2` | `pack-git-bridge` | `ActContext` (or `CoreCalls`) names the machine the act runs on. | `packs/pack-git-bridge/CORE-CHANGE-REQUESTS.md:4` |
| `CODEH-N9` | `pack-git-bridge` | Salt fingerprints per vault to protect ref names that survive in marks and receipts. | `packs/pack-git-bridge/CORE-CHANGE-REQUESTS.md:7` |
| `G3` | `pack-git-bridge` | Carry git objects into the vault so ref rows and a second machine follow the worktree branch. | `packs/pack-git-bridge/CORE-CHANGE-REQUESTS.md:18` |
| `G17` | `pack-google-workspace` | Use the filler's request table and match a suffix within a path segment. | `packs/pack-google-workspace/CORE-CHANGE-REQUESTS.md:14` |
| `G8` | `pack-google-workspace` | Model an external file as an outside party with a data ceiling. | `packs/pack-google-workspace/CORE-CHANGE-REQUESTS.md:30` |
| `GPU-N1` | `pack-gpu-jobs` | Judge a nested launch from the pack's own job as its own work without a second prompt. | `packs/pack-gpu-jobs/CORE-CHANGE-REQUESTS.md:8` |
| `GPU-N3` | `pack-gpu-jobs` | `BoundEnvelope` naming more than one row (the core's own open line CHAN-R9), each at the version read, for a port call inside the vault. | `packs/pack-gpu-jobs/CORE-CHANGE-REQUESTS.md:11` |
| `GPU-N4` | `pack-gpu-jobs` | Let a pack check if an earlier fill bound to a given operation and row still awaits approval. | `packs/pack-gpu-jobs/CORE-CHANGE-REQUESTS.md:12` |
| `GPU-N5` | `pack-gpu-jobs` | Return the original request or start time alongside a kept fill's answer. | `packs/pack-gpu-jobs/CORE-CHANGE-REQUESTS.md:13` |
| `SLATE-CR-4` | `pack-grant-slate` | The act's context says whether the proved actor is an agent of the vault and not a human (a `Holder` of kind person is both today). | `packs/pack-grant-slate/CORE-CHANGE-REQUESTS.md:11` |
| `SLATE-CR-5` | `pack-grant-slate` | A body's read "is this id an agent that the act's view gives" (the contract shows a body no row of a person). | `packs/pack-grant-slate/CORE-CHANGE-REQUESTS.md:12` |
| `SLATE-CR-6` | `pack-grant-slate` | `MemoryCalls::entity_id(kind, origin) -> EntityId` on the contract (today a body learns an entity's id only from the answer of a put). | `packs/pack-grant-slate/CORE-CHANGE-REQUESTS.md:13` |
| `SLATE-CR-8` | `pack-grant-slate` | A kind of Memory's may name a power its readers must hold beside Memory's read, or a band that only the Owner and holders of that power read. | `packs/pack-grant-slate/CORE-CHANGE-REQUESTS.md:15` |
| `HUB-N1` | `pack-hubs` | Expose the names of matching write-time secret patterns without values or offsets. | `packs/pack-hubs/CORE-CHANGE-REQUESTS.md:5` |
| `HUB-N2` | `pack-hubs` | Enforce a pack-specified byte limit while the broker reads a reply. | `packs/pack-hubs/CORE-CHANGE-REQUESTS.md:6` |
| `HUB-N3` | `pack-hubs` | Let a vault job arm per-row work in narrower places so a held transport does not delay unrelated refs. | `packs/pack-hubs/CORE-CHANGE-REQUESTS.md:7` |
| `G19` | `pack-hubs` | A request whose host comes from a row. | `packs/pack-hubs/CORE-CHANGE-REQUESTS.md:10` |
| `G35` | `pack-hubs` | A route of the caller's place is judged before a request leaves. | `packs/pack-hubs/CORE-CHANGE-REQUESTS.md:11` |
| `G193` | `pack-hubs` | A cadence key that is not set arms nothing. | `packs/pack-hubs/CORE-CHANGE-REQUESTS.md:12` |
| `G85` | `pack-hubs` | `erased with` the last row that names a hash. | `packs/pack-hubs/CORE-CHANGE-REQUESTS.md:13` |
| `G70` | `pack-hubs` | The catalogue's install takes staged bytes of a pack. | `packs/pack-hubs/CORE-CHANGE-REQUESTS.md:14` |
| `NEW` | `pack-hubs` | A git read with no process, a bounded reader of a local folder. | `packs/pack-hubs/CORE-CHANGE-REQUESTS.md:15` |
| `SKILL-L5` | `pack-hubs` | A row kept at a wider place is shown to a call at a narrower one. | `packs/pack-hubs/CORE-CHANGE-REQUESTS.md:16` |
| `LANE-N1` | `pack-lane-economy` | Tell a before-hook which pack and verb initiated a nested call. | `packs/pack-lane-economy/CORE-CHANGE-REQUESTS.md:5` |
| `LANE-N3` | `pack-lane-economy` | Let `proofs-host` start a child project under a lane. | `packs/pack-lane-economy/CORE-CHANGE-REQUESTS.md:7` |
| `LANE-N5` | `pack-lane-economy` | Let `proofs-host` start a project with a specified lead and a signed birth. | `packs/pack-lane-economy/CORE-CHANGE-REQUESTS.md:9` |
| `LANE-N6` | `pack-lane-economy` | A value a body hands the core to keep until a moment and read back only after it, kept out of the whole-vault export until then. | `packs/pack-lane-economy/CORE-CHANGE-REQUESTS.md:10` |
| `LANE-N8` | `pack-lane-economy` | Notify a pack of person erasure or scrub actor IDs from rows keyed by other subjects. | `packs/pack-lane-economy/CORE-CHANGE-REQUESTS.md:11` |
| `LANE-N9` | `pack-lane-economy` | Allow entity lineage or `bind_goes_with` to cite rows written in the same batch. | `packs/pack-lane-economy/CORE-CHANGE-REQUESTS.md:12` |
| `G57` | `pack-lane-economy` | A hold in seconds on a line of the core, taken by this pack's verb and settled on the end of the order it placed. | `packs/pack-lane-economy/CORE-CHANGE-REQUESTS.md:15` |
| `G56` | `pack-lane-economy` | Parts of one line: the pools of a period with their order of drawing. | `packs/pack-lane-economy/CORE-CHANGE-REQUESTS.md:16` |
| `G76` | `pack-lane-economy` | "not by" five actors, checked on the actor and not on the credential. | `packs/pack-lane-economy/CORE-CHANGE-REQUESTS.md:17` |
| `G193` | `pack-lane-economy` | A key that is not set until set. | `packs/pack-lane-economy/CORE-CHANGE-REQUESTS.md:18` |
| `LENS-N1` | `pack-lens` | Support a read-only inner call judged under the original caller's powers. | `packs/pack-lens/CORE-CHANGE-REQUESTS.md:5` |
| `LENS-N2` | `pack-lens` | The input and output forms of the core's Memory reads as values of `core_pack_api::rows::memory`. | `packs/pack-lens/CORE-CHANGE-REQUESTS.md:6` |
| `LENS-N3` | `pack-lens` | A way for a pack's body to be told that a pack's rows went (a heard kind for a removed pack, or `erased_with` across packs by a declared slot). | `packs/pack-lens/CORE-CHANGE-REQUESTS.md:7` |
| `LENS-N4` | `pack-lens` | Memory's moves for a document of the form `Tree` (`put_entity` and `read_document` refuse every form but `Text`). | `packs/pack-lens/CORE-CHANGE-REQUESTS.md:8` |
| `LENS-N5` | `pack-lens` | Allow a pack to read an archived row of its kind and its document by key under the view's rules. | `packs/pack-lens/CORE-CHANGE-REQUESTS.md:9` |
| `LENS-N6` | `pack-lens` | `ActContext` says whether the proved person is a human or an agent (the core's own bodies read it from People). | `packs/pack-lens/CORE-CHANGE-REQUESTS.md:10` |
| `LENS-N7` | `pack-lens` | A pack's body can ask whether an act with a given id was applied, by which verb and for whom. | `packs/pack-lens/CORE-CHANGE-REQUESTS.md:11` |
| `LENS-N8` | `pack-lens` | A position in an entity's document that survives edits elsewhere (a cursor, or the document's revision) readable by a pack. | `packs/pack-lens/CORE-CHANGE-REQUESTS.md:12` |
| `LADOPT-N1` | `pack-lens-adoption` | Notify a pack of installs and upgrades without requiring it to hold install power. | `packs/pack-lens-adoption/CORE-CHANGE-REQUESTS.md:5` |
| `LADOPT-N2` | `pack-lens-adoption` | `pack.remove` takes the rows of the removed pack's own tables and the Memory rows of its kinds (or a kind declares `removed_with_install`). | `packs/pack-lens-adoption/CORE-CHANGE-REQUESTS.md:7` |
| `LADOPT-N3` | `pack-lens-adoption` | A form in `core-pack-api` for what `pack.list_catalogue` answers of ONE named pack, or a call `CoreCalls` gives a body for it. | `packs/pack-lens-adoption/CORE-CHANGE-REQUESTS.md:8` |
| `LOOKUP-BODY` | `pack-linear` | `LookUpFrame` with a body (and the method of the send): Linear's look-up of an issue is a GraphQL query, a `POST /graphql` with a JSON body. | `packs/pack-linear/CORE-CHANGE-REQUESTS.md:5` |
| `ISSUE-KEY-RELEASE` | `pack-linear` | Free unique keys on writer release or source erase, including for readers unable to see the old source. | `packs/pack-linear/CORE-CHANGE-REQUESTS.md:6` |
| `HOME-MACHINE-CLAIM` | `pack-linear` | A verb (or a claim of a unique key) decided on the vault's home machine only: refused, or carried there, when called on a joined copy. | `packs/pack-linear/CORE-CHANGE-REQUESTS.md:7` |
| `SETTING-CHANGE-AT` | `pack-linear` | A Setting's change that calls an entry of the declaring pack (or clears a named row of its own) in the commit of the change. | `packs/pack-linear/CORE-CHANGE-REQUESTS.md:8` |
| `HEAR-WORK-AT-ROW-PLACE` | `pack-linear` | A work a hearing entry enqueues runs at the heard row's place (or `EnqueueWork` names a place inside the act's reach). | `packs/pack-linear/CORE-CHANGE-REQUESTS.md:9` |
| `G27` | `pack-linear` | Distinguish reads from writes on one path by the request body. | `packs/pack-linear/CORE-CHANGE-REQUESTS.md:11` |
| `G5` | `pack-linear` | Check webhook signatures at the host entry point. | `packs/pack-linear/CORE-CHANGE-REQUESTS.md:12` |
| `G82` | `pack-linear` | Bind powers to rows so only a task's Owner can edit its mapping. | `packs/pack-linear/CORE-CHANGE-REQUESTS.md:13` |
| `CHAN-R6` | `pack-linear` | Include the response's `Retry-After` at the outcome entry. | `packs/pack-linear/CORE-CHANGE-REQUESTS.md:15` |
| `SHARE-REFUSAL-BODY` | `pack-linear` | Expose the response body for a 429 at the outcome entry. | `packs/pack-linear/CORE-CHANGE-REQUESTS.md:15` |
| `LI-N1` | `pack-linkedin` | `Declaration::values` may name a key of ANOTHER pack, and a place, with the core meeting the brought rows with the key's own rule. | `packs/pack-linkedin/CORE-CHANGE-REQUESTS.md:5` |
| `G74` | `pack-linkedin` | Let a filler call another pack's declared verbs under the initial caller's limits. | `packs/pack-linkedin/CORE-CHANGE-REQUESTS.md:8` |
| `G174` | `pack-linkedin` | Extend approval to the nested press for the same effect and audience. | `packs/pack-linkedin/CORE-CHANGE-REQUESTS.md:12` |
| `G5` | `pack-linkedin` | Support session use in the outside request table. | `packs/pack-linkedin/CORE-CHANGE-REQUESTS.md:15` |
| `G95` | `pack-linkedin` | Apply `SubjectAndOwner` to a plain table. | `packs/pack-linkedin/CORE-CHANGE-REQUESTS.md:16` |
| `G80` | `pack-linkedin` | Allow Settings at a single identity row. | `packs/pack-linkedin/CORE-CHANGE-REQUESTS.md:20` |
| `LOCAL-ORGAN-PIN` | `pack-local-inference` | `core_pack_api` names `OrganRecipe` and `OrganBuild`, so a pack's declaration pins `BodyForm::Organ { build: recipe.hash() }` by the contract. | `packs/pack-local-inference/CORE-CHANGE-REQUESTS.md:5` |
| `G32` | `pack-local-inference` | Join the organ host to the Gate so the base host can call organ bodies. | `packs/pack-local-inference/CORE-CHANGE-REQUESTS.md:9` |
| `G67` | `pack-local-inference` | Let an organ declare required devices and files by hash. | `packs/pack-local-inference/CORE-CHANGE-REQUESTS.md:10` |
| `G26` | `pack-local-inference` | Fetch large model weights without a secret or the base host's small response limit. | `packs/pack-local-inference/CORE-CHANGE-REQUESTS.md:11` |
| `G3` | `pack-local-inference` | Hand a body the bytes of a locally trained model by hash. | `packs/pack-local-inference/CORE-CHANGE-REQUESTS.md:12` |
| `NEW` | `pack-local-inference` | Ensure erasure reaches parked session state derived from private text. | `packs/pack-local-inference/CORE-CHANGE-REQUESTS.md:13` |
| `MAIL-SOURCE-OFF` | `pack-mail` | Remove one source from a record and its derivatives when another source gave the same words. | `packs/pack-mail/CORE-CHANGE-REQUESTS.md:2` |
| `MAIL-DELETE-STEPS` | `pack-mail` | The commit check of a batch that takes a delete of Memory's asks ONCE per delete whether the batch holds it whole. | `packs/pack-mail/CORE-CHANGE-REQUESTS.md:3` |
| `MAKER-N1` | `pack-maker-feedback` | Withdraw a pending ask when the row the call bound is erased. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:5` |
| `MAKER-N3` | `pack-maker-feedback` | The receipt of a send that reads recipients says whom the Gate resolved each address to, readable by a test and by the Owner. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:7` |
| `MAKER-N4` | `pack-maker-feedback` | `OutsideOutcome::Failed` tells the far side's status when the far side answered (or: the Gate ends a 408 and a 409 "not confirmed", as it ends a 5xx). | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:8` |
| `MAKER-N5` | `pack-maker-feedback` | A record kind of Memory's whose rows are shown only to holders of a power the declaring pack names. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:9` |
| `MAKER-N6` | `pack-maker-feedback` | Invalidate approval if a bound entity's document changes or allow binding the document rows. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:10` |
| `G19` | `pack-maker-feedback` | A request whose host is read from a row. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:13` |
| `G178` | `pack-maker-feedback` | Prove the maker's contact address. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:14` |
| `G87` | `pack-maker-feedback` | Represent a maker as a Memory contact. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:14` |
| `G116` | `pack-maker-feedback` | An act names the person it is about. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:15` |
| `G169` | `pack-maker-feedback` | A standing answer names its destination. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:16` |
| `G10` | `pack-maker-feedback` | The pack's own act asks a person each time. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:17` |
| `G29` | `pack-maker-feedback` | Allow a derived row to be shown beyond the audience of its sources. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:18` |
| `G71` | `pack-maker-feedback` | Check a declared kind's fields in the core. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:18` |
| `G16` | `pack-maker-feedback` | A caller from outside with no Grant. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:19` |
| `MW-1` | `pack-maker-feedback` | A paid model call is carried inside its act. | `packs/pack-maker-feedback/CORE-CHANGE-REQUESTS.md:20` |
| `MEET-N1` | `pack-meetings` | A claim a pack's OWN job states from evidence it cites lands believed, as an outcome entry that is never held. | `packs/pack-meetings/CORE-CHANGE-REQUESTS.md:5` |
| `MEET-N2` | `pack-meetings` | A body learns that the view of its act WITHHOLDS a believed claim about a subject, so a withheld deciding claim is not read as absent. | `packs/pack-meetings/CORE-CHANGE-REQUESTS.md:6` |
| `MEET-N3` | `pack-meetings` | An armed job's verb declared `Callers::CoreOnly` fires (today its firing is refused `gate.no_such_verb`: "an entry only the core calls"). | `packs/pack-meetings/CORE-CHANGE-REQUESTS.md:7` |
| `MEET-N6` | `pack-meetings` | Notify a pack of Setting changes and let it rearm per-row jobs during the hearing. | `packs/pack-meetings/CORE-CHANGE-REQUESTS.md:8` |
| `MEET-N7` | `pack-meetings` | The work a hearing enqueues is judged at, or may name, the place of the heard row it was made from, as the hearing itself may (page 15). | `packs/pack-meetings/CORE-CHANGE-REQUESTS.md:9` |
| `CLAIM-KIND-DOOR` | `pack-meetings` | Reject generic writes of pack Claim kinds or expose which pack verb stated a claim. | `packs/pack-meetings/CORE-CHANGE-REQUESTS.md:11` |
| `MC-1` | `pack-memory-consolidation` | Expose a callable verb for a person or test to accept a held claim. | `packs/pack-memory-consolidation/CORE-CHANGE-REQUESTS.md:6` |
| `MC-2` | `pack-memory-consolidation` | A read that says whether a predicate is single-valued, from the declaration of the pack that names the predicate. | `packs/pack-memory-consolidation/CORE-CHANGE-REQUESTS.md:7` |
| `MC-3` | `pack-memory-consolidation` | Refuse to archive a claim with pending replacements or conflicts, including those hidden from the caller. | `packs/pack-memory-consolidation/CORE-CHANGE-REQUESTS.md:8` |
| `MC-4` | `pack-memory-consolidation` | Memory's restore of an archived claim of the core's kind, for a caller its own archive would allow, as a move the body joins to its own batch. | `packs/pack-memory-consolidation/CORE-CHANGE-REQUESTS.md:9` |
| `MQ-N1` | `pack-merge-queue` | The act's context names the try the act is a step of, proved by the Gate (today a body is handed no try). | `packs/pack-merge-queue/CORE-CHANGE-REQUESTS.md:4` |
| `MQ-N2` | `pack-merge-queue` | An erase of a row takes Run's rows of a pack's ended work whose bytes name that row, or ended work keeps no bytes. | `packs/pack-merge-queue/CORE-CHANGE-REQUESTS.md:5` |
| `MQ-N4` | `pack-merge-queue` | The entry of a kind of work may answer that it waits on a held inner act and is run again when that act is decided. | `packs/pack-merge-queue/CORE-CHANGE-REQUESTS.md:6` |
| `MQ-N6` | `pack-merge-queue` | The answer of an inner act that was applied before is at hand when the outer act runs again (today `InnerCall::DoneNotAtHand` carries no output). | `packs/pack-merge-queue/CORE-CHANGE-REQUESTS.md:8` |
| `MQ-N7` | `pack-merge-queue` | A helper of the test set-up that scans the stored rows and large bytes in the erase's own commit, or answers which commit removed which keys. | `packs/pack-merge-queue/CORE-CHANGE-REQUESTS.md:9` |
| `MQ-N8` | `pack-merge-queue` | Work that an answer enqueues may name a moment it is not taken before. | `packs/pack-merge-queue/CORE-CHANGE-REQUESTS.md:10` |
| `MQ-N9` | `pack-merge-queue` | Bind held inner acts to the versions of their evidence or allow the pack to cancel its held act. | `packs/pack-merge-queue/CORE-CHANGE-REQUESTS.md:11` |
| `MR-1` | `pack-model-routing` | `ActContext` names the machine the act runs on (an `Id`). | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:5` |
| `MR-2` | `pack-model-routing` | A pack's own job can leave a notice for the Owner (a row he is shown, or a core verb to call). | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:6` |
| `MR-3` | `pack-model-routing` | The core's port `memory.index.embedder` declares an operation a pack's verb can fill (`.filling`). | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:7` |
| `MR-4` | `pack-model-routing` | A place for a pack's rows that contains every world (the vault's level above the worlds). | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:8` |
| `MR-7` | `pack-model-routing` | `PortAnswer::Refused` says whether the filler's entry BEGAN (refused at the door, or by or after its body). | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:11` |
| `G35` | `pack-model-routing` | Attest the route a call takes. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:13` |
| `G114` | `pack-model-routing` | Identify the served and skipped offers in the receipt. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:14` |
| `G213` | `pack-model-routing` | Restrict a verb to calls from its own pack. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:15` |
| `MW-1` | `pack-model-routing` | Send and answer a paid request inside the act. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:16` |
| `CHAN-R9` | `pack-model-routing` | Bind held fills to all relevant rows even across machines. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:29` |
| `MR-9` | `pack-model-routing` | Recover a kept fill answer using the Gate's original request when the pack cannot reconstruct it. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:40` |
| `MR-10` | `pack-model-routing` | End a held fill when a change to a bound row arrives from another machine. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:43` |
| `MR18-1` | `pack-model-routing` | End held acts at erase confirmation if their calls read the erased row, and purge kept calls. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:57` |
| `MR-SAID-DROP` | `pack-model-routing` | Drop a flagged outside name from a kept answer or receipt instead of refusing an already sent act. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:60` |
| `MR-HELD-MADE-WITH` | `pack-model-routing` | Propagate the model of an approved inner call to receipts of the try's later acts. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:61` |
| `MR-HELD-TRY-RESUME` | `pack-model-routing` | A try whose inner model call was held for a person's yes runs again after that call is applied, and that run finds the call's answer. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:64` |
| `MR-HEAL-ERASE` | `pack-model-routing` | Match the whole erased key as a prefix when following `goes_with` for plain rows. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:67` |
| `MR-HEAL-BESIDE` | `pack-model-routing` | An `Expected` over a table and a key prefix: no row was put, changed or deleted under it since the commit the view saw. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:70` |
| `MR-ROUTE-BIND` | `pack-model-routing` | The Gate takes the route a fill leaves by from the filling call (a route name on `PortCall` or `BoundEnvelope`), not from the request's bytes. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:73` |
| `MR-ROUTE-HOST` | `pack-model-routing` | The core's Setting per route is reset (or held for the Owner) when the host the route's requests go to changes. | `packs/pack-model-routing/CORE-CHANGE-REQUESTS.md:74` |
| `G95` | `pack-model-training` | `ReaderRule::SubjectAndOwner` fits a plain table (`KindDecl::reader_rule_fits`). | `packs/pack-model-training/CORE-CHANGE-REQUESTS.md:5` |
| `OWN-SEALED` | `pack-model-training` | A record a person's own act writes at `level::SEALED` is given to that person. | `packs/pack-model-training/CORE-CHANGE-REQUESTS.md:7` |
| `TRAIN-N4` | `pack-model-training` | `proofs-host`: a helper that makes an installed pack's verb refuse (or switches a pack off) in a test vault. | `packs/pack-model-training/CORE-CHANGE-REQUESTS.md:8` |
| `MW-1` | `pack-model-wire` | Return a paid outside send's answer inside the issuing act while recording the send. | `packs/pack-model-wire/CORE-CHANGE-REQUESTS.md:4` |
| `MW-10` | `pack-model-wire` | A multipart/form-data body writer in the contract, or a request frame whose body the host encodes from named fields and files. | `packs/pack-model-wire/CORE-CHANGE-REQUESTS.md:6` |
| `MW-16` | `pack-model-wire` | Give the broker the caller's deadline in `RequestFrame` and time out in-flight calls at that deadline. | `packs/pack-model-wire/CORE-CHANGE-REQUESTS.md:7` |
| `G17` | `pack-model-wire` | Distinguish operations by the verb suffix of the final path segment, such as `:countTokens`. | `packs/pack-model-wire/CORE-CHANGE-REQUESTS.md:8` |
| `MW-23` | `pack-model-wire` | Let the caller bound response bytes and have the broker stop reading at that limit. | `packs/pack-model-wire/CORE-CHANGE-REQUESTS.md:9` |
| `MW-24` | `pack-model-wire` | `OutsideOutcome::Failed` carries the far side's `FarAnswer` (status, body) when the far side answered, apart from a failure before the send. | `packs/pack-model-wire/CORE-CHANGE-REQUESTS.md:10` |
| `G27` | `pack-native-mail` | Determine the strictest request class from the body. | `packs/pack-native-mail/CORE-CHANGE-REQUESTS.md:6` |
| `G105` | `pack-native-mail` | Account for a hosted mailbox's monthly cost. | `packs/pack-native-mail/CORE-CHANGE-REQUESTS.md:7` |
| `NMAIL-LOOKUP-BODY` | `pack-native-mail` | `LookUpFrame { method, path, query, headers, body: Vec<u8> }`, and `RequestFrame::look_up_request()` that keeps that body. | `packs/pack-native-mail/CORE-CHANGE-REQUESTS.md:9` |
| `NMAIL-VALUE-AT-ROWS` | `pack-native-mail` | Apply a supplied Setting value to address rows selected by their provider. | `packs/pack-native-mail/CORE-CHANGE-REQUESTS.md:10` |
| `NMAIL-PATH-SLASH` | `pack-native-mail` | Accept a final slash in a path advertised by the destination session. | `packs/pack-native-mail/CORE-CHANGE-REQUESTS.md:11` |
| `NMAIL-EFFECT-ANSWER` | `pack-native-mail` | Base the Gate's effect verdict on the sending pack's interpretation of the outside response. | `packs/pack-native-mail/CORE-CHANGE-REQUESTS.md:12` |
| `NMAIL-ROW-WITH-ADDRESS` | `pack-native-mail` | Let a filler cite the offerer's address row as a source of the row it writes. | `packs/pack-native-mail/CORE-CHANGE-REQUESTS.md:13` |
| `NOTE-N2` | `pack-notes` | A Grant, or a reader rule, that shows ONE row to one named reader (a person or a contact), given from a pack's body as the caller in a rooted vault. | `packs/pack-notes/CORE-CHANGE-REQUESTS.md:6` |
| `NOTE-N3` | `pack-notes` | Notify handle holders when Secret rules a value is not secret and let them retrieve it. | `packs/pack-notes/CORE-CHANGE-REQUESTS.md:7` |
| `NOTE-N4` | `pack-notes` | Hold a recorded read for a named person's answer and allow access to the stamped person's Settings. | `packs/pack-notes/CORE-CHANGE-REQUESTS.md:8` |
| `NOTE-N5` | `pack-notes` | Link a recorded read to a row named in the answer and let the body choose recording per answer. | `packs/pack-notes/CORE-CHANGE-REQUESTS.md:9` |
| `NOTE-N7` | `pack-notes` | A job's answer leaves an ask with the Owner that names a row and the declared verb his yes runs (here the core's delete of one archived note). | `packs/pack-notes/CORE-CHANGE-REQUESTS.md:11` |
| `NOTE-N8` | `pack-notes` | Expose versioned document reads or resolved offsets to hooks and let a before-hook propose changes. | `packs/pack-notes/CORE-CHANGE-REQUESTS.md:12` |
| `NOTE-N9` | `pack-notes` | Enforce writer-only visibility of an entity through the core view on every read. | `packs/pack-notes/CORE-CHANGE-REQUESTS.md:13` |
| `NOTE-N10` | `pack-notes` | A claim's sureness readable by a body (`ClaimBody` states belief and approval, no number). | `packs/pack-notes/CORE-CHANGE-REQUESTS.md:14` |
| `NOTE-N11` | `pack-notes` | The act's context names the run (the wake) the act is a step of, where it is one. | `packs/pack-notes/CORE-CHANGE-REQUESTS.md:15` |
| `OFFER-N2` | `pack-offer` | Start a real project with a signed birth through `proofs_host::Vault` and return its place. | `packs/pack-offer/CORE-CHANGE-REQUESTS.md:5` |
| `G14` | `pack-offer` | A file of one pack read by another (a skill of this pack by `skills`). | `packs/pack-offer/CORE-CHANGE-REQUESTS.md:9` |
| `G30` | `pack-offer` | A pack brings its agent and the role asked for it. | `packs/pack-offer/CORE-CHANGE-REQUESTS.md:10` |
| `ATTR-PLAIN-SOURCE` | `pack-outcome-attribution` | `put_table_row` that names a row of another pack's plain table read by anyone in its place as a source, so its erase takes the derived row. | `packs/pack-outcome-attribution/CORE-CHANGE-REQUESTS.md:5` |
| `ATTR-HEAR-DERIVED` | `pack-outcome-attribution` | A hearing entry told of a row of a kind read by the readers of its sources (`correction.record`), at the readers of those sources. | `packs/pack-outcome-attribution/CORE-CHANGE-REQUESTS.md:6` |
| `ATTR-LESSON-SUBJECT` | `pack-outcome-attribution` | `state_claim` of a pack's Claim kind whose subject is a person or an agent (a `people.person` row), held at birth for an Owner (G99). | `packs/pack-outcome-attribution/CORE-CHANGE-REQUESTS.md:7` |
| `ATTR-SEAL-ON-ERASE` | `pack-outcome-attribution` | A derived row kept SEALED when a source it was written from is erased, instead of going with it; or a `Draft` that carries a level. | `packs/pack-outcome-attribution/CORE-CHANGE-REQUESTS.md:8` |
| `OPS-MARK-READ` | `pack-owner-ops` | `setting.read` and `setting.list` answer a key's mark in force (risky or normal) beside its value, or a verb of its own reads it. | `packs/pack-owner-ops/CORE-CHANGE-REQUESTS.md:5` |
| `G14` | `pack-owner-ops` | Allow one pack to read another's declared file, such as a skill. | `packs/pack-owner-ops/CORE-CHANGE-REQUESTS.md:8` |
| `P1-CLAIM` | `pack-persona` | THREE rows go with the erase of the person they are about: the Claim, the Entity it is about, and the card's Record. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:7` |
| `CARD-1` | `pack-persona` | A body is told the label People holds for a person the act is for, under the act's own view (`MemoryCalls` or `ActContext`). | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:8` |
| `BAND-UNSTAMPED` | `pack-persona` | A claim's band tells "no band was stamped" from "stamped SENSITIVE" (both read 2 today, `core-rows` scope.rs). | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:9` |
| `CONTACT-SCOPE` | `pack-persona` | A declared read that answers a contact's Scope to a body (Memory's contact row, or a verb of the pack that holds contacts). | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:10` |
| `SEALED-OPEN` | `pack-persona` | The Owner's read of a Record sealed by its lineage through a pack's own read verb: `persona.snapshot.get` run for the Owner is not shown it. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:11` |
| `P2-ENTITY-WITHHELD` | `pack-persona` | Let a job propose a claim about an existing person whose entity is hidden from its view. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:12` |
| `G116` | `pack-persona` | Let an act name the person it concerns and wait for that person's own approval. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:13` |
| `CASE-ACCEPT-AGENT` | `pack-persona` | `MemoryCalls::accept_claim` takes the accept of an AGENT where the pack's verb let it through, still refusing a machine, a pack and a writer outside. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:15` |
| `CASE-INDEX-STRIKE` | `pack-persona` | Accept Memory's `withdraw_claim` batch for word-indexed claims. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:18` |
| `PACK-RECORD-KIND-GUARD` | `pack-persona` | Refuse writes of a pack's record kind through `memory.put_record` outside that pack's own act. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:19` |
| `PERSON-BOOK-BAND` | `pack-persona` | Restrict a record to the named person, an Owner and readers the Owner selects. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:20` |
| `PERSONA-N5-RECEIPT-READ` | `pack-persona` | Expose receipt model attribution by actor to a reading or hearing pack. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:29` |
| `PERSONA-SEALED-RUN-READ` | `pack-persona` | Let a pack access its Owner's sealed probe when invoked through another pack's port inside the Owner's act. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:30` |
| `PERSONA-N5-TELL` | `pack-persona` | Notify the Owner without requiring an answer. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:31` |
| `G9` | `pack-persona` | Let `checkin.decide` send a typed question to the judging port. | `packs/pack-persona/CORE-CHANGE-REQUESTS.md:32` |
| `ASR-N1` | `pack-personal-asr` | A port of a pack that a HOST fills with a process of the machine, with large bytes of a row handed to it by hash. | `packs/pack-personal-asr/CORE-CHANGE-REQUESTS.md:5` |
| `ASR-N5` | `pack-personal-asr` | `CoreCalls::on_the_home_machine() -> bool` (or the machine's id and the home machine's in the context). | `packs/pack-personal-asr/CORE-CHANGE-REQUESTS.md:7` |
| `G35` | `pack-personal-asr` | Attest that the selected route for a fill is local. | `packs/pack-personal-asr/CORE-CHANGE-REQUESTS.md:10` |
| `G32` | `pack-personal-asr` | Let the organ host call a process body. | `packs/pack-personal-asr/CORE-CHANGE-REQUESTS.md:11` |
| `PHONE-N2` | `pack-phone-line` | Declare a warning for a Setting value and show it both on change and in the change history. | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:5` |
| `PHONE-N6` | `pack-phone-line` | Follow `goes_with` from the offerer's address to the filler's call rows on erase. | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:7` |
| `PHONE-N5` | `pack-phone-line` | One yes covers the nested act of ANOTHER pack that the held act's body calls when the ask named it (here `voice.session` under `phone.answer`). | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:8` |
| `G31` | `pack-phone-line` | A run started with an audience narrows every view to the caller's reach. | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:11` |
| `G24` | `pack-phone-line` | The door in, the bridge as the proved sender. | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:12` |
| `G5` | `pack-phone-line` | A secret used to verify the bridge's signature. | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:13` |
| `G10` | `pack-phone-line` | The pack's own act of a sending class goes with no ask under a mode row. | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:15` |
| `G87` | `pack-phone-line` | The caller becomes a contact at the first call. | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:16` |
| `G105` | `pack-phone-line` | A charge that repeats (the number each month, the minutes). | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:17` |
| `G4` | `pack-phone-line` | A live call as work of a run that people see and can end. | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:18` |
| `G80` | `pack-phone-line` | A Setting at the row of one identity. | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:19` |
| `NEW` | `pack-phone-line` | A Table row names its sources (`phone.call` erased with the session it became). | `packs/pack-phone-line/CORE-CHANGE-REQUESTS.md:20` |
| `RANK-N3` | `pack-recall-ranking` | Whether a claim is critical, readable by a body: e.g. the claim's `Stake` kept on `ClaimBody`, or a read of the vault's critical predicates. | `packs/pack-recall-ranking/CORE-CHANGE-REQUESTS.md:7` |
| `RANK-N4` | `pack-recall-ranking` | Pass served keys to work enqueued by an after-read hook so erasure reaches its derived rows. | `packs/pack-recall-ranking/CORE-CHANGE-REQUESTS.md:8` |
| `RANK-N5` | `pack-recall-ranking` | Expose relative write order within a millisecond without revealing hidden commit numbers. | `packs/pack-recall-ranking/CORE-CHANGE-REQUESTS.md:9` |
| `RANK-N6` | `pack-recall-ranking` | Validate Setting values against pack-declared shapes, including map keys and entries. | `packs/pack-recall-ranking/CORE-CHANGE-REQUESTS.md:10` |
| `G11` | `pack-recall-ranking` | Expose sounds and each index read's own score. | `packs/pack-recall-ranking/CORE-CHANGE-REQUESTS.md:12` |
| `G41` | `pack-recall-ranking` | Refuse a nested call when it would otherwise be held. | `packs/pack-recall-ranking/CORE-CHANGE-REQUESTS.md:12` |
| `G5` | `pack-rented-machine-providers` | Support a signed token as a login. | `packs/pack-rented-machine-providers/CORE-CHANGE-REQUESTS.md:3` |
| `RP-1` | `pack-rented-machine-providers` | `OutsideOutcome::Failed` (or the outcome entry) carries whether the request left and, when it left, the far side's status and its error's reason. | `packs/pack-rented-machine-providers/CORE-CHANGE-REQUESTS.md:6` |
| `RP-2` | `pack-rented-machine-providers` | `ActContext` names the vault (an id a pack may fingerprint into a label at its provider). | `packs/pack-rented-machine-providers/CORE-CHANGE-REQUESTS.md:7` |
| `G103` | `pack-rented-machine-providers` | Carry an amount in a filler's frame so a payment can use an input quote and payer line. | `packs/pack-rented-machine-providers/CORE-CHANGE-REQUESTS.md:9` |
| `MW-1` | `pack-rented-machine-providers` | Return the paid request's answer after the hold. | `packs/pack-rented-machine-providers/CORE-CHANGE-REQUESTS.md:9` |
| `ROOM-N1` | `pack-room-participation` | `CoreCalls::bind_goes_with` takes a row of a PLAIN table of the pack's own kind. | `packs/pack-room-participation/CORE-CHANGE-REQUESTS.md:5` |
| `ROOM-N2` | `pack-room-participation` | A verb's money declared as a SHARE of a line, with the payer's line settled for one agent in one room before the act. | `packs/pack-room-participation/CORE-CHANGE-REQUESTS.md:6` |
| `G50` | `pack-room-participation` | Expose who answered a slot on a talk turn. | `packs/pack-room-participation/CORE-CHANGE-REQUESTS.md:9` |
| `G89` | `pack-room-participation` | Notify the pack when a try closes. | `packs/pack-room-participation/CORE-CHANGE-REQUESTS.md:10` |
| `G186` | `pack-room-participation` | Let a before-hook return conditions that must still hold. | `packs/pack-room-participation/CORE-CHANGE-REQUESTS.md:11` |
| `G34` | `pack-room-participation` | Identify the agent on whose behalf an act runs. | `packs/pack-room-participation/CORE-CHANGE-REQUESTS.md:11` |
| `G80` | `pack-room-participation` | Scope Settings to a room or an agent in that room. | `packs/pack-room-participation/CORE-CHANGE-REQUESTS.md:12` |
| `SBX-N1` | `pack-sandbox-runner` | Record each runner start with the caller's batch, readers and erase lineage or provide a start hook. | `packs/pack-sandbox-runner/CORE-CHANGE-REQUESTS.md:3` |
| `SBX-N2` | `pack-sandbox-runner` | Carry own or foreign origin in `RunnerStart` and enforce the configured fence for foreign starts. | `packs/pack-sandbox-runner/CORE-CHANGE-REQUESTS.md:4` |
| `SBX-N3` | `pack-sandbox-runner` | Pass admitted imports and the configured step budget to `InProgramFence::load`. | `packs/pack-sandbox-runner/CORE-CHANGE-REQUESTS.md:5` |
| `SQ-N2` | `pack-saved-query` | Expose an operation to put edges through the Gate so edge predicates can be exercised in a real vault. | `packs/pack-saved-query/CORE-CHANGE-REQUESTS.md:6` |
| `SQ-N3` | `pack-saved-query` | A read of an entity's vector and of an example's, in one space, through the view. | `packs/pack-saved-query/CORE-CHANGE-REQUESTS.md:7` |
| `SQ-N5` | `pack-saved-query` | A view that says a row was withheld from the reader (a count or a flag per table and prefix). | `packs/pack-saved-query/CORE-CHANGE-REQUESTS.md:8` |
| `SQ-DELETE` | `pack-saved-query` | Let a body delete a row of its own plain table through `MemoryCalls::delete_table_row`. | `packs/pack-saved-query/CORE-CHANGE-REQUESTS.md:10` |
| `SQ-N8` | `pack-saved-query` | Allow a plain row to inherit readers from another table row of the same pack. | `packs/pack-saved-query/CORE-CHANGE-REQUESTS.md:11` |
| `SQ-N9` | `pack-saved-query` | The contract names Memory's refusal words to a body, or `put_table_row` answers a typed "a source is not shown" apart from its other refusals. | `packs/pack-saved-query/CORE-CHANGE-REQUESTS.md:12` |
| `SV-G14-BYTES` | `pack-search-visibility` | A declared file's bytes arrive in the vault with the install, so `serve` finds them by hash. | `packs/pack-search-visibility/CORE-CHANGE-REQUESTS.md:3` |
| `G14` | `pack-search-visibility` | A file of one pack read by another (a skill by `skills`). | `packs/pack-search-visibility/CORE-CHANGE-REQUESTS.md:6` |
| `G30` | `pack-search-visibility` | A pack brings its agent, with one ask at install. | `packs/pack-search-visibility/CORE-CHANGE-REQUESTS.md:7` |
| `SEATATTACH-N1` | `pack-seat-attach` | A body can tell whether the act's caller holds a given agent (People's holder of an agent member, or a Grant scoped to that agent). | `packs/pack-seat-attach/CORE-CHANGE-REQUESTS.md:1` |
| `SEATATTACH-N2` | `pack-seat-attach` | A body can tell whether a person id is an agent (People's person kind), at the act's place. | `packs/pack-seat-attach/CORE-CHANGE-REQUESTS.md:2` |
| `SEATATTACH-N3` | `pack-seat-attach` | A read that is recorded (`logged_in`) leaves its row keyed so the erase of a person the call names takes it. | `packs/pack-seat-attach/CORE-CHANGE-REQUESTS.md:3` |
| `SEATATTACH-N4` | `pack-seat-attach` | The shipped Check-in table lets an attached agent's ack and result on its own carried try go with no ask. | `packs/pack-seat-attach/CORE-CHANGE-REQUESTS.md:4` |
| `H2D` | `pack-seat-endpoint` | Return the middle act's answer after nested approval even if the answer is not kept. | `packs/pack-seat-endpoint/CORE-CHANGE-REQUESTS.md:3` |
| `HEAL-ENTITY-ID` | `pack-self-heal` | Expose entity and record IDs computed from kind and origin through the contract. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:5` |
| `G15` | `pack-self-heal` | Expose Gate receipts and run records. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:8` |
| `G76` | `pack-self-heal` | Expose run lineage. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:9` |
| `G77` | `pack-self-heal` | Let an act name its ground. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:9` |
| `G91` | `pack-self-heal` | Allow a hook to ask. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:9` |
| `G82` | `pack-self-heal` | Restrict a Memory row to its writer and the Owner. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:10` |
| `G164` | `pack-self-heal` | Record a single receipt for taking back a run. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:11` |
| `G9` | `pack-self-heal` | Provide `checkin.decide` for typed questions. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:11` |
| `G136` | `pack-self-heal` | Make the critical mark available. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:12` |
| `G14` | `pack-self-heal` | Provide access to the lens file for a failure card. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:12` |
| `G215` | `pack-self-heal` | Expose another pack's diagnostic class. | `packs/pack-self-heal/CORE-CHANGE-REQUESTS.md:12` |
| `SKILL-N2` | `pack-skills` | The outcome of a hook's `Ask` told apart from Check-in's own hold of the same act (in the open ask: which hook asked, by its declared name). | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:6` |
| `SKILL-N3` | `pack-skills` | Apply copied role presets on the paired machine without requiring a reopen. | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:7` |
| `SKILL-N4` | `pack-skills` | Allow a pack to check bytes against the core's write-time secret scan. | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:8` |
| `SKILL-N5` | `pack-skills` | Let the test setup admit an in-place reader with a Grant below a row's band. | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:9` |
| `SKILL-L5` | `pack-skills` | Make rows at a place visible to acts at narrower places when declared by the kind. | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:10` |
| `G14` | `pack-skills` | Provide access to skill files declared by a bodyless pack. | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:12` |
| `G31` | `pack-skills` | Narrow a child run's reach. | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:12` |
| `G76` | `pack-skills` | Expose the lineage of a child run. | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:12` |
| `G15` | `pack-skills` | Expose a run's record. | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:13` |
| `MW-1` | `pack-skills` | Support the model wire's paid request inside the act. | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:13` |
| `SKILLS-SHIPPED-PIN` | `pack-skills` | Expose the pinned hash of another pack's declared file. | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:16` |
| `SKILLS-READ-CORE-HOLD` | `pack-skills` | A body reads the core's Setting `pack.hold_code_until_its_tests_pass` in force at its act (in `ActContext::settings` or a `CoreCalls` read). | `packs/pack-skills/CORE-CHANGE-REQUESTS.md:17` |
| `SI-CLASS` | `pack-source-import` | A pack declares a class of its own for Check-in and a verb names it. | `packs/pack-source-import/CORE-CHANGE-REQUESTS.md:6` |
| `SI-JOB-INNER` | `pack-source-import` | An inner call of a pack's own verb of reversible work from that pack's own job goes with no ask. | `packs/pack-source-import/CORE-CHANGE-REQUESTS.md:8` |
| `SI-OWN-ROWS` | `pack-source-import` | Restrict plain rows to the writer and Owner through a reader rule or private place. | `packs/pack-source-import/CORE-CHANGE-REQUESTS.md:10` |
| `SI-READ-BYTES` | `pack-source-import` | A READ verb's answer handed back as staged large bytes. | `packs/pack-source-import/CORE-CHANGE-REQUESTS.md:11` |
| `SI-ASK` | `pack-source-import` | A body's own ask of the Owner in the middle of its act, after which the act goes on (or a hold the body opens over a count it read). | `packs/pack-source-import/CORE-CHANGE-REQUESTS.md:12` |
| `SI-ROOM` | `pack-source-import` | The host hands a body the storage allowance left, before a write. | `packs/pack-source-import/CORE-CHANGE-REQUESTS.md:13` |
| `SI-PORT-PROVENANCE` | `pack-source-import` | Include the filler's proved place and source row keys with a port answer. | `packs/pack-source-import/CORE-CHANGE-REQUESTS.md:14` |
| `SUM-TRY-HOLD` | `pack-span-summary` | Let a try wait for a held inner act and resume with its answer. | `packs/pack-span-summary/CORE-CHANGE-REQUESTS.md:2` |
| `SUM-ERASED-KEY` | `pack-span-summary` | Rebuild an erased derived row at its old key from sources that remain. | `packs/pack-span-summary/CORE-CHANGE-REQUESTS.md:4` |
| `G84` | `pack-speaker-recognition` | Give the Owner a notice about an owed release without an ask. | `packs/pack-speaker-recognition/CORE-CHANGE-REQUESTS.md:12` |
| `SPKR-N1` | `pack-speaker-recognition` | `ActContext` tells a body whether the proved actor is the vault's Owner, or a Setting value of the form "the Owner only" the Gate judges. | `packs/pack-speaker-recognition/CORE-CHANGE-REQUESTS.md:16` |
| `STANDQ-RELATIONS` | `pack-standing-questions` | A read of the vault's known edge relations (`MemoryCalls::relation_known(&Name) -> bool`, or the list). | `packs/pack-standing-questions/CORE-CHANGE-REQUESTS.md:5` |
| `STANDQ-NIGHT` | `pack-standing-questions` | A cadence at a wall time in the vault's own zone that the base host accepts (`Trigger::Civil` with zone rules, or the vault's zone as a value). | `packs/pack-standing-questions/CORE-CHANGE-REQUESTS.md:6` |
| `TAG-N1` | `pack-tagging` | A job's back-off reads its two numbers from a Setting key: `JobDecl::with_backoff_from(key: Name)` beside `with_backoff(Backoff)`. | `packs/pack-tagging/CORE-CHANGE-REQUESTS.md:2` |
| `TAG-N2` | `pack-tagging` | A try of an armed job that is taken again asks its nested write again, or the body can ask for that (`core.call_verb_afresh`). | `packs/pack-tagging/CORE-CHANGE-REQUESTS.md:3` |
| `TAG-N3` | `pack-tagging` | A key's change hook can make a cadence job due now: `ChangeHook { jobs_due_now: Vec<Name>, .. }`. | `packs/pack-tagging/CORE-CHANGE-REQUESTS.md:4` |
| `TAG-N4` | `pack-tagging` | Let a vault-level act read Settings at the place of a visible row. | `packs/pack-tagging/CORE-CHANGE-REQUESTS.md:5` |
| `TAG-N5` | `pack-tagging` | A derived row written from a source and from a row made from that source before it changed is read by the readers of both. | `packs/pack-tagging/CORE-CHANGE-REQUESTS.md:6` |
| `TAG-N6` | `pack-tagging` | Replace a derived record or delete it in the batch writing its successor. | `packs/pack-tagging/CORE-CHANGE-REQUESTS.md:7` |
| `TAG-N7` | `pack-tagging` | Keep a job runnable when it is rearmed while a previous firing is held. | `packs/pack-tagging/CORE-CHANGE-REQUESTS.md:8` |
| `TAG-N8` | `pack-tagging` | End held calls and remove their input when a source row is erased. | `packs/pack-tagging/CORE-CHANGE-REQUESTS.md:9` |
| `TAG-N9` | `pack-tagging` | One word may be declared both in `words.receipt_words` and in `words.error_words` (today the install answers `pack.declared_twice`). | `packs/pack-tagging/CORE-CHANGE-REQUESTS.md:10` |
| `G34` | `pack-talk` | Carry an agent's reply in parts through a seat's bridge. | `packs/pack-talk/CORE-CHANGE-REQUESTS.md:9` |
| `TALK-N1` | `pack-talk` | A reader rule for a plain table row keyed under a person: given to that person and the Owner, to nobody else. | `packs/pack-talk/CORE-CHANGE-REQUESTS.md:13` |
| `TALK-N2` | `pack-talk` | A mark for "words shown to the people of a place" that brings no hold of a kept value's hand-over. | `packs/pack-talk/CORE-CHANGE-REQUESTS.md:14` |
| `TALK-N3` | `pack-talk` | A mark for "it wakes an author whose answer is a paid run", on a verb that pays nothing itself and takes no hold. | `packs/pack-talk/CORE-CHANGE-REQUESTS.md:15` |
| `TALK-N4` | `pack-talk` | Expose the receipt's model attribution for a row in the caller's view. | `packs/pack-talk/CORE-CHANGE-REQUESTS.md:16` |
| `TALK-N5` | `pack-talk` | The scoped roster read answers a pack's OWN job act at the room's place as it answers the stream's writer: who is in the room now. | `packs/pack-talk/CORE-CHANGE-REQUESTS.md:17` |
| `TALK-N6` | `pack-talk` | A band on a plain table row of a pack, so the act that reads it is served at that band and not at the unstamped floor. | `packs/pack-talk/CORE-CHANGE-REQUESTS.md:18` |
| `TALK-N7` | `pack-talk` | Show the Owner how much prior content will leave when asked to approve a wider route. | `packs/pack-talk/CORE-CHANGE-REQUESTS.md:20` |
| `TALK-N9` | `pack-talk` | Let the keeper distinguish erased conversation keys from keys never written. | `packs/pack-talk/CORE-CHANGE-REQUESTS.md:22` |
| `TT-1` | `pack-task-types` | An entity whose document has the form `Tree`, read back by a body for every reader of the vault, also a caller at a place inside the entity's. | `packs/pack-task-types/CORE-CHANGE-REQUESTS.md:6` |
| `TT-3` | `pack-task-types` | A range read with a limit through the view a body is handed loads rows up to the limit and no further. | `packs/pack-task-types/CORE-CHANGE-REQUESTS.md:9` |
| `SETUP-PROJECT` | `pack-task-types` | The test set-up starts a project: a helper that makes a project the real way and answers its place. | `packs/pack-task-types/CORE-CHANGE-REQUESTS.md:11` |
| `G9` | `pack-task-types` | `checkin.decide`, which puts a pack's typed question to the model that answers typed questions. | `packs/pack-task-types/CORE-CHANGE-REQUESTS.md:15` |
| `G83` | `pack-task-types` | Which line pays the nested judgment's model call. | `packs/pack-task-types/CORE-CHANGE-REQUESTS.md:16` |
| `G14` | `pack-task-types` | The seed tree as a file read by its kind. | `packs/pack-task-types/CORE-CHANGE-REQUESTS.md:17` |
| `SOURCES-DOOR` | `pack-task-types` | The Gate's door for `rows_written_from` (named in the core's news). | `packs/pack-task-types/CORE-CHANGE-REQUESTS.md:18` |
| `G61` | `pack-task-types` | The type of a run among the fields of the run's record a pack may read. | `packs/pack-task-types/CORE-CHANGE-REQUESTS.md:19` |
| `TASK-ROSTER` | `pack-tasks` | Expose a project's lead, roster and companion assignments through `CoreCalls::project_seats`. | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:9` |
| `TASK-PARK` | `pack-tasks` | An answer of a body that parks the caller's run on rows (`Answer::parking_on(&[RowKey])`), woken once when one of them is written. | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:10` |
| `TASK-OWN-ENTITY` | `pack-tasks` | The core's own verbs that put an entity refuse a kind a pack declared, so that only the pack's body writes a row of it and no caller picks its id. | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:11` |
| `TASK-MACHINE` | `pack-tasks` | `ActContext::machine: Id`, the machine the act runs on. | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:12` |
| `TASK-VAULT-KIND` | `pack-tasks` | `ActContext::vault_kind: VaultKind` (`Work` or `Personal`), or `CoreCalls::vault_kind(&self) -> VaultKind`. | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:13` |
| `TASK-FILL-PLACE` | `pack-tasks` | Allow a port fill at a narrower place inside the calling act's place. | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:14` |
| `TASK-ONE-SETTLER` | `pack-tasks` | Run a declared kind of work only on the current home machine, wherever it was enqueued. | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:15` |
| `TASK-READ-AFTER` | `pack-tasks` | `Filter::after: Option<Vec<u8>>` on `MemoryCalls::read_rows`, or `read_rows_after(view, table, filter, after, limit)`. | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:16` |
| `TASK-ABOUT-READ` | `pack-tasks` | `NewEntity::goes_with: Vec<RowKey>`: the entity goes with the erase of these rows and is read as its own place and band say (no lineage reach). | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:17` |
| `TASK-WRITER-PACK` | `pack-tasks` | A Memory writer that names a pack (a `WriterClass` for a pack's body, or `memory().writer()` answering the calling pack inside a nested call). | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:19` |
| `TASK-PROMOTE-SHAPE` | `pack-tasks` | Validate new parents against the child's pack rules before promoting children. | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:20` |
| `TASK-DEL-OWN-PICK` | `pack-tasks` | `memory.delete_own` with the person's pick (a picked form of it, as `memory.delete_picked` is of `memory.delete`). | `packs/pack-tasks/CORE-CHANGE-REQUESTS.md:21` |
| `TOOLS-N1` | `pack-tool-connectors` | A verb's money quote read from a row of the pack, beside `Quote::Setting` and `Quote::Input`. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:7` |
| `TOOLS-N2` | `pack-tool-connectors` | `CoreCalls::secret_shaped(&self, text: &str) -> bool`: the core's own secret-shape scan, callable by a body on text it screens. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:8` |
| `TOOLS-N4` | `pack-tool-connectors` | `RequestFrame` names the scheme and the port of its destination (or a route the Owner made, validated against the host's). | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:9` |
| `TOOLS-N5` | `pack-tool-connectors` | `FarAnswer` hands a body `mcp-session-id` and the issuer part of a 401's `www-authenticate` challenge (its `resource_metadata` address, no token). | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:10` |
| `TOOLS-N6` | `pack-tool-connectors` | A value of a RISKY key at a row of a plain kind (G80) written as the Owner's signed change and kept on every machine. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:11` |
| `TOOLS-N3` | `pack-tool-connectors` | A Setting of the core that holds the bound of every screened text (16,384 bytes today), readable by a pack's body. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:12` |
| `TOOLS-N7` | `pack-tool-connectors` | `core_pack_api` names the Gate's path rule of a declared outside request, with a segment `*<end>`. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:13` |
| `G19` | `pack-tool-connectors` | A request whose host is a row made at admission, with an outcome entry of the pack for its effect. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:18` |
| `G6` | `pack-tool-connectors` | One answer for a named list of core writes. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:19` |
| `G92` | `pack-tool-connectors` | The preview of a held call rendered by the body over the caller's view. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:20` |
| `G8` | `pack-tool-connectors` | A server as an outside party with a ceiling on the class of data it is shown. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:21` |
| `G27` | `pack-tool-connectors` | The class of `tools.call` read from the tool's row. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:22` |
| `G124` | `pack-tool-connectors` | The binding of a login names its issuer. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:23` |
| `G5` | `pack-tool-connectors` | A login lent as a session into a fenced child process. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:24` |
| `CR-connectors-1` | `pack-tool-connectors` | A Grant's power and a Check-in mode row that name one tool. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:25` |
| `CR-connectors-3` | `pack-tool-connectors` | A repeat of a call after its outcome answers in the verb's output form. | `packs/pack-tool-connectors/CORE-CHANGE-REQUESTS.md:26` |
| `SHARE-SEAL` | `pack-training-share` | Expose sealing to a published recipient key and verification of published signatures. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:7` |
| `SHARE-DELAY-WINDOW` | `pack-training-share` | Support a withdrawable send that proceeds after a pack-configured delay unless cancelled. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:8` |
| `SHARE-SWITCH-RUN` | `pack-training-share` | A key's change hook that RUNS a declared job in the commit after the change, not only arms it again from the change. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:9` |
| `SHARE-ADMIN-READ` | `pack-training-share` | Restrict a source-linked record to holders of a power rather than all members at its place. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:10` |
| `SHARE-PIECE-PURGE` | `pack-training-share` | An act of the pack's verb called by an Admin deletes a record the pack's own job wrote, in the act's own commit, judged for that act. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:11` |
| `SHARE-ERASE-COPY` | `pack-training-share` | `EraseReport` gains `copies_given_away: Vec<(Name /*the pack*/, u32 /*pieces*/)>`, told by a body that hears the erase. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:12` |
| `SHARE-REFUSAL-BODY` | `pack-training-share` | Include the remote reply in `OutsideOutcome::Failed` for a 4xx response. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:13` |
| `SHARE-LOOKUP-BODY` | `pack-training-share` | `LookUpFrame { body: Vec<u8>, .. }`: a look-up that asks with a body. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:14` |
| `G35` | `pack-training-share` | Attest where a fill goes. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:16` |
| `G10` | `pack-training-share` | Run monthly assembly as the pack's own act. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:18` |
| `G2` | `pack-training-share` | Deliver talk deletions to the hearing pack. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:18` |
| `G208` | `pack-training-share` | Allow one key to enable another. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:18` |
| `G29` | `pack-training-share` | Support ground (c) for training shares. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:18` |
| `G3` | `pack-training-share` | Purge staged bytes. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:18` |
| `G5` | `pack-training-share` | Supply a keyed digest for the codes. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:18` |
| `G82` | `pack-training-share` | Allow a person to set their own key exclusively. | `packs/pack-training-share/CORE-CHANGE-REQUESTS.md:18` |
| `TRUST-N1` | `pack-trusted-contact` | A `ReaderRule` that admits the two persons a row names (person and contact) and nobody else, the Owner apart. | `packs/pack-trusted-contact/CORE-CHANGE-REQUESTS.md:6` |
| `TRUST-N2` | `pack-trusted-contact` | A pack's own act that ends refused (its ask answered no, or a nested send refused) reaches the pack's body once, as an outcome entry does. | `packs/pack-trusted-contact/CORE-CHANGE-REQUESTS.md:7` |
| `TRUST-N3` | `pack-trusted-contact` | Expose a membership check by person ID without revealing the hidden person's other details. | `packs/pack-trusted-contact/CORE-CHANGE-REQUESTS.md:8` |
| `TRUST-N4` | `pack-trusted-contact` | Bind a nested verb call to a row revision and refuse it if the row changes or disappears. | `packs/pack-trusted-contact/CORE-CHANGE-REQUESTS.md:9` |
| `TRUST-N5` | `pack-trusted-contact` | A row of a kind that declares `goes_with` names the row it goes with for the erase alone, without its writer being shown that row (it gives no read). | `packs/pack-trusted-contact/CORE-CHANGE-REQUESTS.md:10` |
| `TRUST-N6` | `pack-trusted-contact` | Allow a party to end a row that is otherwise hidden from them. | `packs/pack-trusted-contact/CORE-CHANGE-REQUESTS.md:11` |
| `TRUST-N8` | `pack-trusted-contact` | Remove the hold and frame when a resumed act ends in refusal after approval. | `packs/pack-trusted-contact/CORE-CHANGE-REQUESTS.md:13` |
| `G1` | `pack-typed-judgments` | Allow a pack entry to fill the core `checkin.sure_model` port. | `packs/pack-typed-judgments/CORE-CHANGE-REQUESTS.md:11` |
| `G9` | `pack-typed-judgments` | Expose `checkin.decide` to packs and include the rung and model in its answer. | `packs/pack-typed-judgments/CORE-CHANGE-REQUESTS.md:14` |
| `G176` | `pack-typed-judgments` | Put the deadline in the act context. | `packs/pack-typed-judgments/CORE-CHANGE-REQUESTS.md:16` |
| `G15` | `pack-typed-judgments` | Expose the chance, route and model on receipts of past answers. | `packs/pack-typed-judgments/CORE-CHANGE-REQUESTS.md:17` |
| `G10` | `pack-typed-judgments` | Support asking on a job's own act. | `packs/pack-typed-judgments/CORE-CHANGE-REQUESTS.md:19` |
| `FED-N1` | `pack-vault-federation` | The id of THIS vault, told to a body (`ActContext` or `CoreCalls`). | `packs/pack-vault-federation/CORE-CHANGE-REQUESTS.md:5` |
| `FED-N2` | `pack-vault-federation` | A kind's row read by the Owner alone (`ReaderRule::SubjectAndOwner` is refused at the install; the needs G95 and G82 of other packs). | `packs/pack-vault-federation/CORE-CHANGE-REQUESTS.md:6` |
| `FED-N3` | `pack-vault-federation` | A check in the contract that bytes are a stored public key, or a checked public-key record a body can name. | `packs/pack-vault-federation/CORE-CHANGE-REQUESTS.md:7` |
| `FED-N4` | `pack-vault-federation` | A row of a pack written from a PLACE that is no project (a room on the relationship axis, a facet), so that an erase of that place takes the row. | `packs/pack-vault-federation/CORE-CHANGE-REQUESTS.md:8` |
| `FED-N5` | `pack-vault-federation` | Enforce Owner-only verb declarations before a hold or nested call. | `packs/pack-vault-federation/CORE-CHANGE-REQUESTS.md:9` |
| `DOCED-UNDO-BY-CASE` | `pack-vault-federation` | Bind each undo to the change it reverses. | `packs/pack-vault-federation/CORE-CHANGE-REQUESTS.md:11` |
| `G52` | `pack-vault-federation` | Support signed pact acts and a scoped read of one pact. | `packs/pack-vault-federation/CORE-CHANGE-REQUESTS.md:13` |
| `G2` | `pack-vault-federation` | Deliver Grant's pact acts to hearers. | `packs/pack-vault-federation/CORE-CHANGE-REQUESTS.md:14` |
| `NEW` | `pack-vault-federation` | Keep a verb's answer out of hooks and run records. | `packs/pack-vault-federation/CORE-CHANGE-REQUESTS.md:14` |
| `FED-N6` | `pack-vault-federation` | A hold names the rows its held input names (or the core's erase reaches a held call's frame), so an erase of a place takes the held call that names it. | `packs/pack-vault-federation/CORE-CHANGE-REQUESTS.md:16` |
| `G15` | `pack-vault-views` | Expose open asks with their place and run, plus proposals by run. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:5` |
| `G2` | `pack-vault-views` | Expose the end of a try as a readable kind. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:6` |
| `G50` | `pack-vault-views` | Let a pack write the core notification kind. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:6` |
| `VIEWS-N1` | `pack-vault-views` | Notify packs of person erasure so they can scrub IDs in rows about other subjects. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:9` |
| `VIEWS-N2` | `pack-vault-views` | A read of the core's log of reads of a sealed row (who read it, when, the reason stated), narrowed to those who may read that log. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:10` |
| `VIEWS-N3` | `pack-vault-views` | `put_table_row` may name a row of a pack's own table as a source. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:11` |
| `VIEWS-N4` | `pack-vault-views` | A pack that hears is told the end of a try of Run, or Run publishes a kind for a run's end that a pack may hear and read. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:12` |
| `VIEWS-N5` | `pack-vault-views` | The Gate's narrowed view reads a range in windows until `limit` rows are given. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:13` |
| `VIEWS-N6` | `pack-vault-views` | A body can ask the class of a person's id it is handed, or whether the act's person is the vault's Owner. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:14` |
| `VIEWS-N7` | `pack-vault-views` | Open an agent's confirmation request to the Owner immediately even when other agents are present. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:15` |
| `VIEWS-N8` | `pack-vault-views` | Expose activity items to another pack acting for the Owner with `memory.read` and access to all sources. | `packs/pack-vault-views/CORE-CHANGE-REQUESTS.md:16` |
| `VOICE-N1` | `pack-voice` | A number a body states for its done act's receipt, beside the word (`Answer::counting(n)`), kept as a number and never as text. | `packs/pack-voice/CORE-CHANGE-REQUESTS.md:5` |
| `VOICE-N3` | `pack-voice` | Keep no input for held or waiting acts of designated verbs; end abandoned inner holds and their prompts. | `packs/pack-voice/CORE-CHANGE-REQUESTS.md:8` |
| `VOICE-N4` | `pack-voice` | Accept `SubjectAndOwner` for plain tables keyed by the proved person's ID. | `packs/pack-voice/CORE-CHANGE-REQUESTS.md:10` |
| `G75` | `pack-voice` | Accept streaming verb input for the duration of a call. | `packs/pack-voice/CORE-CHANGE-REQUESTS.md:14` |
| `G42` | `pack-voice` | Stream an unkept answer and propagate cancellation to the far side. | `packs/pack-voice/CORE-CHANGE-REQUESTS.md:15` |
| `G25` | `pack-voice` | Allow the broker to hold a live speech socket. | `packs/pack-voice/CORE-CHANGE-REQUESTS.md:16` |
| `G119` | `pack-voice` | Expose current presence at a place. | `packs/pack-voice/CORE-CHANGE-REQUESTS.md:17` |
| `G8` | `pack-voice` | Represent a listener who is not a contact in the audience. | `packs/pack-voice/CORE-CHANGE-REQUESTS.md:18` |
| `G21` | `pack-voice` | Report the actual cost of a reply cut short. | `packs/pack-voice/CORE-CHANGE-REQUESTS.md:19` |
| `MW-1` | `pack-voice` | Return a paid request's answer within the calling act. | `packs/pack-voice/CORE-CHANGE-REQUESTS.md:20` |
| `G78` | `pack-web-access` | Declare that a read leaves the vault and apply route checks to its public origin. | `packs/pack-web-access/CORE-CHANGE-REQUESTS.md:9` |
| `WEB-N4` | `pack-web-access` | A quote read from the entry of a `Map` Setting that the act's provider names (`web.price` per provider). | `packs/pack-web-access/CORE-CHANGE-REQUESTS.md:18` |
| `WEB-N5` | `pack-web-access` | A Setting default that differs on a vault we host and on the Owner's own machine (`web.destinations.floor`: wider when hosted). | `packs/pack-web-access/CORE-CHANGE-REQUESTS.md:19` |
| `WEB-N6` | `pack-web-access` | A money quote read from the filler of a port the act calls. | `packs/pack-web-access/CORE-CHANGE-REQUESTS.md:20` |
| `WEB-N7` | `pack-web-access` | Hold the quoted price only when the act's place has a line to charge. | `packs/pack-web-access/CORE-CHANGE-REQUESTS.md:21` |
| `PLAN-N1` | `pack-work-planning` | Extend approval to nested calls of the same class with no guarded effects and only the already frozen rows. | `packs/pack-work-planning/CORE-CHANGE-REQUESTS.md:3` |
| `PLAN-N2` | `pack-work-planning` | A body's read of the line that pays at the act's place: its cap and what is left, in the line's unit. | `packs/pack-work-planning/CORE-CHANGE-REQUESTS.md:4` |
| `PLAN-N3` | `pack-work-planning` | Allow role presets to grant powers to a project's lead. | `packs/pack-work-planning/CORE-CHANGE-REQUESTS.md:5` |
| `PLAN-N4` | `pack-work-planning` | Expose sealed run status, definition, prompt, harness, model, metered units and result row. | `packs/pack-work-planning/CORE-CHANGE-REQUESTS.md:6` |
| `G187` | `pack-work-planning` | Commit an act's nested calls together. | `packs/pack-work-planning/CORE-CHANGE-REQUESTS.md:8` |
| `G31` | `pack-work-planning` | Carry a narrowing with a run. | `packs/pack-work-planning/CORE-CHANGE-REQUESTS.md:8` |
| `G44` | `pack-work-planning` | Include core moves in a pack's batch. | `packs/pack-work-planning/CORE-CHANGE-REQUESTS.md:8` |
| `G55` | `pack-work-planning` | Hold once for a root of work. | `packs/pack-work-planning/CORE-CHANGE-REQUESTS.md:8` |
| `G76` | `pack-work-planning` | Name the run an act belongs to. | `packs/pack-work-planning/CORE-CHANGE-REQUESTS.md:8` |
| `G90` | `pack-work-planning` | Declare pack-specific check-in classes. | `packs/pack-work-planning/CORE-CHANGE-REQUESTS.md:8` |
