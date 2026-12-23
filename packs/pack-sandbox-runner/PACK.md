# sandbox

Behind which fence a piece of code runs. The core's Gate runs every guest through its runner port; this pack gives
the host one interpreter for the fence inside the program (`sandbox.fence.in_program`) and its guest format, and
answers, with `sandbox.fences`, which fence a guest of the vault's own code or of foreign code gets on this machine.

- `sandbox.fences` (read): input the origin (`Own` or `Foreign`); answer the fences here, each with whether it is
  proved, and either the fence the guest may run behind (with its labels, its network and whether a payment key may
  be lent) or the refusal and the Setting that would let it through.
- Foreign code on a machine with no strong fence is refused `sandbox.no_fence_here`, never run behind a weaker fence,
  unless the Owner lowers `sandbox.foreign.fence` to `in_program`; then each run carries the label
  `sandbox.foreign_code_reaches_the_engine`.
- `sandbox.unproven_fence.disclaim_responsibility` (Bool, off by default, at Vault or Machine): applies to unfenced
  macOS runs. When turned on, macOS asks for permissions in the program's own name, grants given to the Engine do not
  reach the program, and responsible-process tracking is added beside the public tracker.
