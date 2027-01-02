# What this pack needs of the core

`id | the signature or behaviour | why | which sentence it blocks`

HUB-N1 | `CoreCalls::secrets_found(&self, bytes: &[u8]) -> Vec<Name>`: the names of the patterns of the core's own write-time scan that match, no value and no offset (the same call the skills pack asks as SKILL-N4) | the static pass must flag a credential with the core's patterns | no sentence of the gate; the old rule "a credential in a file is high, suspicious, discouraged" of the static pass, whose signal says `Partial` until then
HUB-N2 | `RequestFrame` gains `largest_answer: Option<u64>` (bytes), which the broker enforces WHILE it reads the answer of a read operation, ending the read one byte past it | the old fetcher stopped reading at its bound, not after | no sentence of the gate; the old rule of the HTTP fetcher (`http_fetch.rs`, the bounded read): today the pack checks an answer only after the broker buffered it under the host's own ceiling
HUB-N3 | ONE of three: (a) a pack's own job that fires at the vault's level may arm its own job declared `at_its_subject()` for a row its view gives it at a place below (today `gate.arm_refused`: the row's place is not inside the place the firing was judged at), so the cadence's job arms one look for each followed ref; or (b) an answer that waits (`Answer::waiting_on`) may carry a batch that the Gate applies with the wait; or (c) a call of a pack's own verb from the firing of its own job is judged as the pack's own work (today it asks a person each time) | a held ref must not drop or repeat the other refs' looks | no sentence of the gate as worded; the second reader's line on the job `hubs.update`: when the transport of a later ref is held for an ask, the looks before it are lost with the wait and their hubs are asked again after the yes (a transport's entry that is a read is run again by an act that runs again)

Known by their ids and not filed again (the brief, section 5, and the fan-out's known stops):
- G19 | a request whose host comes from a row | sentence 1, for the pack's own index over HTTP
- G35 | a route of the caller's place is judged before a request leaves | sentence 9, second half
- G193 | a cadence key that is not set arms nothing | `hubs.update.every` (a period of a hundred years, first due at the end of the year 9999, stands in)
- G85 | `erased with` the last row that names a hash | an origin row with a holder (what was taken) and its signals are kept until erased themselves: this pack cannot see whether the taker's version still lives, so "deleted with the last holder" is the core's
- G70 | the catalogue's install takes staged bytes of a pack | a take of a pack
- NEW (the brief) | a git read with no process, a bounded reader of a local folder | the git and local-folder transports, and with them the first hub (sentence 8)
- SKILL-L5 | a row kept at a wider place is shown to a call at a narrower one | a take at a project of a package kept at its world

Closed:
- HUB-N4 | `CoreCalls::signature_stands(&self, key: &[u8], message: &[u8], signature: &[u8]) -> Option<bool>`: whether an Ed25519 signature of this key stands over this message | landed as asked (core-pack-api, `body/calls_signatures.rs`; the check is `core_secret::signing::verify_ed25519_raw`) | `hubs.repo.sync` hands it to `repos::verify_repo_sync_payload`: a repository that takes signed content alone is synced when its trusted key signed the payload
