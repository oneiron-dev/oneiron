# Needs of the core (agent-health)

One line each: `id | the signature or behaviour needed | why, in ten words | which sentence it blocks`. Needs the brief
lists by their ids (G15, G76, G215, G2, G10, G1, G207, G118) are not filed again: see NOTES.md.

HEALTH-RANDOM | a random value handed to a body with its act (e.g. `ActContext::sample: u64`, drawn by the host, unforeseeable to the caller, kept with the act for a replay) | the audit's random part must be unforeseeable to the audited | sentence 4 (a found flaw weighed by the stamped rate of a random audit); the random part of sentence 3's draw | ANSWERED by the core's landing 70 (`core.act_random()`): the draw takes each seal's sample from the act's bytes and the seal's id
HEALTH-TRY-ROW | a kind for a try of Run's that a pack's kind may be `erased_with` / `goes_with`, and a read of the try's doer and lineage (part of G15 and G76) | a seal and its checks must go with their try | sentence 7 (an erase of a try reaches its seal and checks)
HEALTH-OWNER-ID | a body can name the vault's Owner as one asked (his id in the act's context, or an ask addressed to the Owner's role) | a concern must reach an Owner; the pack cannot name him | sentence 6 (a concern reaches an Owner as a question), also once `tasks` is in the build | ANSWERED by the core's landing 31 (`core.owners()`): a concern's card lists the Owners among those told
HEALTH-FIXED-RANDOM | the test set-up's `Build` hands the base host's `Opening::random` a fixed stand-in source | prove the rate's part through the base host, not only pure | none (the rate's part over many seals is proved on the pure `audit::sample_of` with fixed bytes)
