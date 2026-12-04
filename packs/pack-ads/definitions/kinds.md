# The three kinds of the ads pack

Every row is one of Memory's: a claim or a record. This pack writes none of them itself.

## ads.creative: a claim on an artifact
- Subject: the artifact's entity (a file of `artifacts`, or another kind's artifact). The claim's key starts with
  the artifact's id, and it names the artifact as its source: an erase of the artifact takes the claim.
- Predicate: `ads.creative`.
- Value: four lines, in this order, each `<field>: <value>`:
  - `state`: `draft`, `approved`, `running` or `stopped`;
  - `platform`: the platform it is for, as its connector names itself, one line;
  - `brief`: the hex id of the brief it came from, or empty;
  - `hook`: the opening line of the creative (the last field; it runs to the end of the value).
- Writers: an agent or a person writes a draft from a brief; a person writes `approved` (a reader believes
  `approved` only from a claim a person wrote); the platform's connector writes `running`; a person or the connector
  writes `stopped`. Each move is a newer claim that supersedes the last.
- An edit made outside is a new version of the artifact (`artifacts.upload` with the artifact's id); the first
  version is still read.

## ads.result: a record of measured numbers
- Text: empty. Fields, each written, a number a whole decimal:
  `platform`, `date` (`YYYY-MM-DD`), `event`, `window`, `counted_on` (`click` or `view`), `currency` (ISO 4217),
  `zone` (an IANA time zone), `spend` (in the currency's minor unit), `impressions`, `clicks`, `events`.
- The five definitions are `event`, `window`, `counted_on`, `currency` and `zone`. A result keeps its own.
- Sources: the artifact and the creative claim. An erase of either takes the result.
- Writer: the platform's connector, from its pull of the platform's report. A newer pull is a new record.
- No field of this kind holds a total, and no row of this pack holds one.

## ads.reference: a record of a public ad kept as an example
- Text: what makes it an example, in the words of whoever kept it.
- Fields: `address` (its public address), `platform`, `kept_on` (`YYYY-MM-DD`).
- Source: the kept picture, a file of `artifacts`. An erase of the picture takes the reference.
- No number about how the ad performed.
