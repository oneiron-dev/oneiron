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

Several edits in one call land together as one change, or none does. The answer says where each text landed
(`landed`: a span of the text at the version `after`) and what it took out: to take an edit back, make an anchor
over each landed span at `after` and replace it by what was taken out, in one call, the last span first.

## A change that waits

- `documents.fork` opens a fork at a version; `documents.edit` writes on the fork; the head is not touched.
- `documents.rewrite` is a declared rewrite: always a fork. The head moves to it only by a switch.
- `documents.write_whole` takes a whole new text: the smallest change is made on the head; when the Setting
  `documents.diff.wait` is 0 the whole text is kept as a rewrite fork instead, and the answer names the verb that
  takes that fork back (`documents.withdraw`).
- `documents.accept` settles a fork by merge (the head keeps every edit made on it since the fork) or by switch
  (only while the head is still the fork's base; otherwise `documents.base_moved`, and a merge still works).
  Without the power to accept, the call waits and a person is asked. One accept brings ONE fork into the head:
  an accept of a proposal that would bring in more answers `documents.one_fork_in_an_accept`; accept its forks
  one by one, or name a reject for all but one.
- `documents.reject` and `documents.withdraw` archive a fork; `documents.reopen` opens it again. Nothing is deleted.
  Whoever reopened a fork takes that back with `documents.withdraw`: the fork is archived again as it was.
- `documents.undo_accept` puts the head back once, while the accepted version is still the head.

## A document with a layout

Some documents have blocks beside their text: a tree of sections, a list of slides, the cells of a sheet. The pack that
owns the entity says which; the verbs are the same, and the blocks are of the same line as the text.

- `documents.read` with `Layout` gives every block of a line with its text, and the pin of both (`at`): read at it
  again and it reads the same.
- `documents.edit` takes changes of the blocks beside its edits: insert, move, remove, set a cell, write a block's
  text, mark a span. All land together or none does. Write a block's whole new text: only what differs is changed, so
  what another writer changes in the same block stands too.
- A fork has the blocks of the head as they stood when it was opened. What is changed on it stays on it until an
  accept, which brings both in. `documents.accept` with `ForkAt` settles exactly the version you read.
- To take a change of blocks back, send `TakeBack` with the two cuts the answer named. A block that was removed comes
  back under a new id.

## A text a pack ships

A pack ships the texts it works with: an instruction it sends to a model, a list it screens by. This vault can have its
own version of one. Name the text by its pack and the path the pack declares it under, as in
`{"pack": "dreamer", "path": "programs/pass.md"}`; you need no id.

- `documents.read` with `File` gives the words in force, says which fork they come from, and lists the changed files that
  wait.
- `documents.edit` with `file` and `replace` changes them: each change is a quote that stands in the text exactly once,
  and the words to put there. The first change opens the vault's own fork, which is in force from then on; every later
  one is an edit of that fork.
- `documents.fork` with `file` opens a fork without a change. Where a fork is in force, the new one waits beside it.
- When an upgrade of the pack brings other words, your fork stays in force. The change waits as a fork of its own, and an
  Owner is asked: `documents.accept` brings it into your fork and keeps your lines, `documents.reject` leaves your fork
  as it is.
- `documents.withdraw` of the fork in force puts the shipped text in force again.
- Some lists are the Owners' alone. What anyone else changes of one waits until an Owner accepts it.
