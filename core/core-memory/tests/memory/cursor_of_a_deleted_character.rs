//! Need G37, the lead's line DOCED-CURSOR: a cursor whose character was deleted still has a place. `DocumentRead::offset`
//! answers `None` for it; `MemoryCalls::cursor_offset` gives the offset where it stands among the characters that remain.
