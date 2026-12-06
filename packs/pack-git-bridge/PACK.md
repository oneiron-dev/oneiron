# The pack `git` (crate `pack-git-bridge`)

What a stock git peer reads and writes: refs are rows and git objects are large bytes, so a push is one commit of the
Gate and the vault's history stays readable with no git file.

This build declares seven verbs:
- `git.refs` (read): the origin and the refs of a repository, as far as the caller is shown the repository.
- `git.push` (write): the creates of one push, whole or not at all. It names the origin number it expects; a new id
  must already be here (a ref tip or a kept commit). A move of a standing ref or a delete is refused
  `git.needs_push_force`.
- `git.push.force` (write): any moves of one push, a rewrite or a delete among them; each move names the ref's id it
  expects to find. It reaches the core's guarded effect on a protected ref, so it asks at every call.
- `git.origin.move` (write, the Owner's direct call only): the repository's origin moves to a machine; its number
  grows by one.
- `git.lfs.put` (write): one large file's bytes, refused `git.lfs_digest_differs` unless their length and SHA-256
  are what the pointer claims; `git.lfs.get` (read) gives a stretch back; `git.lfs.verify` (read) says whether a file
  with that id and size is here.

No role preset holds any of them. Clone, fetch, push with a pack, git's own HTTP paths, export, import and the mirror wait for
the core (NOTES.md, "What is not done").
