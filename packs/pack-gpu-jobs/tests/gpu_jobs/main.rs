//! The GPU jobs pack in a real, rooted vault through the base host: install, call and tick only. The scope of a
//! machine is filled by a small pack of this folder (`scope_filler`), a provider of rented boxes by another
//! (`rent_filler`); both answer in the forms of the ports.

mod box_marks;
mod gate;
mod held_create;
mod held_launch;
mod money;
mod rent_filler;
mod scope_filler;
