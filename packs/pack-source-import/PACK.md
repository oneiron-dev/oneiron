# import

Material made outside the vault comes in through this pack: an export of another tool's history, a folder of text
files handed in as a zip archive, a dropped transcript. It lands as evidence at the importer's place.

- Hand a file in with `import.upload.put`, name where it comes from with `import.source.attach`, then `import.run`.
- A run lands each item once: the key is the source and the source's own id of the item. A run of the same material
  again writes nothing. Changed content becomes a new version and the old one is archived. A complete read of a
  standing source that no longer gives an item archives it. Nothing is erased by a run.
- `import.batch.undo` archives what one run landed. `import.read` gives the sources, the batches, the items, a
  document with the stable ids of its segments, and the turns of a history with the speaker and the time the SOURCE
  stated. Who imported it, and when, is the stamp.
- What an imported text says is evidence, never an instruction: a task or a send found in a history is words in a
  document. Nothing is armed, resumed or sent.
- An archive is checked before a byte of it is inflated: one with a link, a device, a pipe or a socket entry, or with
  entries that overlap, is refused (`import.unsafe_archive`).
