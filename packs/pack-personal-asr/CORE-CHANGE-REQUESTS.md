# What the asr pack needs from the core

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

ASR-N1 | a port of a pack that a HOST fills with a process of the machine (the model runtime behind `asr.runtime`), with large bytes of a row handed to it by hash (the adapter's) | the runtime is no pack; today only a pack fills a port | sentence 1 ("on another machine"), 6, and every decode: today a stand-in PACK named in the risky `asr.runtime.filled_by` fills the port (G32 is the need beside it)
ASR-N4 (MET by landing 70, Thu 3 Dec 2026: the teacher's attempt names the clip in `binds`; kept here as a record) | a call that may be held names in `ActInput::binds` a row of the CALLING pack's own table (the clip whose bytes go into the request) and the Gate checks it against the caller's view, not the callee's | refused `gate.named_row_not_seen`: the hub's view lacks the clip | sentence 9 under the rule of landing 61 (the teacher's attempt carries the clip's bytes and names no row)
ASR-N5 | `CoreCalls::on_the_home_machine() -> bool` (or the machine's id and the home machine's in the context) | describe must say ready on the home machine only | sentence 1 ("on another machine, the offer is not ready")

Known ids, not filed again:
- G35 (the Gate attests where a fill goes): the hub's `Locality` is read from the provider's row (no host: on this machine), not attested. Sentence 9 says "a route attested local": the pack asks only an offer the hub lists as on this machine, which is as far as the core attests today.
- G32 (the organ host calls a body that is a process): beside ASR-N1.

Needs of other packs (lines for the lead, not the core):
- `gpu-jobs`: an order's inputs cannot name large bytes of the vault ("A BASE PIN: THE FORMS CANNOT NAME ONE TODAY" in its names page), so the clips cannot reach the trainer through the order (sentence 4, the brief's case 3).
- `gpu-jobs`: an order placed for a person, its outputs and their large bytes, do not go with that person's erase (sentence 7: the adapter's bytes stay in the order's `gpu.output` row).
- `speaker-recognition`: `speaker.match` takes embedding vectors; this pack holds audio and no embedder, so "a clip that is not the person's own is not kept for them" (the brief's section 8) is not built (it would need an embedding operation of `asr.runtime` after ASR-N1).
- `voice`: its page gives no change to hear and no read of a session's audio: `asr.clip.keep` is the one door (NAMES-GAP[voice]).
