# Needs of the core (`id | the signature or behaviour needed | why, in ten words | the sentence it blocks`)

Known by their ids and not filed again: G103 and MW-1 (a filler's frame carries no amount), RP-1 (a failed send says
whether it left, and the far status).

COMPUTE-N4, with G103 | an intent of an effect outside that nobody waits for carries `not_after`, and the core never sends it for the first time at or after that moment, telling `Failed` with a word of its own | a queued create may leave after the offer it stands on | "a create leaves before `min(offer.expires, offer.latest_accept)` or never", and "an end leaves before its `not_after`"
COMPUTE-N5 | `read_look_up` is also given the request the intent was frozen with | the list has no filter, the reader knows no key | "a create whose reply was lost is accepted by the core's own question": until then `look_up` alone finds it
