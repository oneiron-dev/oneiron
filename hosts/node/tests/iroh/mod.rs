//! The iroh path (OF-535) between machines of one vault: two hosts in one process, each with its own Gate and its own
//! iroh endpoint on loopback (`two_machines`), and two programs in processes of their own (`two_programs`).

mod two_machines;
mod two_programs;
