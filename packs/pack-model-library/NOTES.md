# pack-model-library: notes

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: Only the owner's own direct call, never a body nested in the owner's act, may retarget or remove the lead's protections in a catalogue revision. Guard: `tests::an_inner_call_cannot_write_an_owner_take_even_when_the_owner_started_the_call`. Break: in `src/catalogue.rs`, `call`, `let owner = cx.actor_is_owner(&core.owners()?) && direct;` becomes `let owner = cx.actor_is_owner(&core.owners()?);`.
- **cash leaves**: The sum of proposed sizes in a library plan must be at most the Owner's library.budget_bytes cap on every put. Guard: `tests::a_put_past_the_owners_byte_cap_is_refused`. Break: in `src/catalogue.rs`, `put`, `if cap(cx, &BUDGET)?.is_some_and(|cap| totals.proposed > cap) {` becomes `if false && cap(cx, &BUDGET)?.is_some_and(|cap| totals.proposed > cap) {`.
