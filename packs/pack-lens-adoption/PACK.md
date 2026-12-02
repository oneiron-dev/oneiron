# lens-adoption

Which version of a lens is live for each slot: one view of one pack at one place.

- `lensadopt.live` gives the live version of a slot; `lensadopt.offers` gives the versions offered and not yet
  selected, each with a label of what it reads (`layout_only`, or the reads added and taken away).
- `lensadopt.intent.save` keeps the words a slot's lens is made from and names the pack that writes its tree.
- `lensadopt.regen` makes a new version from those words and offers it. It costs model credit: name the payer's
  line and the most it may cost in the call's frame, and the read verbs the new lens may name.
- `lensadopt.select` makes an offered version live; `lensadopt.clear` empties the slot, and the shipped view is
  drawn. Name the version you expect to replace.

By default the one who proposed a version does not select it: someone else does. The Settings
`lensadopt.select_own_proposal` and `lensadopt.adopt_layout_only` change that.
