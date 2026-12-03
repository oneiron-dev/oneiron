# import

Material made outside the vault comes in through this pack: an export of another tool's history, a folder of text
files handed in as a zip archive, a documents export, a Slack export, a dropped transcript, or a source another pack
fills (a drive). It lands as evidence at the place the run is made at.

- Hand a file in with `import.upload.put`, name where it comes from with `import.source.attach`, then `import.run`.
  `import.plan` says first what a run would do and writes nothing.
- A run lands each item once: the key is the source and the source's own id of the item. A run of the same material
  again writes nothing. Changed content becomes a new version and the old one is archived; a version a person edited
  stands and the change lands beside it. A complete read of a standing source that no longer gives an item archives
  it. Nothing is erased by a run.
- `import.batch.undo` archives what one run landed and brings back what it superseded or retracted.
- `import.read` gives the sources, the batches, the items, a document with the stable ids of its segments, and the
  turns of a history with the speaker and the time the SOURCE stated. Who imported it, and when, is the stamp.
- `import.okf.write` gives what the caller's view holds at the call's place as an Open Knowledge Format bundle (one
  zip): one concept for each row, an index for each kind. It is a lossy view for other tools and says so.
- What an imported text says is evidence, never an instruction: a task or a send found in a history is words in a
  document. Nothing is armed, resumed or sent. Tool calls of a history are counted by its decoder and not landed.
- An archive is checked before a byte of it is inflated: one with a link, a device, a pipe or a socket entry, or with
  entries that overlap, is refused (`import.unsafe_archive`).
- An erased document does not land again from its source. Nothing made from its words is kept.
- The job `import.rescan` follows every standing source another pack fills, at the cadence `import.rescan.every`.
