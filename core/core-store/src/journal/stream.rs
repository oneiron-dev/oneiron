//! The two temporary files of a background compaction. Only the journal
//! switch needs to exclude appends; writing and syncing the image never do.

use super::{Engine, Head, JOURNAL_FILE, JOURNAL_TMP, JournalEngine, Refusal, hold, words};
use std::io::{self, Read};
use std::sync::atomic::Ordering;

const BLOCK: usize = 64 * 1024;

pub(super) enum Tail {
    Disk(Disk),
    Buffered(Vec<u8>),
}

impl Tail {
    pub(super) fn new(reader: Option<Box<dyn Read + Send>>, start: u64) -> Self {
        match reader {
            Some(reader) => Self::Disk(Disk {
                reader,
                start,
                copied: 0,
            }),
            None => Self::Buffered(Vec::new()),
        }
    }
}

pub(super) struct Disk {
    reader: Box<dyn Read + Send>,
    start: u64,
    copied: u64,
}

impl Disk {
    // log_bytes advances only after the sync of a whole frame. Never use EOF:
    // it could include an in-progress append or part of a failed one.
    fn remaining(&self, engine: &JournalEngine) -> u64 {
        engine.log_bytes() - self.start - self.copied
    }

    fn read_block(&mut self, block: &mut [u8]) -> io::Result<()> {
        self.reader.read_exact(block)?;
        self.copied += block.len() as u64;
        Ok(())
    }
}

/// The image of a folder of before format 8, as that form wrote it: what the proofs of the carrying over open.
#[cfg(test)]
mod of_before {
    use super::super::{FRAME_HEAD, JournalEngine, LENGTH_HEAD, compression, length_check};
    use crate::engine::{Engine, image_piece};
    use crate::state::State;
    use core_base::fingerprint::FileHasher;
    use std::io::{self, Write};

    struct Sealed<'a> {
        out: &'a mut dyn Write,
        hash: FileHasher,
        len: u32,
    }

    impl Write for Sealed<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let n = self.out.write(bytes)?;
            self.len = u32::try_from(u64::from(self.len) + n as u64)
                .map_err(|_| io::Error::other("sealed image too large for a frame"))?;
            self.hash.update(&bytes[..n]);
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.out.flush()
        }
    }

    impl JournalEngine {
        /// Gives the length of the plain image, the length of what was sealed for it (the two
        /// are one where it is not compressed) and the hash of the sealed bytes.
        pub(in crate::journal) fn stream_frame(
            &self,
            image: &State,
            generation: u64,
            tmp: &str,
        ) -> io::Result<(u64, u64, [u8; 32])> {
            let plain_len = image.stream_image(None)?;
            let compress = |out: &mut dyn Write| {
                compression::compress_into(out, plain_len, |plain| {
                    image.stream_image(Some(plain)).map(|_| ())
                })
            };
            let smaller = match self.keeps_compressed() {
                true => Some(compress(&mut io::sink())?).filter(|len| *len < plain_len),
                false => None,
            };
            let len = smaller.unwrap_or(plain_len);
            let mut header = [0; FRAME_HEAD];
            let mut hash = [0; 32];
            self.files
                .stream_new_beside(tmp, &mut header, &mut |out, prefix| {
                    let mut sealed = Sealed {
                        out,
                        hash: FileHasher::new(),
                        len: 0,
                    };
                    self.key
                        .seal_stream(
                            image_piece(generation),
                            len,
                            &mut sealed,
                            |out| match smaller {
                                Some(_) => compress(out).map(|_| ()),
                                None => image.stream_image(Some(out)).map(|_| ()),
                            },
                        )?;
                    hash = sealed.hash.finish();
                    let length = sealed.len.to_le_bytes();
                    prefix[..4].copy_from_slice(&length);
                    prefix[4..LENGTH_HEAD].copy_from_slice(&length_check(&length));
                    prefix[LENGTH_HEAD..].copy_from_slice(&hash);
                    Ok(())
                })?;
            Ok((plain_len as u64, len as u64, hash))
        }
    }
}

impl JournalEngine {
    pub(super) fn replace_log(&self, head: Head, mut frame: Vec<u8>) -> Result<(), Refusal> {
        self.seam.alive()?;
        // Only the disk reader can detach before taking `writing`. A whole-file
        // adapter continues collecting frames right up to the switch.
        let disk = hold(&self.tail).take_if(|tail| matches!(tail, Tail::Disk(_)));
        if let Some(Tail::Disk(reader)) = disk {
            return self.copy_and_switch(head, &frame, reader);
        }
        let _writing = hold(&self.writing);
        self.seam.alive()?;
        let Some(Tail::Buffered(bytes)) = hold(&self.tail).take() else {
            return Err(Refusal::new(
                words::STOPPED,
                "no image was begun".to_string(),
            ));
        };
        frame.extend_from_slice(&bytes);
        self.wrote(
            "write the fresh journal",
            self.files.write_new(JOURNAL_TMP, &frame),
        )?;
        self.switch(head, bytes.len() as u64)
    }

    fn copy_and_switch(&self, head: Head, frame: &[u8], mut disk: Disk) -> Result<(), Refusal> {
        let mut block = [0; BLOCK];
        let fresh = self
            .files
            .stream_new_beside(JOURNAL_TMP, &mut [], &mut |out, _| {
                out.write_all(frame)?;
                while disk.remaining(self) >= BLOCK as u64 {
                    disk.read_block(&mut block)?;
                    out.write_all(&block)?;
                }
                Ok(())
            });
        self.wrote("write the fresh journal", fresh)?;
        // An append may have landed during the sync, or while we were waiting
        // for `writing`. Release the lock again for any more full blocks.
        loop {
            let writing = hold(&self.writing);
            self.seam.alive()?;
            let left = disk.remaining(self);
            if left <= BLOCK as u64 {
                self.carry(&mut disk, &mut block[..left as usize])?;
                self.wrote("flush the fresh journal", self.files.flush(JOURNAL_TMP))?;
                return self.switch(head, disk.copied);
            }
            drop(writing);
            while disk.remaining(self) > BLOCK as u64 {
                self.carry(&mut disk, &mut block)?;
            }
        }
    }

    fn carry(&self, disk: &mut Disk, bytes: &mut [u8]) -> Result<(), Refusal> {
        self.wrote("read the journal tail", disk.read_block(bytes))?;
        self.wrote(
            "carry the journal tail",
            self.files.append(JOURNAL_TMP, bytes),
        )
    }

    // Called with `writing` held through the folder sync: an acknowledged
    // commit must never be lost with a journal rename that wasn't durable.
    fn switch(&self, head: Head, carried: u64) -> Result<(), Refusal> {
        let renamed = self.files.rename(JOURNAL_TMP, JOURNAL_FILE);
        self.wrote("put the fresh journal in place", renamed)?;
        *hold(&self.head) = head;
        self.log_bytes.store(carried, Ordering::SeqCst);
        self.wrote("flush the store's folder", self.files.flush_folder(""))
    }
}
