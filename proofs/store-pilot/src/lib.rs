//! State-machine checks against a reference model after every real disk operation.
//! A stopped commit or compaction must reopen as a whole pre- or post-operation image.
//! `PILOT.md` records the contracts and replay commands. Select LMDB with the `lmdb`
//! feature and `STORE_PILOT_ENGINE=lmdb`. This crate exports no library API.

#[cfg(test)]
mod calls;
#[cfg(test)]
mod model;
#[cfg(test)]
mod pilot;
#[cfg(test)]
mod runs;
#[cfg(test)]
mod tests;
