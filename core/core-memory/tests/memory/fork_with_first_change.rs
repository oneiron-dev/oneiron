//! Need G37, the lead's line DOCED-FORK-TEXT: a fork and its first change in ONE batch. Before, a body that opened a
//! fork could not edit it in the same act: the edit read the fork's line from a view that did not hold it yet, and
//! core-memory refused it (`memory.not_shown`).
