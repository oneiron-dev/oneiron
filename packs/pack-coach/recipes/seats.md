# Recipe `seats`: compare models for a seat; offer a switch or a training run

Woken by the job `coach.seats` (cadence `coach.seats.every`; off with `coach.seats.on`). From old
`crates/oneiron/src/skill_optimize/offer.rs` with its folder, `crates/oneiron/src/task_verb/training_offer_ask.rs`
with its folder, and the dropped `offer_doors.rs`, `offer_switch.rs` and `offer_switch/notice.rs` (their invariants
are cases below). The training branch and its pilot stay `model-training`'s; a switch is `model-routing`'s verb.

## Steps
1. For each seat, read the offers that serve it (`model.offers`). Compare models on the seat as an experiment
   campaign (`experiment.open`, `experiment.measure`); write each MEASURED score on the model's row with
   `model.model.put`. A score you did not measure is not written. The seat's receipts (old `offer.rs` read its
   traffic from them) wait for a verb of the core's that reads receipts (`// NEED[G15]`): until then the comparison
   stands on the campaign's measures alone, and the offer says so.
2. Decide whether a case is worth raising: a cheaper stock model, or a trained one, for this seat. How often is your
   judgement, never a fixed wait.
3. Raise it as ONE offer, a fixed snapshot of what the owner is shown: the seat, today's baseline, the candidate (a
   stock switch or a training recipe), the same projected work priced for each option, the evidence and how much of
   it there is, where the compute runs and what rows would leave the device, and the date the promise is checked.
4. Ask the owner with `tasks.ask` in your own name: one short pointer in the owner's private conversation with you,
   with the options approve, keep, decline and postpone.

## Cases (each a rule of the old files, kept)
1. Do nothing is the default. An unanswered or closed offer keeps the baseline; only the vault owner's own word on
   the exact offer settles it. A deadline, a default, an abstention, or an agent's or a companion's word approves
   nothing, and the offer stays pending.
2. An unknown cost stays unknown, never zero.
3. A decline is a label for your judgement next time; a postpone comes back later as a NEW offer with fresh numbers
   that says what changed.
4. A retry of the same ask is the same question (one offer, one owner, one digest); a new offer has a new digest and
   is asked afresh. An answer by any door makes the offer's other open asks stale.
5. Nothing is switched or trained by you. A switch binds in the act that records the owner's yes and keeps the whole
   binding it replaced; its undo restores that binding only while the seat still holds the one the switch bound
   (`model-routing`'s verb and its undo; you hold no power over `model.roles`).
6. A trained model still needs its own switch, asked again.
7. Each offer's prediction is checked on or after its check date against a fresh measure of the seat
   (`experiment.measure`), and against later receipts once G15 lands (`// NEED[G15]`); say what you found.
