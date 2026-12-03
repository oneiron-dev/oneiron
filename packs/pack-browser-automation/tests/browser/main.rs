//! The pack's tests through the Gate and the base host, in ONE test binary. `harness`: the vault and the scripted
//! stand-in of the driver's contract they share; `gate`: one test per sentence of the pack's gate, the client's
//! side of each (a sentence that needs a real guest is not passed: the pack's notes say with which need).

mod gate;
mod flagged_step;
mod harness;
mod recorded_trail;
mod seat_caller;
