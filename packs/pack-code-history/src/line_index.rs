//! The line of a byte offset, by one scan of the text and a binary search per question: the old files
//! counted the newlines before each offset again for every definition, which is quadratic in the source.

/// The offsets of every `\n` in one text.
pub struct LineIndex {
    newlines: Vec<usize>,
}

impl LineIndex {
    pub fn new(text: &str) -> LineIndex {
        LineIndex { newlines: text.bytes().enumerate().filter_map(|(at, b)| (b == b'\n').then_some(at)).collect() }
    }

    /// The count of `\n` strictly before `byte`: the 0-based line of `byte`.
    pub fn newlines_before(&self, byte: usize) -> usize {
        self.newlines.partition_point(|newline| *newline < byte)
    }

    /// The 1-based line of `byte`, as the old files wrote it; `None` past `u32`.
    pub fn line_number(&self, byte: usize) -> Option<u32> {
        u32::try_from(self.newlines_before(byte) + 1).ok()
    }
}
