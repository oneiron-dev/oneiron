//! L2: a file cut at its items. A piece is one function, method or type with the comment above it, or what stands
//! between them; never a count of lines. A piece is named by its own text, so a piece nobody changed is the same piece
//! wherever it moved, and is read once.

use core_base::fingerprint::file_hash;

use super::pattern::Span;
use super::syntax::{Item, ItemKind, Source, language_of};

/// The name of a piece: BLAKE3 of its kind, its signature and its body, each after its length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChunkHash(pub [u8; 32]);

/// What a piece is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChunkKind {
    Item(ItemKind),
    /// What stands between items: imports, a comment of the file, loose statements.
    Between,
    /// A file this reads no items of: the whole of it, never a window of it.
    File,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub hash: ChunkHash,
    pub kind: ChunkKind,
    pub name: String,
    pub qualified: String,
    pub signature: String,
    /// The text the piece is: of an item that holds others, without the ones it holds, which are pieces of their own.
    pub body: String,
    pub span: Span,
}

impl Chunk {
    fn of(
        kind: ChunkKind,
        item: Option<&Item>,
        signature: String,
        body: String,
        span: Span,
    ) -> Chunk {
        let kind_said = match kind {
            ChunkKind::Item(kind) => format!("{kind:?}"),
            other => format!("{other:?}"),
        };
        let mut said = Vec::new();
        for part in [&kind_said, &signature, &body] {
            said.extend_from_slice(&(part.len() as u64).to_le_bytes());
            said.extend_from_slice(part.as_bytes());
        }
        let (name, qualified) = item.map_or_else(Default::default, |item| {
            (item.name.clone(), item.qualified.clone())
        });
        Chunk {
            hash: ChunkHash(file_hash(&said)),
            kind,
            name,
            qualified,
            signature,
            body,
            span,
        }
    }
}

/// The pieces of a file, in order. Every letter that is no white space is in at least one of them.
pub fn chunks(path: &str, text: &str) -> Vec<Chunk> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    let Some(language) = language_of(path) else {
        let source = Source::read(text, super::syntax::Language::Script);
        return vec![Chunk::of(
            ChunkKind::File,
            None,
            String::new(),
            text.to_owned(),
            Span::of(&source, 0, text.len()),
        )];
    };
    let source = Source::read(text, language);
    let items = source.items();
    let pieces: Vec<usize> = (0..items.len())
        .filter(|at| items[*at].kind != ItemKind::Import)
        .collect();
    let mut found: Vec<Chunk> = pieces
        .iter()
        .map(|at| {
            let item = &items[*at];
            // What it holds is cut out of it, so a change of one method is no change of its class.
            let (mut body, mut from) = (String::new(), item.from);
            for held in pieces
                .iter()
                .map(|held| &items[*held])
                .filter(|held| held.holder == Some(*at))
            {
                body.push_str(&text[from..held.from.max(from)]);
                from = held.to;
            }
            body.push_str(&text[from..item.to]);
            Chunk::of(
                ChunkKind::Item(item.kind),
                Some(item),
                source.plain(item.modifiers.0, item.head.1),
                body,
                Span::of(&source, item.from, item.to),
            )
        })
        .collect();
    let mut from = 0;
    let top = pieces
        .iter()
        .map(|at| &items[*at])
        .filter(|item| item.holder.is_none())
        .map(|item| (item.from, item.to));
    for (start, end) in top.chain([(text.len(), text.len())]) {
        let between = &text[from..start.max(from)];
        if !between.trim().is_empty() {
            let at = from + (between.len() - between.trim_start().len());
            let body = between.trim().to_owned();
            let span = Span::of(&source, at, at + body.len());
            found.push(Chunk::of(
                ChunkKind::Between,
                None,
                String::new(),
                body,
                span,
            ));
        }
        from = end;
    }
    found.sort_by_key(|chunk| (chunk.span.from, std::cmp::Reverse(chunk.span.to)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const TEXT: &str = concat!(
        "//! A file.\n",
        "\n",
        "use a::b;\n",
        "use c;\n",
        "\n",
        "/// One.\n",
        "fn one() { 1 }\n",
        "\n",
        "/// Kept.\n",
        "impl Keep {\n",
        "    // First.\n",
        "    fn a(&self) {}\n",
        "\n",
        "    fn b(&self) {}\n",
        "}\n",
        "\n",
        "static LAST: u8 = 1;\n",
    );

    fn named(text: &str) -> Vec<(ChunkKind, String, ChunkHash)> {
        chunks("x.rs", text)
            .into_iter()
            .map(|chunk| (chunk.kind, chunk.qualified, chunk.hash))
            .collect()
    }

    #[test]
    fn code_weave_a_file_is_cut_at_its_items_with_their_comments_and_never_at_a_count_of_lines() {
        let pieces = chunks("x.rs", TEXT);
        let seen: Vec<(&str, usize, usize)> = pieces
            .iter()
            .map(|chunk| {
                (
                    chunk.qualified.as_str(),
                    chunk.span.first_line,
                    chunk.span.last_line,
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("", 1, 4),
                ("one", 6, 7),
                ("Keep", 9, 15),
                ("Keep::a", 11, 12),
                ("Keep::b", 14, 14),
                ("LAST", 17, 17)
            ]
        );
        assert!(pieces[1].body.starts_with("/// One.") && pieces[3].body.starts_with("// First."));
        assert!(
            !pieces[2].body.contains("fn a"),
            "what a holder holds is a piece of its own"
        );
        let long = format!("fn long() {{\n{}}}\n", "    step();\n".repeat(5_000));
        assert_eq!(
            chunks("x.rs", &long).len(),
            1,
            "a long function is one piece"
        );
        assert_eq!(
            chunks("notes.md", &long.repeat(2)).len(),
            1,
            "and so is a file whose items are not read"
        );
    }

    #[test]
    fn code_weave_a_change_of_one_method_is_a_change_of_that_piece_alone_wherever_the_rest_moved() {
        let (was, now) = (
            named(TEXT),
            named(
                &TEXT
                    .replace("use c;", "use c;\nuse d;")
                    .replace("fn b(&self) {}", "fn b(&self) { 1; }"),
            ),
        );
        let changed: Vec<&str> = was
            .iter()
            .zip(&now)
            .filter(|(was, now)| was.2 != now.2)
            .map(|(was, _)| was.1.as_str())
            .collect();
        assert_eq!(changed, ["", "Keep::b"]);
        let commented = named(&TEXT.replace("/// One.", "/// The one."));
        assert_eq!(
            was.iter()
                .zip(&commented)
                .filter(|(was, now)| was.2 != now.2)
                .count(),
            1,
            "the comment is the piece's"
        );
    }

    proptest! {
        /// Whatever a file holds, no letter of it is in no piece, and every span stands in the text.
        #[test]
        fn code_weave_the_pieces_hold_every_letter(parts in prop::collection::vec(prop::sample::select(vec![
            "fn a() {", "}", "{", "impl X {", "// c\n", "/* d", "*/", "use x;", "\n", "\n\n", "struct S;", "\"", "'", "'a", "é", "#[x]", "pub ", "mod m {", "class C {", "m() {", "=>", "`", "${", "export ", "const a = ", "(", ")", ";", "<", ">",
        ]), 0..24), script in any::<bool>()) {
            let text = parts.concat();
            let pieces = chunks(if script { "x.ts" } else { "x.rs" }, &text);
            for (at, letter) in text.char_indices().filter(|(_, letter)| !letter.is_whitespace()) {
                let held = pieces
                    .iter()
                    .any(|piece| (piece.span.from..piece.span.to).contains(&at));
                prop_assert!(held, "{letter:?} at {at} of {text:?}");
            }
        }
    }
}
