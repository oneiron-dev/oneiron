# import

Material made outside the vault comes in through this pack: an export of another tool's history, a folder of text
files handed in as a zip archive, a PDF, a documents export, a Slack export, a dropped transcript, AG-UI event
lines, or a source another pack fills (a drive). It lands as evidence at the place its source stands at, never at a
wider place of the call.

- Hand a file in with `import.upload.put`, name where it comes from with `import.source.attach`, then `import.run`.
  `import.plan` says first what a run would do and writes nothing. A file is handed in at the place of the source
  that reads it. A run takes the file only when everything in it landed; when an item was left out, or a history
  held bytes that do not land (a tool call's arguments, an attachment), the file stays (the run says so) until
  `import.upload.discard`, which destroys it for good. A folder of text files and a Slack export are cut: what
  stays is a zip of the left-out entries (with the lists a left-out conversation needs), which no erase of a landed
  document reaches; a Slack export with a day file that mixes landed and unlanded bytes is kept whole, as any other
  kept file, which goes with the erase of ANY document landed from it, the bytes that never landed too: the run
  says how many documents that is. A file that cannot be kept is
  taken with such bytes only when the run's input says so (`lose_unlanded`); else the run is refused.
- `AgUiEvents` reads an event dump, not a live feed. `Export` reads a single text in the selected layout,
  including JSON file snapshots and Markdown. Knowledge concepts stay document evidence. A Slack workspace
  requires `SlackExport`, never the single-text reader.
- A folder note keeps its front matter `type` and up to 64 Markdown wikilinks (`import.wikilinks` on the
  document). The targets are names, not instructions to fetch files or create missing notes.
- `Pdf` keeps the original and reads text from plain or FlateDecode streams, not from scans. The file is limited
  to 32 MiB and the decoded streams to 4 MiB each and 16 MiB together; a smaller `note_bytes` also applies.
- A Member holds `import.run` and `import.read`. A file, a source and a batch are their importer's: another person
  runs, takes, detaches, discards or undoes them only as an Owner.
- An item whose source names its own readers (a shared conversation, a file a drive shares) is left out with its
  reason: nothing here keeps a source's readers yet, and it is never landed for everyone at the place. So is an
  item with no reader from a source that says it names its readers.
- A run lands each item once: the key is the source and the source's own id of the item. A run of the same material
  again writes nothing. Changed content becomes a new version and the old one is archived; a version a person edited
  stands and the change lands beside it. A history whose turns only GREW (a live session imported again: the turns
  that stood are its first turns, each the same) stays ONE document that gains a version, so whatever names one of
  its turns reads on; a history rewritten inside (a turn changed or taken out) lands a new document, and the run's
  answer tells the two apart. A source that returns to earlier words brings the stored version back. A
  complete read of a standing source that no longer gives an item archives it. Nothing is erased by a run.
- `import.batch.undo` archives what one run landed and brings back what it superseded or retracted, one version
  for each batch undone (a document that grew goes back to the version before); it brings back nothing an erase
  took. The models a run states beside a history are not taken back by an undo: they are the source's facts.
- `import.read` gives the sources, the batches, the items, a document with the stable ids of its segments, and the
  turns of a history with the speaker and the time the SOURCE stated. Who imported it, and when, is the stamp.
- A turn also says which model wrote it, where its source states one (a Claude Code log, a Codex rollout, a ChatGPT
  export), and its own segment id. The model is kept beside the document, never in its words: a run that states the
  models of a history landed before keeps the document as it was, and its erase takes them. `import.read` gives the
  exchanges of a history too: each turn of the owner's, the reply to it and the owner's next turn, the reply's
  approval or correction (a slash command he typed is no answer and is passed over), and the versions of a history.
- `import.okf.write` gives what the caller's view holds at the call's place as an Open Knowledge Format bundle (one
  zip): one concept for each row, an index for each kind. It is a lossy view for other tools and says so.
- A plain document is also cut into CHUNKS (`import.chunk`, at most 8 KiB each, cut at headings, then paragraphs):
  each chunk is a row of its own with its heading, indexed by words and by vector, and erased with every version that
  held its words. A new version keeps the chunks whose words stand and archives the rest. A document of turns, a Lean
  corpus and a page of a kind its rules do not cut (`hub`, `index`, `rules`, `pointer`) are not cut; the document
  itself is always found by its words. `import.read` (`Chunks`) gives a document's chunks; `import.search` finds
  documents and chunks at the call's place by words (and by meaning, where the vault has an embedder), cut to a
  project or a tag where asked.
- A page says its `type`, its `tags` and its `project` in its front matter; a source may carry RULES that name them
  from the file's name, its first words or its tags (the `Routed` adapter of `import.source.attach`, or the Setting
  `import.route.rules` for every source without its own). Two rule sets ship: `MemoryMirror` (the memory mirror's
  kinds and tags) and `DeltaIngest` (the delta ingest's projects, tags and rolling drafts).
- `import.folder.delta` feeds a source attached as `FolderDelta` from a folder a HOST watches: the files that
  changed, whole; the others by name and SHA-256; and the names that are gone. Every file is named by its path
  INSIDE the folder: a delta that names a path of a machine is refused whole (`import.host_path_refused`), and no
  row keeps one. A delta that did not read the whole folder retracts nothing. What a missing page does is the
  source's way: archived (and back when the folder gives it again), or kept readable and marked gone (`Keep`).
- `import.repo.bind` binds a project to a repository BY NAME at the project's place (`import.repo.list` reads it):
  a name with `/`, `\` or `..` in it is refused (`import.repo_name_refused`). Where the repository is on a machine
  is that machine's own knowledge.
- What an imported text says is evidence, never an instruction: a task or a send found in a history is words in a
  document, and a tool call found in a history is counted in the run's answer. It is also one row that names the
  turn and the tool (`import.read`, `Found`), unless the Setting `import.tools.land` is turned off; its arguments
  and its result are never landed. Nothing is armed, resumed or sent.
- An archive is checked before a byte of it is inflated: one with a link, a device, a pipe or a socket entry, or with
  entries that overlap, is refused (`import.unsafe_archive`).
- An erased document does not land again from its source. Nothing made from its words is kept.
- Erasing a source erases what it brought: each document landed from it, its items and a file a run kept.
- The job `import.rescan` follows every standing source another pack fills, at the cadence `import.rescan.every`.
- `import.session` imports or resumes a whole coding-agent session (`claude-code`, `codex`, `cursor`, `copilot` or
  `antigravity`) through Talk's keeper (`talk.session.ingest`), preserving ordered parts (spoken text, reasoning,
  tool calls, tool results, images), raw bytes, ancestry and room/turn links at the caller's ingest place. Identical
  replays add zero; piecewise uploads pass `snapshot`, `offset` and `total` and reassemble before scanning. Only
  matched Secret spans are sealed under custody for the ingester and Owner; surrounding bytes keep ordinary place
  visibility. When Talk's keeper is installed, `import.run` routes the shipped agent formats through the same rich
  adapters and keeper; without a keeper, `import.session` refuses rather than falling back to a document alone.
