# Needs of the core (pack `git`): id | the signature or behaviour needed | why, in ten words | which sentence it blocks

GITB-N1 | a write verb reaches a declared guarded effect for ONE call, by its body's answer (e.g. `Answer::reaching(effect)`), judged by the Gate before the batch applies | only a forced or deleting move of a protected ref asks | 8, its relaxed form (today `git.push.force` asks at every call, for any ref: stricter, CHOICE[GIT-10])
GITB-N2 | `ActContext` (or `CoreCalls`) names the machine the act runs on | refs are written on the origin machine only | 9 (first half; with G86)

Known by id, not filed again: G3, G32 (the brief's NEW: a host that starts an organ), G16, G38, G7, G97, G86, G20, G13,
G80, G2, G1, MARK (`KeyDecl::risky()` stands now: not a need). CODEH-N9 (filed by `code`: a fingerprint salted for one
vault): a ref row's key is a plain fingerprint of the ref's name, which outlives the row's erase in the erase mark and
the receipt lines and lets a guesser test a common name.

## M3 piece 3, a worktree through the bridge (row m3-git-bridge-core-needs, read on rebuild: the pack stands there as
## landed in batch 144, 0.1.0; its NOTES.md and the lead's state say its next run waits on G32 or G3)
The two core needs of a seat's worktree and its commit on the branch, one line each:
- NEED 1 (G32 as the head now stands): the bridge runs stock git on the machine. BUILT in 0.2.0: `git.worktree` sends one
  run through the host's process port `program.process` (the port pack `program` offers and the host fills; a seat's git
  runs confined), the making is kept and read by `git.worktree.read`; `oneiron` links the pack. A commit in the worktree is
  on its branch in the repository. Check: tools/m3/git_bridge.sh (worktree_made, commit_on_branch, refused_without_grant).
- NEED 2 (G3): a push that carries its git objects (a pack's bytes) into the vault, so the vault's own ref rows
  (`git.refs`, `git.push`) and a second machine follow the worktree's branch. NOT BUILT: the check's line vault_ref is UNRUN.
GITB-N1 and GITB-N2 above stand as they were: no step of the worktree needs them.
