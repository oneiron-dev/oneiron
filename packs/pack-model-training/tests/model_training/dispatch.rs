//! Nothing is sent twice (the lead's group A, line 1; old `training_pack/connector.rs` lines 231 to 269 and 303): the
//! chosen filler, the spec and the run's key are committed as the state `Dispatching` before the service is asked,
//! and every later act settles THAT binding before anything new may be chosen.
