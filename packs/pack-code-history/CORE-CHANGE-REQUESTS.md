# Needs of the core: pack `code` (crate `pack-code-history`)

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

No need was filed in this build. The needs the pack's brief lists by their id, as they stand against the core today:

- G37 | a document with versions, cursors and forks, and a read of many documents each at a named version as one moment | a file as a document is the pack's second half | 6.1, 6.5, 6.7 (NOT PASSED)
- G86 | a kind declares its rule of merge: `code.pointer` has one writer, and the write that gives way comes back as a change | two machines move one pointer | 6.4 across machines (its part on one machine is passed)
- G20 | a Grant narrowed to a repository (a row) that carries paths | one project for each repository until then | none
- G192 | a kind says when its document is indexed again | the index at the tested version | none (waits for G37)
- G45 | edges between entities of the pack's own kinds in the batch that puts them | MET by the core as it stands (Memory's edge move): the ingest writes symbols and edges in one act | none
- G1, G2, G3, MARK, and "a body writes an Entity and a Claim" | MET: the filled port is called, the ingest hears the pointer's move, file bytes are large bytes, the key carries its mark, the repository is an Entity and the conflict a Claim | none
