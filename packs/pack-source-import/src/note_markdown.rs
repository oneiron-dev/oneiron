// PORTED FROM crates/oneiron-server/src/files_intake/markdown.rs @ fc850abbb26
//! What `import notes` reads in one note: its YAML frontmatter, and the
//! `[[links]]` it makes outside code.
//!
//! Code is what CommonMark calls code: fenced blocks (also inside a block
//! quote or a list item), indented blocks outside lists, and inline spans,
//! which may run over the lines of one paragraph. This is a reader of the
//! common shapes, not a full CommonMark parser.

use std::collections::HashMap;

/// A `[[link]]` as written: its target, and whether it embeds (`![[...]]`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Link {
    /// The note it names, without an alias (`|...`), heading (`#...`) or
    /// block (`^...`). Empty for a link to a heading of the note itself.
    pub target: String,
    pub embed: bool,
}

/// What the frontmatter says about a note.
pub struct Front {
    /// `title`, else `name`.
    pub title: Option<String>,
    /// `type`, else `metadata.type`.
    pub label: Option<String>,
    /// `tags`, else `tag`, else `keywords`: a list, or one line with commas between them. Each without a leading
    /// `#`, once, at most [`FRONT_TAGS_CEILING`] of at most [`FRONT_TAG_BYTES`] bytes.
    pub tags: Vec<String>,
    /// `project`, else `collection`, else `category`.
    pub project: Option<String>,
    /// Every key and value as it decodes, each as it is, one `key: value`
    /// a line: an escape in the file can spell what its text does not show.
    pub decoded: String,
}

/// The most tags read from one note's front matter, and the most bytes of one.
pub const FRONT_TAGS_CEILING: usize = 256;
pub const FRONT_TAG_BYTES: usize = 64;

/// The tags a front matter value names: the items of a list, or the parts of one line between commas.
fn front_tags(value: Option<&serde_yaml_ng::Value>) -> Vec<String> {
    use serde_yaml_ng::Value;
    let scalar = |value: &Value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    };
    let stated: Vec<String> = match value {
        Some(Value::Sequence(items)) => items.iter().filter_map(scalar).collect(),
        Some(Value::String(line)) => line.split(',').map(str::to_owned).collect(),
        Some(other) => scalar(other).into_iter().collect(),
        None => Vec::new(),
    };
    let mut tags: Vec<String> = Vec::new();
    for tag in stated {
        let tag = tag.trim().trim_start_matches('#').trim();
        let mut end = tag.len().min(FRONT_TAG_BYTES);
        while !tag.is_char_boundary(end) {
            end -= 1;
        }
        let tag = tag[..end].trim_end();
        if !tag.is_empty()
            && !tags.iter().any(|kept| kept == tag)
            && tags.len() < FRONT_TAGS_CEILING
        {
            tags.push(tag.to_owned());
        }
    }
    tags
}

/// The YAML a note opens with, between a first line `---` and the next line
/// `---` or `...`, and the body after it. A byte-order mark is not part of
/// either.
pub fn split_frontmatter(text: &str) -> (Option<&str>, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(after) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (None, text);
    };
    let mut offset = 0;
    for line in after.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if bare == "---" || bare == "..." {
            return (Some(&after[..offset]), &after[offset + line.len()..]);
        }
        offset += line.len();
    }
    (None, text)
}

/// The frontmatter's title and type; `None` when it is not YAML.
pub fn frontmatter(yaml: &str) -> Option<Front> {
    let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(yaml).ok()?;
    let mut decoded = String::new();
    write_decoded(&value, &mut decoded);
    let text = |value: Option<&serde_yaml_ng::Value>| {
        value
            .and_then(serde_yaml_ng::Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    Some(Front {
        title: text(value.get("title")).or_else(|| text(value.get("name"))),
        label: text(value.get("type")).or_else(|| {
            text(
                value
                    .get("metadata")
                    .and_then(|metadata| metadata.get("type")),
            )
        }),
        tags: front_tags(
            ["tags", "tag", "keywords"]
                .into_iter()
                .find_map(|key| value.get(key).filter(|value| !value.is_null())),
        ),
        project: ["project", "collection", "category"]
            .into_iter()
            .find_map(|key| text(value.get(key))),
        decoded,
    })
}

/// Every key and value of `value` as it is, a nested map's or list's on
/// lines of their own. Never written out as YAML again: that would escape a
/// control character again, and the token beside it with it.
fn write_decoded(value: &serde_yaml_ng::Value, out: &mut String) {
    use serde_yaml_ng::Value;
    match value {
        Value::Null => {}
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => out.push_str(&number.to_string()),
        Value::String(text) => out.push_str(text),
        Value::Sequence(items) => {
            for item in items {
                out.push('\n');
                write_decoded(item, out);
            }
        }
        Value::Mapping(fields) => {
            for (key, value) in fields {
                out.push('\n');
                write_decoded(key, out);
                out.push_str(": ");
                write_decoded(value, out);
            }
        }
        Value::Tagged(tagged) => {
            out.push_str(&tagged.tag.to_string());
            out.push(' ');
            write_decoded(&tagged.value, out);
        }
    }
}

/// Every `[[link]]` in `body` outside code.
#[must_use]
pub fn wikilinks(body: &str) -> Vec<Link> {
    wikilinks_with_read_ahead(body).0
}

/// [`wikilinks`], with the bytes the link scan read ahead of where it stood: at most a few times the body's
/// length, since each paragraph is read in one pass.
#[must_use]
pub fn wikilinks_with_read_ahead(body: &str) -> (Vec<Link>, usize) {
    wikilinks_bounded(body, usize::MAX)
}

/// The same scan for a landed note: stop collecting at the limit, not after allocating all links.
pub(crate) fn wikilinks_bounded(body: &str, limit: usize) -> (Vec<Link>, usize) {
    let mut read_ahead = 0_usize;
    let mut links = Vec::new();
    let mut paragraph = String::new();
    let mut fence: Option<Fence> = None;
    let mut indented_code = false;
    let mut in_list = false;
    // Where the current list item's content starts.
    let mut item_column = 0;
    let mut after_blank = true;
    // Whether the line before was a heading, a rule or a closing fence that
    // stood on its own (`own_block` below).
    let mut after_block = false;
    for line in body.lines() {
        if links.len() == limit {
            break;
        }
        let line = expand_prefix(line);
        let block_before = std::mem::take(&mut after_block);
        if let Some(open) = fence {
            // A fence ends with its closing line, or with the quote or list
            // item it opened in. Quote markers past its own are code.
            let (depth, inner) = unquote(&line, Some(open.depth));
            let content = inner.trim_start();
            let item_ended = open
                .item_column
                .is_some_and(|column| !content.is_empty() && indent(inner) < column);
            if depth == open.depth && !item_ended {
                if run(content, open.mark) >= open.len
                    && content.trim_start_matches(open.mark).trim().is_empty()
                {
                    fence = None;
                    after_block = open.own_block && at_margin(inner, content);
                }
                continue;
            }
            fence = None;
            in_list &= !item_ended;
        }
        let (depth, inner) = unquote(&line, None);
        let indent = indent(inner);
        let mut content = inner.trim_start();
        if content.is_empty() {
            span_links(
                &std::mem::take(&mut paragraph),
                &mut links,
                &mut read_ahead,
                limit,
            );
            after_blank = true;
            continue;
        }
        if indented_code && indent >= 4 {
            continue;
        }
        indented_code = false;
        // Indented code cannot interrupt a paragraph. It follows a blank
        // line, or a heading, rule or closed fence that stood on its own.
        if indent >= 4
            && !in_list
            && paragraph.is_empty()
            && (after_blank || (block_before && depth == 0))
        {
            indented_code = true;
            continue;
        }
        let mut item = false;
        if let Some(rest) = list_item(content).filter(|_| !thematic_break(content)) {
            span_links(
                &std::mem::take(&mut paragraph),
                &mut links,
                &mut read_ahead,
                limit,
            );
            in_list = true;
            item = true;
            let text = rest.trim_start();
            item_column = indent + content.len() - text.len() + usize::from(text.is_empty());
            content = text;
        } else if indent < 2 && after_blank {
            in_list = false;
        }
        // A block at the margin, outside any quote, with no text before it
        // and no item opened on its line, stands on its own. Any other is
        // left to the blank-line rule: where the text, item or quote around
        // it ends (raw HTML, a lazy line, a nested item) is past what this
        // reader tracks, and its next line may be theirs.
        let own_block = !item && depth == 0 && paragraph.is_empty() && at_margin(inner, content);
        after_blank = false;
        // A `===` line under a paragraph makes it a heading, which ends there.
        if !paragraph.is_empty() && content.trim_end().chars().all(|c| c == '=') {
            span_links(
                &std::mem::take(&mut paragraph),
                &mut links,
                &mut read_ahead,
                limit,
            );
            continue;
        }
        // A rule or a heading is a block of its own, and one at the margin
        // ends a list.
        if thematic_break(content) || heading(content) {
            span_links(
                &std::mem::take(&mut paragraph),
                &mut links,
                &mut read_ahead,
                limit,
            );
            span_links(content, &mut links, &mut read_ahead, limit);
            in_list &= item || indent >= 2;
            after_block = own_block;
            continue;
        }
        if let Some(mark) = fence_mark(content)
            && (indent < 4 || in_list)
        {
            span_links(
                &std::mem::take(&mut paragraph),
                &mut links,
                &mut read_ahead,
                limit,
            );
            in_list &= item || indent >= 2;
            fence = Some(Fence {
                mark,
                len: run(content, mark),
                depth,
                item_column: in_list.then_some(item_column),
                own_block,
            });
            continue;
        }
        paragraph.push_str(content);
        paragraph.push('\n');
    }
    span_links(&paragraph, &mut links, &mut read_ahead, limit);
    (links, read_ahead)
}

/// An open code fence: its character and length, the block-quote depth it
/// opened at, where the content of the list item it opened in starts, and
/// whether it opened as a block on its own.
#[derive(Clone, Copy)]
struct Fence {
    mark: char,
    len: usize,
    depth: usize,
    item_column: Option<usize>,
    own_block: bool,
}

/// The line with the tabs among its leading spaces and quote markers
/// expanded to the columns they reach, so a marker's padding and the indent
/// after it are counted where they stand.
fn expand_prefix(line: &str) -> std::borrow::Cow<'_, str> {
    let lead = line
        .find(|c: char| !matches!(c, ' ' | '\t' | '>'))
        .unwrap_or(line.len());
    if !line[..lead].contains('\t') {
        return line.into();
    }
    let mut out = String::with_capacity(line.len() + 8);
    for c in line[..lead].chars() {
        if c == '\t' {
            let to = 4 - out.len() % 4;
            out.extend(std::iter::repeat_n(' ', to));
        } else {
            out.push(c);
        }
    }
    out.push_str(&line[lead..]);
    out.into()
}

/// A line without up to `most` block-quote markers (all of them when
/// `None`), each with the one space after it, and how many it had.
fn unquote(line: &str, most: Option<usize>) -> (usize, &str) {
    let mut rest = line;
    let mut depth = 0;
    while most.is_none_or(|most| depth < most) {
        let trimmed = rest.trim_start_matches(' ');
        if rest.len() - trimmed.len() > 3 {
            break;
        }
        let Some(inner) = trimmed.strip_prefix('>') else {
            break;
        };
        depth += 1;
        rest = inner.strip_prefix(' ').unwrap_or(inner);
    }
    (depth, rest)
}

/// Whether `content`, the rest of `inner`, starts in its first two columns
/// behind spaces and tabs only. CommonMark indents a block marker with
/// those alone, so one behind other whitespace (U+00A0) is text.
fn at_margin(inner: &str, content: &str) -> bool {
    let lead = &inner[..inner.len() - content.len()];
    lead.bytes().all(|b| b == b' ' || b == b'\t') && indent(lead) < 2
}

/// Columns of leading whitespace; a tab moves to the next multiple of four.
fn indent(line: &str) -> usize {
    let mut columns = 0;
    for c in line.chars() {
        match c {
            ' ' => columns += 1,
            '\t' => columns += 4 - columns % 4,
            _ => break,
        }
    }
    columns
}

fn run(text: &str, mark: char) -> usize {
    text.chars().take_while(|&c| c == mark).count()
}

/// The fence character `content` opens a code block with: three or more
/// backticks (and none after them) or tildes.
fn fence_mark(content: &str) -> Option<char> {
    ['`', '~'].into_iter().find(|&mark| {
        run(content, mark) >= 3 && (mark == '~' || !content.trim_start_matches('`').contains('`'))
    })
}

/// `---`, `***` or `___`, spaces allowed between.
fn thematic_break(content: &str) -> bool {
    ['-', '*', '_'].into_iter().any(|mark| {
        content.chars().filter(|&c| c == mark).count() >= 3
            && content.chars().all(|c| c == mark || c == ' ' || c == '\t')
    })
}

/// An ATX heading: one to six `#` and a space, or nothing after them.
fn heading(content: &str) -> bool {
    let marks = run(content, '#');
    (1..=6).contains(&marks)
        && content[marks..]
            .chars()
            .next()
            .is_none_or(|c| c == ' ' || c == '\t')
}

/// The rest of a line that opens a list item (`-`, `*`, `+`, or `1.` / `1)`,
/// then a space or nothing).
fn list_item(content: &str) -> Option<&str> {
    let digits = content.chars().take_while(char::is_ascii_digit).count();
    let rest = if (1..=9).contains(&digits) {
        content[digits..].strip_prefix(['.', ')'])?
    } else {
        content.strip_prefix(['-', '*', '+'])?
    };
    (rest.is_empty() || rest.starts_with([' ', '\t'])).then_some(rest)
}

/// The links in one paragraph's text, skipping its inline code spans and
/// escaped brackets. A span runs from a run of backticks to the next run of
/// exactly as many; a run with no match is plain text.
///
/// One pass: the scan keeps where the next `]]` is and which backtick runs
/// lie ahead (as cmark does), so it never searches the same bytes twice for
/// either.
fn span_links(text: &str, links: &mut Vec<Link>, read_ahead: &mut usize, limit: usize) {
    let bytes = text.as_bytes();
    // The first `]]` at or after where one was last looked for; `Some(None)`
    // once none is left.
    let mut closing: Option<Option<usize>> = None;
    // The last start of each length of backtick run seen ahead, and whether
    // a search for a closing run has reached the end: past that, a length
    // not seen beyond an opening run has no match.
    let mut runs: HashMap<usize, usize> = HashMap::new();
    let mut runs_seen = false;
    let mut escaped = None;
    let mut at = 0;
    while at < bytes.len() && links.len() < limit {
        // A backslash makes the punctuation after it plain text.
        if bytes[at] == b'\\' && bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) {
            escaped = Some(at + 1);
            at += 2;
            continue;
        }
        if bytes[at] == b'`' {
            let ticks = bytes[at..].iter().take_while(|&&b| b == b'`').count();
            let after = at + ticks;
            let mut close = None;
            if !runs_seen || runs.get(&ticks).is_some_and(|&last| last >= after) {
                let mut probe = after;
                while probe < bytes.len() {
                    if bytes[probe] == b'`' {
                        let found = bytes[probe..].iter().take_while(|&&b| b == b'`').count();
                        let last = runs.entry(found).or_insert(probe);
                        *last = (*last).max(probe);
                        if found == ticks {
                            close = Some(probe + found);
                            break;
                        }
                        probe += found;
                    } else {
                        probe += 1;
                    }
                }
                reading(read_ahead, probe - after);
                runs_seen |= close.is_none();
            }
            at = close.unwrap_or(after);
            continue;
        }
        if bytes[at..].starts_with(b"[[") {
            let start = at + 2;
            let end = match closing {
                Some(Some(end)) if end >= start => Some(end),
                Some(None) => None,
                _ => {
                    let found = text[start..].find("]]").map(|end| start + end);
                    reading(read_ahead, found.map_or(text.len(), |end| end + 2) - start);
                    closing = Some(found);
                    found
                }
            };
            if let Some(end) = end {
                let inner = &text[start..end];
                let stop = inner.find(['[', '\n']);
                reading(read_ahead, stop.map_or(inner.len(), |stop| stop + 1));
                if stop.is_none() {
                    links.push(Link {
                        target: inner
                            .split(['|', '#', '^'])
                            .next()
                            .expect("split yields a segment")
                            .trim()
                            .to_owned(),
                        embed: at > 0 && bytes[at - 1] == b'!' && escaped != Some(at - 1),
                    });
                    at = end + 2;
                    continue;
                }
            }
        }
        at += 1;
    }
}

/// Counts `bytes` the link scan read ahead of where it stands.
fn reading(read_ahead: &mut usize, bytes: usize) {
    *read_ahead = read_ahead.saturating_add(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_prose_contributes_wikilinks() {
        let check = |input: &str, expected: &[&str]| {
            let (_, body) = split_frontmatter(input);
            let links = wikilinks(body);
            let targets: Vec<_> = links.iter().map(|link| link.target.as_str()).collect();
            assert_eq!(targets, expected, "{input:?}");
        };
        for input in [
            "Before `code\n[[a]]\ncode` after [[b]].\n",
            "Example:\n\n    [[a]]\n\n[[b]]\n",
            "> ```\n> [[a]]\n> ```\n> [[b]]\n",
            "\u{feff}~~~\n[[a]]\n~~~\n[[b]]\n",
            "# Heading `\nSee [[b]] and `.\n",
            "- a `x\n- b [[b]] `y\n",
            "- ```\n  [[a]]\n  ```\n\n[[b]]\n",
            "> ```\n> [[a]]\n\n[[b]]\n",
            "- - -\n\n    [[a]]\n\n[[b]]\n",
            "- item\n# Heading\n\n    [[a]]\n\n[[b]]\n",
            ">\t[[b]]\n",
            "- # Heading `\n  See [[b]] and `.\n",
            "> > ```\n> > [[a]]\n> [[b]]\n",
            "```\n> ```\n[[a]]\n```\n[[b]]\n",
            "> \t[[b]]\n",
            "- ```\n  [[a]]\n\n[[b]]\n",
            "- ```\n  [[a]]\n\n [[b]]\n",
            "1. ```\n   [[a]]\n\n  [[b]]\n",
            "1. ```\n   [[a]]\n   ```\n   [[b]]\n",
            "Heading `\n===\nSee [[b]] and `.\n",
        ] {
            check(input, &["b"]);
        }
        for input in [
            "- item\n\n    more [[a]]\n",
            "- item\n    [[a]]\n",
            "text\n    [[a]]\n",
        ] {
            check(input, &["a"]);
        }
        check(
            "[[a|alias]] ![[b.png]] [[#here]] [[c#h]]",
            &["a", "b.png", "", "c"],
        );
        check("`` a ` [[x]] `` [[y]] ``unclosed [[z]]", &["y", "z"]);
        check("\\[[a]] [[b]] \\`[[c]]`", &["b", "c"]);
        for input in [
            ">\t  [[a]]\n",
            "# Heading\n    [[alpha]]\n",
            "```\ncode\n```\n    [[alpha]]\n",
            "~~~\ncode\n~~~\n    [[alpha]]\n    [[beta]]\n",
            "***\n    [[alpha]]\n",
            "1. item\n  > # Heading\n\n    [[alpha]]\n",
        ] {
            check(input, &[]);
        }
        for input in [
            "Text and\n    [[alpha]]\n",
            "# Heading\nText and\n    [[alpha]]\n",
            "- item\n  > # Heading\n    [[alpha]]\n",
            "- item\n  > ***\n    [[alpha]]\n",
            "- item\n  > ```\n  > [[a]]\n  > ```\n    [[alpha]]\n",
            "- item\n  > - ```\n  >   code\n  > [[alpha]]\n",
            "Text\n    ===\n    [[alpha]]\n",
            "Text\n> ===\n>     [[alpha]]\n",
            "<div>\n# Heading\n    [[alpha]]\n</div>\n",
            "- item\n  - ```\n    code\n  # Heading\n    [[alpha]]\n",
            "- item\n  > # Heading\n  # Heading\n    [[alpha]]\n",
            "\u{a0}# Heading\n    [[alpha]]\n",
            "- item\n\n  > # Heading\n  >     code\n    [[alpha]]\n",
        ] {
            check(input, &["alpha"]);
        }
        let links = wikilinks(r"\![[page]] ![[page]] \\![[page]]");
        let embeds: Vec<_> = links.iter().map(|link| link.embed).collect();
        assert_eq!(embeds, [false, true, true]);
    }

    // Guard the linear scan on paragraphs with no matching close.
    #[test]
    fn a_paragraph_is_read_in_one_pass() {
        let mib = 1 << 20;
        let paragraphs = [
            format!("x{}", "[".repeat(mib)),
            format!("{}]]", "[".repeat(mib)),
            // Runs of 1448 backticks down to one: none has a closer.
            (1..=1448).rev().fold("x ".to_owned(), |text, ticks| {
                text + &"`".repeat(ticks) + " "
            }),
        ];
        for paragraph in paragraphs {
            let (links, read_ahead) = wikilinks_with_read_ahead(&paragraph);
            assert!(
                read_ahead <= 4 * paragraph.len(),
                "the link scan read a paragraph more than once"
            );
            assert!(links.iter().all(|link| link.target.is_empty()));
        }
    }

    #[test]
    fn front_matter_names_tags_and_a_project() {
        let front = |yaml: &str| frontmatter(yaml).expect("yaml");
        let listed = front(
            "title: Tides\ntype: hub\ntags: [harbour, '#tides', harbour, 7]\nproject: Harbour log\n",
        );
        assert_eq!(listed.tags, ["harbour", "tides", "7"]);
        assert_eq!(listed.project.as_deref(), Some("Harbour log"));
        assert_eq!(
            front("tags: harbour, tides ,, boats\n").tags,
            ["harbour", "tides", "boats"]
        );
        assert_eq!(front("tag: harbour\ncollection: Logs\n").tags, ["harbour"]);
        assert_eq!(
            front("tag: harbour\ncollection: Logs\n").project.as_deref(),
            Some("Logs")
        );
        assert_eq!(
            front("keywords:\n  - a\n  - b\ncategory: Notes\n").tags,
            ["a", "b"]
        );
        assert_eq!(
            front("keywords:\n  - a\ncategory: Notes\n")
                .project
                .as_deref(),
            Some("Notes")
        );
        let none = front("title: Tides\n");
        assert!(none.tags.is_empty() && none.project.is_none());
        let many: Vec<String> = (0..FRONT_TAGS_CEILING + 9)
            .map(|n| format!("t{n}"))
            .collect();
        assert_eq!(
            front(&format!("tags: [{}]\n", many.join(", "))).tags.len(),
            FRONT_TAGS_CEILING
        );
        let long = front(&format!("tags: [{}]\n", "é".repeat(FRONT_TAG_BYTES)));
        assert!(long.tags[0].len() <= FRONT_TAG_BYTES && long.tags[0].chars().all(|c| c == 'é'));
    }
}
