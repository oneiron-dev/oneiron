# What this pack needs of the core

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

## Filed by this build

- TOOLS-N1 | a verb's money quote read from a row of the pack (`Quote::Row { kind, field }` or the body naming the amount before the hold), beside `Quote::Setting` and `Quote::Input` | the tool's stated price must not be the caller's word | sentence 9 (a tool with a stated price holds that price on the payer's line before the request)
- TOOLS-N2 | `CoreCalls::secret_shaped(&self, text: &str) -> bool`: the core's own secret-shape scan, callable by a body on text it screens | the screen's eighth rule is the core's one scan | sentence 5 in part (old pull request 8916: a tool whose schema holds a secret-shaped string is flagged; today that rule is not applied, the other seven are)
- TOOLS-N4 | `RequestFrame` names the scheme and the port of its destination (or a route the Owner made, validated against the host's) | a server the Owner typed with a port is reached | none of the gate (an address with another scheme or an explicit port is refused at registration today)
- TOOLS-N5 | `FarAnswer` hands a body `mcp-session-id` and the issuer part of a 401's `www-authenticate` challenge (its `resource_metadata` address, no token) | a tool server's session and a changed issuer are read | none of the gate (the MCP lifecycle and the hold of a changed issuer; both also need G19, and the issuer's binding G124)
- TOOLS-N6 | a value of a RISKY key at a row of a plain kind (G80) written as the Owner's signed change and kept on every machine | per-server values of three risky keys | none of the gate (the brief names "vault, server" for `tools.call.unqualified`, `tools.destructive.preview`, `tools.refresh.every_s`; core-setting's row.rs says a value at a row of a plain kind is never signed and stays on the machine it was set on, so the keys stay at the vault)
- TOOLS-N3 | a Setting of the core that holds the bound of every screened text (16,384 bytes today), readable by a pack's body | old pull request 8905: one bound for every screened text | none (the pack uses the same number as a field of its own bounds; sentence 5 passes)
- TOOLS-N7 | `core_pack_api` names the Gate's path rule of a declared outside request (`core-secret` broker `path_matches`), with a segment `*<end>` (one segment ending in a literal, `*:batchUpdate`) | one fit rule, held shapes no wider than requests | none of the gate directly: a module's own request table must declare a wider row than the shape it describes (`/v4/spreadsheets/*:batchUpdate` cannot be declared), so the Gate lets through more than the hub admits
- TOOLS-N8 | a Record of Memory's that goes with the erase of a row of the pack's own plain table: `put_record` with such a row in `written_from`, or `CoreCalls::bind_goes_with` (landing 79) made for a Record of the pack's kind | the qualification receipt as evidence, erased with its server | none of the gate: the receipt stays a plain table keyed under its server, which sentence 7 erases today (tried in this run: `memory.source_not_memory`; the bind answers `memory.move_not_made` until the Gate's half lands) | MET (after landing 92): `put_record_in_batch` from the pack's own plain row; sentence 7 PASSED

## Known by the brief's ids (not filed again)

- G19 | a request whose host is a row made at admission, with an outcome entry of the pack for its effect | sentences 1, 3, 8, 9. The pack's table now holds READ rows at the bound login's destination (the Gate's marker `RequestShape::BOUND_LOGIN_DESTINATION`); a tool server's write is a `POST` of the same shape as its read, so the table cannot keep it apart. So the PACK refuses: every write, send and destructive call ends `tools.outcome_not_taken` before it is journalled, until an outcome entry can take what became of it
- G6 | one answer for a named list of core writes | sentences 1 and 3: the slate's one yes does not run `tools.admit`; a second call admits what the accepted slate names
- G92 | the preview of a held call rendered by the body over the caller's view | sentence 1 (the delete's preview names what it would delete)
- G8 | a server as an outside party with a ceiling on the class of data it is shown | sentence 8 (a call from a run that read a row above the tool's ceiling). Until then the PACK refuses every call of a tool whose ceiling would bind (below `Header`): `tools.ceiling_not_enforced`
- G27 | the class of `tools.call` read from the tool's row | none: three verbs, one for each class (`CHOICE[call-class]`)
- G124 | the binding of a login names its issuer | none of the gate; the hold of a changed issuer is not built
- G5 | a login lent as a session into a fenced child process | none of the gate; a child-process server is not built
- the trial's CR-connectors-1 | a Grant's power and a Check-in mode row that name one tool | sentence 1 in part: a slate row's mode "always ask" or "ask when unsure", and the ask of its class that a row with no mode keeps, cannot be applied to a call of that one tool. Until then the PACK calls only a tool whose row says "always allow" and refuses every other: `tools.mode_not_honoured`
- the trial's CR-connectors-3 | a repeat of a call after its outcome answers in the verb's output form | none of the gate

## Built by the core since the brief (checked against the guide)

- G1 (a port between packs): used; `tools.module` with a filler named by the server's row.
- G7 (the answer of a read outside inside the act): used by `tools.call.read` and the listing of a tool server; no door reaches a reply: the pack makes no call whose ceiling it cannot enforce (G8), and the fixture's tools are below `Header`.
- G81 (a job armed for one row): used; `tools.refresh.due` for one server.
- G80 (a Setting at a row): NOT used; the keys sit at the vault (see NOTES, "not done").
- MARK (`KeyDecl::risky()`): used; three risky keys.
