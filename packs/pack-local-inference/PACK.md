# local: models that run on this machine

This pack runs pinned model weights on a machine of the vault, in one supervised process per machine (an organ).
It answers the port `model.slot` for the kinds of call that machine can serve (embed, tag, rerank, score, generate,
transcribe, speak) when `model-routing` sends a call to an offer whose provider has no host.

- `local.status` shows which models are wanted, present or failed on this machine.
- `local.weights.want` pins a model on this machine: a repository of the hub at one commit, every file by its
  SHA-256 and length, and its licence file. The licence is the one the model's card declares at that commit, read
  before anything is written. A licence that asks a decision (conditional), one that allows no use for money, one
  not known, or a card that names none, is shown in one line first and taken on the person's yes. One pin a model on
  a machine; a want of weights already present changes nothing.
- `local.weights.fetch` is the job the want arms: it fetches each pinned file with one GET and checks its length and
  hash; the model is present only when every file matched, and a wrong byte ends in `local.hash_mismatch`.
- `local.weights.drop` frees the disk and takes the row away; its answer is the want that brings the same files back.
  A member reads status; want and drop are the Owner's for now.

A call this machine cannot serve now (the process starting, no room, weights not present) is answered as a failure
that lets the walk try the next offer. A call served here costs nothing and sends nothing outside the vault.
