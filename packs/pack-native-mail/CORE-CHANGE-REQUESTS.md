# What `nativemail` needs of the core

`id | the signature or behaviour needed | why, in ten words | the sentence it blocks`

Known by the brief's ids (not filed again): G19 (the host of a declared request read from a Setting key: blocks
sentences 1, 2, 4, 5 and 7 over the wire), G27 (the class of a request read from a field of its body, the strictest
winning: sentences 1 and 7), G105 (a hosted mailbox's monthly cost: can wait).

NMAIL-LOOKUP-BODY | `LookUpFrame { method, path, query, headers, body: Vec<u8> }`, and `RequestFrame::look_up_request()` that keeps that body | JMAP asks every question, the read-back too, in a POST body | 2 (the Gate's own look-up of a make whose send ended unknown)
NMAIL-VALUE-AT-ROWS | `d.values.push(ValueBrought::at_rows_of(Name::new("delivery.pace"), RowsOf { kind: Name::new("identity.address"), field: "provider", equals: Value::Text("nativemail".into()) }, row))`: a value another pack's List key takes for the rows of one provider only (and a Check-in mode row brought the same way) | the pace of new addresses must not pace every address | 3
NMAIL-PATH-SLASH | a path with a final `/` taken by `secret::broker::plain_path` when the destination's own session advertised it (or a pack's declared rewrite of `/x/` to `/x` for one host) | the server's session may advertise `/jmap/`; the broker refuses it | 1, 2, 5, 7 over the wire (with G19, G27)
NMAIL-EFFECT-ANSWER | the far answer of an effect outside handed to the pack's own reading (a `read_effect_answer(operation, &FarAnswer) -> Sent | Failed(word)` beside `read_look_up`) | a JMAP set answers 200 with `notCreated`; a status cannot tell | 1, 2 (the old make read `created/mailbox/id`)
