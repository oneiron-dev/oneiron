//! `compute.rent.exec` and `.exec_read`: refused, both of them, and no offer says otherwise.
//!
//! A command is worth sending only when its state and output can be read back by a GET. Daytona is moving that part of
//! its service to another shape, and no recorded answer of the old or the new one proves how it reads (VERIFY-B-2). A
//! POST that runs `cat` is another command and no read.

use super::Entry;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use forms_compute::names::words as said;
use forms_compute::rent::{ExecAsk, ExecRead, RequestCtx};

impl Entry<'_> {
    pub(super) fn exec(&self, ask: ExecAsk) -> Result<Answer, Refusal> {
        self.no_commands(&ask.ctx)
    }

    pub(super) fn exec_read(&self, ask: ExecRead) -> Result<Answer, Refusal> {
        self.no_commands(&ask.ctx)
    }

    fn no_commands(&self, ctx: &RequestCtx) -> Result<Answer, Refusal> {
        self.bound(ctx)?;
        let why = "no command runs in a sandbox yet: its output could not be read back";
        Err(Refusal::new(said::UNSUPPORTED, why))
    }
}
