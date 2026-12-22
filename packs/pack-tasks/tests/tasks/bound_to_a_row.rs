//! A task bound to a row of Memory goes with that row's erase: an ask about a person or an agent (`AskSpec::about`)
//! with that one's erase, a task made from rows (`CreateArgs::written_from`) with the erase of any of them, each
//! with every row of the pack that hangs on it and with the pack's body switched off. A caller's copy of the two
//! forms from before the fields still calls, and a read answers the bytes it answered before.
