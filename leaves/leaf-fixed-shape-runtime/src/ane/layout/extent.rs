//! A plane or batch ends immediately after its last row or plane.
//! Final padding is optional even when the stride includes padding.

pub(super) enum Overflow {
    Offset,
    End,
}

pub(super) fn occupied_span(last: usize, stride: usize, width: usize) -> Result<usize, Overflow> {
    let Some(offset) = last.checked_mul(stride) else {
        return Err(Overflow::Offset);
    };
    match offset.checked_add(width) {
        Some(end) => Ok(end),
        None => Err(Overflow::End),
    }
}
