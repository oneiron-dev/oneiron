# Requests to the core from the context board

id | the signature or behaviour needed | why, in ten words | which sentence it blocks
BOARD-N1 | a count of a text's tokens that a body can ask for (the old engine counted with an outside tokenizer, `o200k_base`) | every pack that budgets text must count the same way | sentence 4 (the frame fits its cap) holds only on the board's own count, four bytes to a token
BOARD-N2 | a pack that folds may put again, or delete, a row with a reader rule that its act is not shown, when the row is of the called pack's own kind | a fold by a narrower reader is refused by Memory | sentence 6, second half, when the folding pack reads less than the frame's reader
