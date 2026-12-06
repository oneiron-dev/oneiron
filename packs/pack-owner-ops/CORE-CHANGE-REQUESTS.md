# Core change requests of pack-owner-ops

`id | the signature or behaviour needed | why | which sentence it blocks`

OPS-MARK-READ | `setting.read` and `setting.list` answer a key's mark in force (risky or normal) beside its value, or a verb of its own reads it | an agent cannot tell the Owner which keys are risky | sentence 4 (the agent proposes to relax a RISKY Setting: today it learns the mark only from a refusal)

What its gate waits for besides is known by an id and is not filed again:
- G14: a file of one pack read by another (the pack `skills` reading this pack's `skills/<name>/SKILL.md`). Today
  no door of the Gate serves a pack's declared file (`core/core-pack/src/files.rs`: `file_in_force` and `serve` have
  no caller outside that crate's tests), and an install hands the vault the path, the hash and the length of each
  file, not its bytes.
- The pack `skills` itself is not in the workspace yet: the gate's sentences 2 to 7 name it or a note made with it.
