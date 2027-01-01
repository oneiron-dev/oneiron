//! Wasm and QuickJS share the runner's fuel handoff and replay inputs.
//! A component's linker, wire format and deadline handling stay with its fence.

use crate::runner::GuestStep;
use core_base::register::Name;
use core_pack_api::ImportAnswer;
use core_pack_api::runner::{IMPORT_HELD, RunValues};
use std::future::poll_fn;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use wasmtime::StoreContextMut;

pub(crate) const LOOK_EVERY: u64 = 10_000_000;
pub(crate) const MESSAGE: usize = 1 << 20;
pub(crate) const OUTPUT: usize = 24 << 20;
// Allow room above QuickJS's own 24 MiB for the interpreter and canonical ABI.
pub(crate) const MEMORY: usize = 32 << 20;

/// Every clock read in one run sees its act's time.
pub(crate) struct Replay {
    pub(crate) now_ms: u64,
    seed: u64,
}

impl Replay {
    pub(crate) fn new(values: Option<RunValues>) -> Self {
        match values {
            Some(run) => {
                let first = run.seed.first_chunk().expect("eight bytes of a run seed");
                Self {
                    now_ms: run.unix_ms,
                    // Xorshift's zero state never advances.
                    seed: u64::from_le_bytes(*first).max(1),
                }
            }
            // Admission probes have no act.
            None => Self {
                now_ms: 1_700_000_000_000,
                seed: 0x4f6e_6569_726f_6e31,
            },
        }
    }

    /// A repeatable xorshift64 byte stream, unsuitable for host entropy.
    pub(crate) fn bytes(&mut self, length: u32) -> Vec<u8> {
        (0..length)
            .map(|_| {
                self.seed ^= self.seed << 13;
                self.seed ^= self.seed >> 7;
                self.seed ^= self.seed << 17;
                self.seed as u8
            })
            .collect()
    }
}

/// Only the runner polls the guest. A suspension for an import must wait
/// for the caller's next step. A periodic deadline check may resume at once.
#[derive(Clone, Default)]
pub(crate) struct Port(Arc<Mutex<Transfer>>);

#[derive(Default)]
struct Transfer {
    fuel: u64,
    answer: Option<ImportAnswer>,
    event: Option<GuestStep>,
    // An import can still be pending after its event was handed to the caller.
    waiting: bool,
}

impl Port {
    pub(crate) fn resume(&self, fuel: u64, answer: Option<ImportAnswer>) {
        *self.0.lock().unwrap() = Transfer {
            fuel,
            answer,
            ..Transfer::default()
        };
    }

    pub(crate) fn fuel(&self) -> u64 {
        self.0.lock().unwrap().fuel
    }

    pub(crate) fn finish(&self, fuel: u64) {
        self.0.lock().unwrap().fuel = fuel;
    }

    pub(crate) fn waiting(&self) -> bool {
        self.0.lock().unwrap().waiting
    }

    pub(crate) fn take(&self, fuel: &mut u64) -> Option<GuestStep> {
        let mut transfer = self.0.lock().unwrap();
        *fuel = transfer.fuel;
        transfer.event.take()
    }

    pub(crate) fn held(&self) {
        self.0.lock().unwrap().event = Some(GuestStep::Trapped { word: IMPORT_HELD });
    }

    pub(crate) async fn call<T>(
        self,
        store: &mut StoreContextMut<'_, T>,
        import: Name,
        args: Vec<u8>,
    ) -> wasmtime::Result<ImportAnswer> {
        *self.0.lock().unwrap() = Transfer {
            fuel: store.get_fuel()?,
            event: Some(GuestStep::Import { import, args }),
            ..Transfer::default()
        };
        let (answer, budget) = poll_fn(|_| {
            let mut transfer = self.0.lock().unwrap();
            match transfer.answer.take() {
                Some(answer) => Poll::Ready((answer, transfer.fuel)),
                None => {
                    transfer.waiting = true;
                    Poll::Pending
                }
            }
        })
        .await;
        store.set_fuel(budget)?;
        Ok(answer)
    }
}
