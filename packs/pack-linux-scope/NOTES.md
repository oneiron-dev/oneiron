# pack-linux-scope: notes

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: A repeat launch under the same key while an effect is pending sends nothing to the host. Guard: `tests::a_repeat_launch_under_the_same_key_while_an_effect_is_pending_sends_nothing_to_the_host`. Break: in `src/body.rs`, `already_requested`, `let waits = matches!(self, Self::Launch | Self::Forget) || pending.operation == *operation || (self == Self::Stop && pending.operation == FORCED_STOP);` becomes `let waits = self == Self::Stop && pending.operation == FORCED_STOP;`.
