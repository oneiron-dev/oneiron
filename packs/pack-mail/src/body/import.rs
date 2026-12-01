//! The import of a mail archive (old `crates/oneiron/src/mail_pack/mbox_import.rs`): the host hands one bounded
//! stretch of an mbox at a time, never a path. A message is landed as the fetch job lands one, so a message the
//! vault already holds (from the service, or from a stretch handed in twice) is not landed again.

use super::fetch::Landing;
use super::{MailBody, account_row, done};
use crate::forms::{ImportArgs, ImportOutput, ImportRow};
use crate::kinds;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeSet;

/// The messages of one stretch of an mbox: where each starts in the stretch, and its bytes with the separator line
/// dropped and each escaped `>From ` line of its body restored (the mboxrd form).
// TRIAL[mbox-reader]: a small reader of the pack's own until the port of the old stream reader (`crates/oneiron/src/mail_pack/mbox.rs`) is behind `parse/`; this function is then that port's.
fn mbox_messages(stretch: &[u8]) -> Vec<(u64, Vec<u8>)> {
    let mut messages: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut at = 0u64;
    for line in stretch.split_inclusive(|byte| *byte == b'\n') {
        if line.starts_with(b"From ") {
            messages.push((at, Vec::new()));
        } else if let Some((_, message)) = messages.last_mut() {
            let quoted = line.iter().take_while(|byte| **byte == b'>').count();
            message.extend_from_slice(if quoted > 0 && line[quoted..].starts_with(b"From ") { &line[1..] } else { line });
        }
        at += line.len() as u64;
    }
    messages
}

/// `mail.archive.import`: lands the messages of one stretch at the account's place and keeps how far the import
/// of this archive has come.
pub(super) fn run(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ImportArgs) -> Result<Answer, Refusal> {
    let (account, _) = account_row(cx, view, args.account)?;
    let mut landing = Landing { body, cx, view, core, account: args.account, place: account.place, batch: Batch::new(), written: BTreeSet::new(), out: Default::default() };
    let messages = mbox_messages(&args.bytes);
    for (at, raw) in &messages {
        let offset = (args.from + at).to_be_bytes();
        landing.land(&[b"archive", args.archive.as_bytes(), &offset], None, &format!("{}:{}", args.archive, args.from + at), raw, Source::Imported, None)?;
    }
    let key = RowKey::new(kinds::TABLE_IMPORT, [&args.account.to_stored()[..], args.archive.as_bytes()].concat());
    let stored = view.get(&key);
    let before: ImportRow = stored.as_ref().and_then(|row| row.read()).unwrap_or_default();
    let row = ImportRow { next: before.next.max(args.from + args.bytes.len() as u64), landed: before.landed + u64::from(landing.out.landed) };
    let expected = stored.map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let out = ImportOutput { landed: landing.out.landed, already_here: messages.len() as u32 - landing.out.landed - landing.out.skipped, next: row.next };
    done(&out, landing.batch.expect(key.clone(), expected).put(Draft::of(key, kinds::IMPORT, account.place, &row)))
}
