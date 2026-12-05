# Needs of the core (one line each: id | the signature or behaviour needed | why, in ten words | the sentence it blocks)

record_served | `ActMemory::served_to(&self) -> Result<RowKey, Refusal>`: the key of the core's row of what the act's view served it and its inner acts (the rows the model's request was built from), nameable in `written_from` of `put_table_row` in the same act, so that the erase of ANY row it served takes the derived row | a step must go with every message its model read | 7 (the erase of what the view served a step; today only the waking message is a source) and LOOP-I7
