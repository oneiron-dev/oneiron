# Needs of the core (pack-standing-questions)

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

STANDQ-RELATIONS | a read of the vault's known edge relations (`MemoryCalls::relation_known(&Name) -> bool`, or the list) | a binding naming an unknown relation is refused, as before | none of section 6; the old rule of `Q/records.rs` (UnknownEdgeRelation, UnknownUnitRelation) is not kept
STANDQ-NIGHT | a cadence at a wall time in the vault's own zone that the base host accepts (`Trigger::Civil` with zone rules, or the vault's zone as a value) | the refresh's default is "one day, at night" | none of section 6; the default runs every day from the install
