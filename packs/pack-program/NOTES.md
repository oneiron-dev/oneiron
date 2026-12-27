# Program

## Five-Loss Guard List (break-to-prove)

- **read/write beyond grant**: Moving a landing to another place cannot discard the required checks at the hand-in place. Guard: `ahead::tests::only_the_exact_place_that_declares_a_list_has_obligations`. Break: in `src/ahead.rs`, `of`, `if place != from && (declares(place) || declares(from)) {` becomes `if place != from && declares(place) {`.
- **read/write beyond grant**: Two lists at one place are ambiguous and cannot authorize landing under the first list alone. Guard: `ahead::tests::a_list_that_does_not_read_is_refused_and_never_taken_for_none`. Break: in `src/ahead.rs`, `of`, `if here.next().is_some() {` becomes `if false && here.next().is_some() {`.
