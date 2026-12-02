# What `nativemail` needs of the core

`id | the signature or behaviour needed | why, in ten words | the sentence it blocks`

Known by the brief's ids (not filed again): G19 (the host of a declared request read from a Setting key: blocks
sentences 1, 2, 4, 5 and 7 over the wire), G27 (the class of a request read from a field of its body, the strictest
winning: sentences 1 and 7), G105 (a hosted mailbox's monthly cost: can wait).

NMAIL-LOOKUP-BODY | `LookUpFrame { method, path, query, headers, body: Vec<u8> }`, and `RequestFrame::look_up_request()` that keeps that body | JMAP asks every question, the read-back too, in a POST body | 2 (the Gate's own look-up of a make whose send ended unknown; this pack's `prove` does not need it)
NMAIL-VALUE-AT-ROWS | `d.values.push(ValueBrought::at_rows_of(Name::new("delivery.pace"), RowsOf { kind: Name::new("identity.address"), field: "provider", equals: Value::Text("nativemail".into()) }, row))`: a value another pack's List key takes for the rows of one provider only (and a Check-in mode row brought the same way) | the pace of new addresses must not pace every address | 3
NMAIL-PATH-SLASH | LIGHT. A path with a final `/` taken by `secret::broker::plain_path` when the destination's own session advertised it | bites only a server that routes the slashed path alone | none today: the server's release 0.16.0 routes `/jmap` and `/jmap/` alike, and this pack sends the path without the slash
NMAIL-EFFECT-ANSWER | the GATE'S OWN VERDICT on an effect outside follows the sending pack's reading of the far answer: a `read_effect_answer(operation, &FarAnswer) -> Sent | Failed(word)` the Gate asks before it records the send (`core-gate` `effect/step.rs`), so a 200 whose body says `notCreated` is recorded as failed, not as sent. `VerbDecl::on_outcome` already hands the pack the far answer AFTER the verdict; that is not the gap | a JMAP set answers 200 with `notCreated`; a status cannot tell | 2 (the old make read `created/mailbox/id`); the second make of two acts read as `address_taken` (MED 6)
