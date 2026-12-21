//! Shortest MessagePack forms used by the v1 image. Both passes visit precisely
//! the same fields. Sizing a binary (notably the body of a row) never reads it.

use super::Image;
use std::io::{Error, Result};

impl Image<'_> {
    pub(super) fn bytes(&mut self, bytes: &[u8]) -> Result<()> {
        self.len = self.len.checked_add(bytes.len()).ok_or_else(too_large)?;
        if let Some(out) = &mut self.out {
            out.write_all(bytes)?;
        }
        Ok(())
    }

    pub(super) fn uint(&mut self, n: u64) -> Result<()> {
        match n {
            0..=127 => self.bytes(&[n as u8]),
            128..=255 => self.bytes(&[0xcc, n as u8]),
            256..=65535 => self.tagged(0xcd, &(n as u16).to_be_bytes()),
            65536..=0xffff_ffff => self.tagged(0xce, &(n as u32).to_be_bytes()),
            _ => self.tagged(0xcf, &n.to_be_bytes()),
        }
    }

    fn tagged(&mut self, tag: u8, data: &[u8]) -> Result<()> {
        self.bytes(&[tag])?;
        self.bytes(data)
    }

    fn wide_len(&mut self, tag16: u8, n: usize) -> Result<()> {
        if let Ok(short) = u16::try_from(n) {
            return self.tagged(tag16, &short.to_be_bytes());
        }
        let long = u32::try_from(n).map_err(|_| too_large())?;
        self.tagged(tag16 + 1, &long.to_be_bytes())
    }

    pub(super) fn map(&mut self, n: usize) -> Result<()> {
        if n < 16 {
            self.bytes(&[0x80 | n as u8])
        } else {
            self.wide_len(0xde, n)
        }
    }

    pub(super) fn array(&mut self, n: usize) -> Result<()> {
        if n < 16 {
            self.bytes(&[0x90 | n as u8])
        } else {
            self.wide_len(0xdc, n)
        }
    }

    pub(super) fn text(&mut self, s: &str) -> Result<()> {
        match s.len() {
            0..=31 => self.bytes(&[0xa0 | s.len() as u8])?,
            32..=255 => self.bytes(&[0xd9, s.len() as u8])?,
            n => self.wide_len(0xda, n)?,
        }
        self.bytes(s.as_bytes())
    }

    pub(super) fn bin_len(&mut self, len: usize) -> Result<()> {
        if let Ok(n) = u8::try_from(len) {
            self.bytes(&[0xc4, n])
        } else {
            self.wide_len(0xc5, len)
        }
    }

    pub(super) fn binary(&mut self, data: &[u8]) -> Result<()> {
        self.bin_len(data.len())?;
        self.bytes(data)
    }

    // Marker and cursor keys lack the binary adapter: they are arrays of integers.
    pub(super) fn numbers(&mut self, data: &[u8]) -> Result<()> {
        self.array(data.len())?;
        for &n in data {
            self.uint(n.into())?;
        }
        Ok(())
    }
}

fn too_large() -> Error {
    Error::other("store image exceeds the format's length limit")
}
