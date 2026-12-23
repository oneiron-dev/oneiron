# Needs of the core, filed by this pack

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

ROOM-N1 | `CoreCalls::bind_goes_with` takes a row of a PLAIN table of the pack's own kind (an erase-only bind to a second row, which joins nobody to its readers) | an erased agent stays named in claim rows of standing turns | 6.8 passes today by keys; the kept invariant "an erased actor is named by no claim" does not, and `room.who` reads the whole card table
ROOM-N2 | a verb's money declared as a SHARE of a line (thousandths of the payer's line, held as a maximum once the card is accepted), with the payer's line settled for one agent in one room before the act | `Quote` is an amount in ONE unit named in the declaration; a share has no unit | 6.5 (the payer says yes before the card is shown) and 6.9 (an accepted card's share is a maximum on the payer's line). Until then `room.offer.post` declares no loss and REFUSES a share above 0: no share is stored or shown
ROOM-N3 | LANDED (row `a-turn-in-a-room-wakes-the-agent-it-names`, Design 20261223-1233 + 1401): a hearing entry acts, for each heard kept row in its stretch, as that row's own writer (`row.stamp.who`, never body or argument) for two things only: that row itself, and `scope.read_roster` for that turn's room or private thread (standing members with agent mark now, no label/history/role). `pack-room-participation` now hears `memory.turn`, declares `scope.read_roster`, and wires `room_values` | solved by core hearing rule | 6.1 now PASSED; 6.3 still waits on subject controls, agent-definitions, arrival order, and project lookups for `host_walk`

Needs this pack waits for that are known by their ids and not filed again: ROSTER (the scoped roster read), G50 (the
turns of `talk`: this pack reads them as `talk` writes them, but not yet who answered a slot), G89 (a pack's close hook
of a try), G34 (an act that names the agent it runs for), G186 (a before-hook returns what must still hold), the
subject controls of the wave's plan (a Setting at a room and for one agent in one room, old G80; the payer of a card).
