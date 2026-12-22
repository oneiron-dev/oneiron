//! The second reader's HIGH on the reveal and the lend: a caller's basis never says that a guard is
//! relaxed. Whether a guard is relaxed is the value of the Setting in force, which the Gate reads and
//! hands in as `LeavingGuards`; Secret takes the two apart. One test per door.
