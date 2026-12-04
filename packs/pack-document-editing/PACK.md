# documents: how a change gets into a document

Every entity whose content is edited has a text document in the core. This pack is how a change gets into that
document without wiping someone else's change.

## How to name a span

Never name a place by a number you counted yourself. Ask `documents.anchor` to MAKE an anchor for the span you
read (`start..end` in characters of the text `documents.read` gave you, at the version it gave you). The anchor
holds the version, two cursors that follow the text through every later edit, the quoted text and its hash.
Keep the anchor; send it back with your edit.

## The three edits (`documents.edit`)

- Replace the quoted span: lands only while the span still reads its quote; otherwise the answer is
  `documents.anchor_detached` and you still hold the original quote in your anchor: read again and decide.
- Insert after the anchor.
- Append to the section the anchor spans.

Several edits in one call land together as one change, or none does.

## A change that waits

- `documents.fork` opens a fork at a version; `documents.edit` writes on the fork; the head is not touched.
- `documents.rewrite` is a declared rewrite: always a fork. The head moves to it only by a switch.
- `documents.write_whole` takes a whole new text: the smallest change is made on the head; when the Setting
  `documents.diff.wait` is 0 the whole text is kept as a rewrite fork instead.
- `documents.accept` settles a fork by merge (the head keeps every edit made on it since the fork) or by switch
  (only while the head is still the fork's base; otherwise `documents.base_moved`, and a merge still works).
  Without the power to accept, the call waits and a person is asked.
- `documents.reject` and `documents.withdraw` archive a fork; `documents.reopen` opens it again. Nothing is deleted.
- `documents.undo_accept` puts the head back once, while the accepted version is still the head.
