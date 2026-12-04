# The three kinds of the ads pack

Every row is one of Memory's: a claim or a record. This pack writes none of them itself. The two records can be
put today with the core's `memory.put_record` by whoever holds Memory's write at the place; the claim cannot yet
(a pack's Claim kind is that pack's to state, and this pack has no body: CORE-WRITES-PACK-ROWS).

## ads.creative: a claim on an artifact
- Subject: the artifact's entity (a file of `artifacts`, or another kind's artifact). The claim's key starts with
  the artifact's id, and it names the artifact as its source: an erase of the artifact takes the claim.
- Predicate: `ads.creative`.
- Value: four lines, in this order, each `<field>: <value>`:
  - `state`: `draft`, `approved`, `running` or `stopped`;
  - `platform`: the platform it is for, as its connector names itself, one line;
  - `brief`: the hex id of the brief it came from, or empty;
  - `hook`: the opening line of the creative (the last field; it runs to the end of the value).
- Writers: an agent or a person writes a draft from a brief; a person writes `approved`; the platform's connector
  writes `running`; a person or the connector writes `stopped`. Each move is a newer claim that supersedes the last.
- CHOICE ADS-5 (data is not proof): a reader believes the state `approved` only from a claim whose stored `Writer`
  class is `Human`, the class Memory stored from the Gate's proof, never a word of the value. Every other state is
  believed from any writer the core admitted. (The design's other reading, Memory's accept of a draft, is the same
  rule kept by Memory.) No code of this pack keeps the rule: it has no body; the later read keeps it.
- An edit made outside is a new version of the artifact (`artifacts.upload` with the artifact's id); the first
  version is still read.

## ads.result: a record of measured numbers
- Text: empty. Fields, each written, a number a whole decimal:
  `platform`, `date` (`YYYY-MM-DD`), `event`, `window`, `counted_on` (`click` or `view`), `currency` (ISO 4217),
  `zone` (an IANA time zone), `spend` (in the currency's minor unit), `impressions`, `clicks`, `events`.
- The five definitions are `event`, `window`, `counted_on`, `currency` and `zone`. A result keeps its own.
- Sources, a duty of the writer: `written_from` names the artifact's row key and the creative claim's key (the
  artifact's alone while no creative claim can be written). An erase of either then takes the result in its own
  commit; a result that does not name the artifact is not reached by the artifact's erase.
- Writer: meant to be the platform's connector, from its pull of the platform's report; a newer pull is a new
  record. NOTHING GUARDS THIS TODAY (ADS-RESULT-WRITER): whoever holds Memory's write at the place can put a result,
  with any numbers. A row stores its writer's id and class, and the class is one of `Human`, `Agent`, `Outside`,
  `Core` and `Machine`; a pack or a machine acting as itself is stored as `Outside`. The comparison leaves out a
  result whose stored writer is `Human` or `Agent`; among the others today's store cannot tell the platform's
  connector from another pack or a machine: that guard is the core's writer admission for a kind (G139), and until
  it lands a result is believed no further than its writer's class goes.
- No field of this kind holds a total, and no row of this pack holds one.
- ADS-I1, the rule of a total (kept by the later read `ads.compare` and stated by the skill `ads-comparison`): results
  may be added up only when each carries all five definitions, none empty, and every one matches across all of
  them. One definition missing or differing forbids the total, whatever the platforms; two empty currencies are not
  one currency; no results give no total.

## ads.reference: a record of a public ad kept as an example
- Text: what makes it an example, in the words of whoever kept it.
- Fields: `address` (its public address), `platform`, `kept_on` (`YYYY-MM-DD`). These three and no other.
- Source: the kept picture, a file of `artifacts`. An erase of the picture takes the reference.
- CHOICE ADS-4: no number about how the ad performed: none of `spend`, `impressions`, `clicks`, `events`.
