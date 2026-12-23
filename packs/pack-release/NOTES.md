# pack-release: notes

The seconds of a check and of the tests are not measured: builds waited in a queue on the builders' machine.

## What it declares
Name `release`, version 0.2.0, a compiled body, `PACK.md` as its one file.
- Verbs: `release.file` and `release.publish` (writes), `release.read` (a read). Each is its own power.
- Forms: `release.form.filing`, `.pair`, `.lookup`, `.inspection`. Kinds: `release.record`, `.detail`, `.head`.
- Key: `release.required`, risky, at the vault. Effect: `release.rows`, not guarded. Purpose: `release.record_origin`.
- Words: the receipt word `release.ready`, and the eight refusals of `src/lib.rs`.
- No job, hook, heard kind, port, outside request, Grant of its own or role preset.

## Choices
- `release.publish` is reversible work by class (it changes one row of the vault and sends nothing) and says
  `OneWay`, because no verb takes ready back. So Check-in asks before a person who has no role and no mode row. A
  person whose ROLE lets reversible work go is NOT asked, whatever the undo says: give the publisher the power by
  name, with no role, or write a mode row that asks.
- The four form names are this crate's: neither the row as handed over nor the tree gave them.
- The body reads the whole of a form and refuses bytes after it. Postcard alone would ignore them.

## The gate
| Sentence | Test |
| --- | --- |
| linked after every earlier pack, inert before the install, four forms at the door, only the Owner configures; a yes about a revision or a request never filed makes nothing ready | `installed_forms_and_setting` (Home) |
| one yes, one applied receipt, the same answer told again after a restart, no room turn and no request outside | `one_ready_across_restart` (Home) |
| a yes does not cover a refile, a changed requirement, a hit, a missing part or other Grants | `yes_does_not_replace_evidence` (Home) |
| the decision stands on exactly the Grants the manifest names, in order; none named is none | `a_decision_stands_on_exactly_the_filed_grants` |
| a request alone decides nothing | `a_request_alone_or_a_form_with_more_after_it_decides_nothing` |
| an erase reaches the filing with the body switched off | `an_erase_reaches_a_ready_filing_with_the_body_switched_off` |
| a vault that holds the first of the two declarations that went out as 0.1.0 is at the shipped version after one open, and decides what was filed before | `a_vault_from_before_moves_to_the_shipped_version_at_its_next_open` |

## What stays after an erase
`release.head` for the request: the revision's id and who made it ready. It holds no digest and no name. It stays so
that an erased request cannot be decided a second time.

## Home's link order
This pack is linked after `keepsake`, so that no earlier link moves. `hosts/home/tests/link_pack_keepsake.rs` checks
that `keepsake` stands right after every pack linked before it, not that it is the last link (ruled for this row).
