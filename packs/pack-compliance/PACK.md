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
- The pack sends nothing. Its pass is no approval: the sender's Grant, the stop and Check-in still decide.
