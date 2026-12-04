# resolve: binding mentions to entities

When a tagger's observation of a turn is saved, each mention is bound to an entity the vault already knows (by its
key, archived entities included), to a short list of candidates, or to a provisional entity of this pack. A name, an
alias, a sound and a handle are hints, not identifiers. The vector of public descriptions orders two or more
candidates and removes none.

- `resolve.read`: the links of turns, or every link that names an entity, decided again for the reader.
- `resolve.need`: call it before acting for a person named in talk. Go ahead only on `Settled`.
- `resolve.settle` / `resolve.unsettle`: a person's answer, and taking it back where it still matches.
- `resolve.recheck`: the late pass.

Every binding can be taken back; a binding proves nobody. A link stays on the machine that made it.
