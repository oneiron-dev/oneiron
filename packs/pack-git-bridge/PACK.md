# The pack `git` (crate `pack-git-bridge`)

What a stock git peer reads and writes: refs are rows and git objects are large bytes, so a push is one commit of the
Gate and the vault's history stays readable with no git file.

This build declares four verbs:
- `git.refs` (read): the origin and the refs of a repository, as far as the caller is shown the repository.
- `git.push` (write): the ref moves of one push, whole or not at all. It names the origin number it expects; a move
  names the ref's id it expects to find; a new id must already be here (a ref tip or a kept commit).
- `git.origin.move` (write, given by name): the repository's origin moves to a machine; its number grows by one.
- `git.keep` (write, given by name): a commit the vault still needs is kept.

No role preset holds any of them. Clone, fetch, push with a pack, large files, export, import and the mirror wait for
the core (NOTES.md, "What is not done").
