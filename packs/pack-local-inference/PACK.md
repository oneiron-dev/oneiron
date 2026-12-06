# local: models that run on this machine

This pack runs pinned model weights on a machine of the vault, in one supervised process per machine (an organ).
It answers the port `model.slot` for the kinds of call that machine can serve (embed, tag, rerank, score, generate,
transcribe, speak) when `model-routing` sends a call to an offer whose provider has no host.

- `local.status` shows which models are wanted, present or failed on this machine.
- `local.weights.want` pins a model on this machine: a repository of the hub at one commit, every file by its
  SHA-256 and length, and its licence. A licence that asks a decision (conditional), or one that allows no use for
  money or is not known, is shown in one line first and taken on the person's yes.
- `local.weights.fetch` is the job the want arms: it fetches each pinned file with one GET and checks its length and
  hash; the model is present only when every file matched, and a wrong byte ends in `local.hash_mismatch`.
- `local.weights.drop` frees the disk and takes the row away; a want brings the same files back.

A call this machine cannot serve now (the process starting, no room, weights not present) is answered as a failure
that lets the walk try the next offer. A call served here costs nothing and sends nothing outside the vault.
