# lens-adoption

Which version of a lens is live for each slot: one view of one pack at one place.

- `lensadopt.live` gives the live version of a slot; `lensadopt.offers` gives the versions offered and not yet
  selected, each with a label of what it reads and does (`layout_only`, the reads added and taken away, or the
  actions added and taken away).
- `lensadopt.intent.save` keeps the words a slot's lens is made from. `lensadopt.generator.set` names the pack that
  writes the tree for a slot (an admin's power): every regeneration of the slot pays that pack.
- `lensadopt.regen` makes a new version from those words and offers it. It costs model credit: name the payer's
  line and the most it may cost in the call's frame, and the read verbs the new lens may name. Its answer names
  the pack that was paid.
- `lensadopt.regenerate_and_adopt` (an admin's power) does the same and, when the new version differs in layout
  only and `lensadopt.adopt_layout_only` is on (the default), makes it live in the same act.
- `lensadopt.select` makes an offered version live; `lensadopt.clear` empties the slot, and the shipped view is
  drawn. Name the version you expect to replace.

The Setting `lensadopt.select_own_proposal` is ON by default: the one who proposed a version may select it too, when
they hold the power `lensadopt.select`. Switched OFF, someone else than the proposer must select it; the proposer then
selects a version of their own only when it differs from the live one in layout alone and `lensadopt.adopt_layout_only`
is on. The one who cleared a slot may put back the version the clear took away.
