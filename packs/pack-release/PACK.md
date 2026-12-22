# release: one checked filing, one decision that it is ready

Install `release` explicitly. Linking it leaves every vault as it was until the Owner installs it. Installing it
gives nobody a power and requires nothing until the Owner configures a place.

`ready` is a row in this vault. It sends nothing, posts nothing and opens no door to the outside. Whoever sends the
thing later does so under their own verb and their own approval.

## Verbs (each is the power a Grant names, at the exact place)
- `release.file`: a trusted checker files a `manifest` and its `verdict` for one request. Every filing makes a new
  `revision` and becomes the current one. Answers `{request, revision}`.
- `release.read`: `{request}` gives the current filing at this place: the manifest, the verdict, the part names
  required when it was filed, who filed it and when, and `ready_by` (null until it is ready). The caller also needs
  `memory.read` there; without it the filing reads as missing.
- `release.publish`: `{request, revision}`, both, exactly as filed. The person named as `publisher` decides, for
  themselves. Answers the same pair, and its receipt ends in `release.ready`. It cannot be undone, so a person whom
  no role or mode row lets go is asked about first.

## The manifest
`request`, `asker` and `publisher` are ids. `under` lists the exact Grant ids, in order, that the decision will
stand on, as a receipt shows them; an empty list means none, not any. `source`, `target`, `audience` and `payload`
are digests of frozen bytes: 64 lowercase hex digits, never a path or an address. `parts` are named digests; a name
uses `a-z`, `0-9`, `_` and `-`, once each. `verdict` is `{manifest, result}`: the digest of the manifest the checker
judged, and `Clean`, `Hit` or `Unknown`. No text of a scan and no words of a person belong in a filing.

## What a place requires
The risky vault setting `release.required` maps a place to the part names it requires. Only the Owner, or someone
with an Owner Grant naming the key, can change it. The place is `world:facet:relationship:project`, each id in full
lowercase hex and `*` for a whole axis. `*` is that whole axis itself: nothing is inherited by a narrower place.

    {"key": "release.required", "place": "Vault",
     "value": {"Map": {"<world>:*:*:*": {"List": [{"Text": "scan"}, {"Text": "owner-card"}]}}}}

A place with no entry accepts no filing and no decision. An empty list requires no named part; it still requires a
clean verdict about exactly this manifest.

## A yes does not replace the evidence
When a held `release.publish` is approved, everything is checked again on the rows as they are then.

| Word | What to do |
| --- | --- |
| `release.stale` | The filing or the requirements changed since. Read the current revision, or file again. |
| `release.missing` | No filing is visible at this exact place. Check the request, the place and your Grant. |
| `release.closed` | The request is already ready. Use a new request. |
| `release.publisher` | Only the person the manifest names decides, for themselves. |
| `release.policy` | The Owner has not configured `release.required` for this place. |
| `release.parts` | A required part is not in the filing. File again with all of them. |
| `release.verdict` | No clean verdict covers this manifest. Review the check and file again. |
| `release.invalid` | The input or the evidence is malformed. |
| `gate.power_ended` | The decision would stand on other Grants than the manifest names. File again with the right ones. |

## Erasing
Erasing a filing's record takes the whole filing with it, also with the pack switched off. What stays for its
request is a fence of two ids (the revision, and who made it ready), so an erased request cannot be decided twice.
