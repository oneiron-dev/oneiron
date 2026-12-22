//! The import of a mail archive (old `crates/oneiron/src/mail_pack/mbox_import.rs`): the host hands one bounded
//! stretch of an mbox at a time, never a path. A message is landed as the fetch job lands one, so a message the
//! vault already holds (from the service, or from a stretch handed in twice) is not landed again; one the service
//! gave first is from then on the person's too, and the erase of the account's row leaves it.

use super::fetch::Landing;
use super::{MailBody, account_row, done};
use crate::forms::{ImportArgs, ImportOutput, ImportRow};
use crate::parse::MboxReader;
use crate::{kinds, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::{Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// `mail.archive.import`: lands the messages of one stretch at the account's place and keeps how far the import
/// of this archive has come. A message is named by its archive and where it starts in it, so the same stretch
/// names the same messages. A message larger than the bound of `mail.import.bounds` is not landed, and the answer
/// counts it; a message that does not read as mail is not landed either, and the answer counts it apart. The
/// account's row must stand: once it is erased its key is closed for good and its state rows name records that went
/// with it, so an archive for it is refused and no message is answered as held; another account takes the archive.
pub(super) fn run(body: &MailBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ImportArgs) -> Result<Answer, Refusal> {
    let (account, _) = account_row(cx, view, args.account)?;
    let mut landing = Landing::new(body, cx, view, core, args.account, account.place);
    let mut reader = MboxReader::new(&args.bytes[..], args.from, body.import_bounds(cx));
    let (mut read, mut too_large) = (0u32, 0u32);
    loop {
        let at = reader.resume_offset();
        let Some(message) = reader.next_message().map_err(|_| Refusal::new(words::MESSAGE_UNREADABLE, "the archive's stretch does not read"))? else { break };
        read += 1;
        if message.oversized {
            too_large += 1;
            continue;
        }
        landing.land(&[b"archive", args.archive.as_bytes(), &at.to_be_bytes()], None, &format!("{}:{at}", args.archive), &message.raw, Source::Imported, None)?;
    }
    landing.keep_handed_in()?;
    let key = RowKey::new(kinds::TABLE_IMPORT, [&args.account.to_stored()[..], b"/", args.archive.as_bytes()].concat());
    let stored = view.get(&key);
    let before: ImportRow = stored.as_ref().and_then(|row| row.read()).unwrap_or_default();
    let row = ImportRow { next: before.next.max(reader.resume_offset()), landed: before.landed + u64::from(landing.out.landed) };
    let expected = stored.map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let out = ImportOutput { landed: landing.out.landed, already_here: read - landing.out.landed - landing.out.skipped - too_large, too_large, unreadable: landing.out.skipped, next: row.next };
    done(&out, landing.batch.expect(key.clone(), expected).put(Draft::of(key, kinds::IMPORT, account.place, &row)))
}
