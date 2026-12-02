# Requests to the core from the context board

id | the signature or behaviour needed | why, in ten words | which sentence it blocks
BOARD-N1 | a count of a text's tokens that a body can ask for (the old engine counted with an outside tokenizer, `o200k_base`) | every pack that budgets text must count the same way | sentence 4 (the frame fits its cap) holds only on the board's own count, four bytes to a token
BOARD-N2 | a pack that folds may put again, or delete, a row with a reader rule that its act is not shown, when the row is of the called pack's own kind | a fold by a narrower reader is refused by Memory | sentence 6, second half, when the folding pack reads less than the frame's reader
BOARD-N3 | the mark Memory keeps of an erase (`memory.mark`) holds no id of an erased person: today it is keyed by the key of each row the erase took, and a key of a kind that `goes_with` a person starts with that person's id | an erased reader's id stays in marks of her rows | none of the gate; the five rules' rule 1 for a member's pins and kept frames
BOARD-N4 | a delete of a table row that was put with sources takes Memory's lineage row of it in the same commit (or a move of Memory's a body can call for it) | a dropped row's key and its sources' keys stay | none of the gate; sentence 9's second half compares every other table and sets these rows apart
