//! Need G3 on two machines of one vault, walked through the entries: a row that uses large bytes is on a second
//! machine WITH them, or not at all. The pack and its body are those of `call::bytes_tests`; the two machines are
//! the walk's own bench (a second machine that holds the vault, paired through the Gate's entries), and every
//! exchange is the Gate's own (`exchange`: each side asks the other for the bytes its rows name).
