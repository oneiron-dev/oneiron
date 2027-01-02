# resolve: binding mentions to entities

When a tagger's observation of a turn is saved, each mention is bound to an entity the vault already knows (by its
key, archived entities included), to a short list of candidates, or to a provisional entity of this pack. A name, an
alias, a sound and a handle are hints, not identifiers. The vector of public descriptions orders two or more
candidates and removes none.

- `resolve.read`: the links of turns, or every link that names an entity, decided again for the reader.
- `resolve.bind_name`: the one entity a name read in pinned sources stands for at this place, or `Unresolved` (two of one
  name, a name nobody confirmed, a word of role). It makes no entity and names no candidate.
- `resolve.need`: call it before acting for a person named in talk. Work inside the vault (a note, a read, a local task,
  talk) is never held by a name: go ahead on any answer; `Proceed` lists who it may be. For an act that leaves the vault
  (a message sent, an order placed) pass `leaves_vault: true` and go ahead only on `Settled`.
- `resolve.settle` / `resolve.unsettle`: a person's answer, and taking it back where it still matches.
- `resolve.recheck`: the late pass.

Every binding can be taken back; a binding proves nobody. A link stays on the machine that made it.
