# compliance

Rows of outreach law, and the judgement of a send against them before it leaves.

- A row says what one place of law (`UK`, `EU`, `EU/DE`) asks of one channel (`email`, `linkedin`, or `*`): a lawful
  basis, the sender's identity, a postal address, a way out, a commercial marking, records, or how the address
  entered the list. Every row of the receiver's place, of its parents and of the channel must pass: the strictest
  wins. A receiver of unknown place is judged by the rows of `compliance.strict_place`.
- `compliance.judge` gives the verdict for receivers, a channel and the sender's facts, and names each row that
  decided it. A stale row (older than `compliance.verified_max_age_secs`) asks; it does not refuse.
- `compliance.rules.tighten` puts rows that are stricter or only refreshed; a looser row goes through
  `compliance.rules.loosen`, which an Owner is asked for. `compliance.rules.verify` records that a person checked rows
  against their source.
- The shipped rows (`seed_v1.json`, 31 rows) are a starting position drawn from primary sources on their
  verification date. They are NOT legal advice and do not cover every place, channel or kind of message.
- What decides a send is the row in force (`compliance.rule_in_force`), which only this pack's verbs write. A rule's
  words (requirement, penalty note, source) are a record of Memory's: archive, delete or erase it and the rule stays
  in force, judged as before, with its words marked as not shown by `compliance.rules.read`. To take a rule's words
  out whole, erase its first record. Rows at a place and at every wider place bind together: the strictest wins.
- The pack sends nothing: no code of it calls a send. Its own Grant names `mail.message.send` only because the core
  runs a hook that may stop an act only for an act its pack's own Grant reaches. Its pass is no approval: the
  sender's Grant, the stop and Check-in still decide.
