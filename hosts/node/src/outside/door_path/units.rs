//! The peer's line is already buffered. Borrow its hex, and send hex in
//! chunks so neither direction also buffers a second encoded batch.

#[cfg(test)]
mod tests;

use super::{Given, MachineId};
use core_base::hex;
use serde_json::{Value, json, value::RawValue};
use std::io::{self, BufWriter, Write};

#[derive(serde::Deserialize)]
struct Give<'a> {
    from: MachineId,
    #[serde(borrow)]
    units: Vec<&'a str>,
}

impl Given {
    pub(crate) fn give_raw(&self, params: Option<&RawValue>) -> Result<Value, String> {
        let Some(params) = params else {
            return self.give(None);
        };
        let text = params.get();
        if let Ok(batch) = serde_json::from_str::<Give<'_>>(text) {
            return self.accept(batch.from, batch.units.into_iter().map(Some));
        }
        // Escaped strings cannot borrow the input. Preserve the general JSON
        // path for them and its diagnostics for malformed params.
        self.give(serde_json::from_str(text).ok().as_ref())
    }

    pub(super) fn accept<'a>(
        &self,
        from: MachineId,
        units: impl Iterator<Item = Option<&'a str>>,
    ) -> Result<Value, String> {
        // Only publish once all units have decoded successfully.
        let messages = units
            .map(|s| {
                s.and_then(hex::decode_vec_any_case)
                    .ok_or("a unit of give is not hex")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let count = messages.len();
        self.put(from, messages);
        Ok(json!({ "taken": count }))
    }
}

pub(super) fn write(out: impl Write, from: MachineId, messages: &[Vec<u8>]) -> io::Result<()> {
    let mut out = BufWriter::new(out);
    out.write_all(br#"{"id":1,"jsonrpc":"2.0","method":"give","params":{"from":"#)?;
    serde_json::to_writer(&mut out, &from)?;
    out.write_all(br#","units":["#)?;
    let mut hex = String::new();
    for (index, message) in messages.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }
        out.write_all(b"\"")?;
        for block in message.chunks(8192) {
            hex.clear();
            hex::encode_into(block, &mut hex);
            out.write_all(hex.as_bytes())?;
        }
        out.write_all(b"\"")?;
    }
    out.write_all(b"]}}\n")?;
    out.flush()
}
