//! The Gate's tests through its four entries on a vault in a folder, cut from core-gate so its library is not
//! compiled a second time for them: Gate G1 and its joins (`g1`), the walk through the four entries (`walk`), and
//! the tests of `call`, `commit` and `tick` that lean on them. Each keeps the module path it had in core-gate, so a
//! test keeps its name. The tests that stay in core-gate reach inside it (a module's private steps, the Store's
//! write handle) and lean on nothing here but two helpers of the walk, which core-gate's own `walk` holds for them.
//!
//! Each module stands where its namesake stands in core-gate and sees what the tests saw there through `super::*`:
//! that module's public items and the names it brings in. What core-gate opens for them is `#[doc(hidden)]`.
//! Nothing here is built but for a test.

#[cfg(test)]
pub(crate) use core_gate::*;

#[cfg(test)]
mod call;
#[cfg(test)]
mod carried_call;
#[cfg(test)]
mod carried_probe;
#[cfg(test)]
mod commit;
#[cfg(test)]
mod g1;
#[cfg(test)]
mod personband_probe;
#[cfg(test)]
mod tick;
#[cfg(test)]
mod walk;
