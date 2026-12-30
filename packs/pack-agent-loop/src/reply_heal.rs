// PORTED FROM crates/oneiron/src/engine_executor/wire.rs @ fc850abbb26
//! The split of a model's reply into its program and its speech, and the heal.
//!
//! The model writes bare executable source (TypeScript or JavaScript). The heal removes PACKAGING once and never
//! trusts console text the model wrote: a console block is deleted outright, not compared, kept or merged; the
//! sandbox's own console is the only console (LOOP-I4). The order is fixed and each wrapper goes at most once:
//!
//! 1. a reply must have finished cleanly; its text parts are joined with a newline;
//! 2. the reply is split into a program candidate and a trailing region (the speech);
//! 3. the trailing region's console blocks go, and what is left, trimmed, is the speech;
//! 4. outer whitespace is trimmed from the candidate: this trim ALONE sets `trimmed_transport_whitespace`;
//! 5. one whole markdown fence is stripped, its language token ignored;
//! 6. the candidate's console blocks at depth 0 go;
//! 7. one whole `<exec>` / `</exec>` wrapper is stripped, never twice, and console blocks directly inside it go;
//! 8. the interior is trimmed once more (no repair mark) and passes the structural gate.
//!
//! A reply that still does not parse comes back as a [`HealRefusal`], whose reason goes back to the model.

use oxc_allocator::Allocator;
use oxc_ast::ast::{RegExpLiteral, StringLiteral, TemplateElement};
use oxc_ast_visit::Visit;
use oxc_parser::Parser;
use oxc_span::{SourceType, Span};
use serde::{Deserialize, Serialize};

/// Line-oriented markdown fence delimiter. The language token after it is inert: `ts`, `js`, `readscript` and any
/// other tag follow the same path.
pub const CODE_FENCE: &str = "```";
/// The line that opens the one wrapper the heal strips.
pub const EXEC_OPEN: &str = "<exec>";
/// The line that closes it.
pub const EXEC_CLOSE: &str = "</exec>";
/// A console block the model wrote opens with this; it is always deleted.
pub const CONSOLE_OPEN: &str = "<console>";
/// And closes with this.
pub const CONSOLE_CLOSE: &str = "</console>";
/// The most bytes of one reply the heal reads. A longer reply is refused before any scan: no model's output is
/// near it, and the scans below keep a copy of their input.
pub const REPLY_BYTES_MAX: usize = 4 * 1024 * 1024;

/// What the heal repaired in one reply; kept with the step and the correction record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireRepairs {
    pub trimmed_transport_whitespace: bool,
    pub stripped_code_fence: bool,
    pub stripped_exec_wrapper: bool,
    pub discarded_console_blocks: u32,
}

impl WireRepairs {
    /// Whether any repair was made. Reads the marks only, so it holds for a refused reply too (FIX 4412).
    #[must_use]
    pub const fn healed(self) -> bool {
        self.trimmed_transport_whitespace
            || self.stripped_code_fence
            || self.stripped_exec_wrapper
            || self.discarded_console_blocks != 0
    }
}

/// One reply, healed onto the bare wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealedReply {
    /// The only source the sandbox runs.
    pub code: String,
    /// The speech after the program (the implicit speak); never part of `code` and never console.
    pub trailing_speak: Option<String>,
}

/// Why a reply could not be healed. Its [`HealRefusal::reason`] is the text the model reads at its next step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealRefusal {
    NotFinishedCleanly,
    UnpairedFence,
    UnterminatedConsoleBlock,
    MissingProgram,
    WirePackagingKept,
    SecondProgramTrailed,
    DiscardCountOverflow,
    ReplyTooLarge,
}

impl HealRefusal {
    /// The stable reason, word for word as the old executor gave it.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NotFinishedCleanly => "executor LLM response did not finish cleanly",
            Self::UnpairedFence => "executor LLM response has an unpaired code fence",
            Self::UnterminatedConsoleBlock => "executor LLM response has an unterminated console block",
            Self::MissingProgram => "executor LLM response missing program",
            Self::WirePackagingKept => "executor LLM response kept wire packaging after healing",
            Self::SecondProgramTrailed => "executor LLM response trailed a second program instead of prose",
            Self::DiscardCountOverflow => "executor discarded console blocks",
            Self::ReplyTooLarge => "executor LLM response is past the heal's ceiling REPLY_BYTES_MAX (4 MiB)",
        }
    }
}

/// A reply's heal: the repairs made (also those made before a refusal, FIX 4412) and the healed reply or why not.
pub type HealOutcome = (WireRepairs, Result<HealedReply, HealRefusal>);

/// Heals one reply given as its text parts (the reasoning, tool and media parts left out by the caller), joined
/// with a newline. A reply that did not finish cleanly is refused before anything else.
#[must_use]
pub fn heal_reply(finished_cleanly: bool, text_parts: &[&str]) -> HealOutcome {
    if !finished_cleanly {
        return (WireRepairs::default(), Err(HealRefusal::NotFinishedCleanly));
    }
    let joined_len = text_parts
        .iter()
        .fold(text_parts.len().saturating_sub(1), |sum, part| sum.saturating_add(part.len()));
    if joined_len > REPLY_BYTES_MAX {
        return (WireRepairs::default(), Err(HealRefusal::ReplyTooLarge));
    }
    heal_reply_text(&text_parts.join("\n"))
}

/// [`heal_reply`] over the text of a reply that finished cleanly (the view after the hooks; no copy made, FIX 448).
#[must_use]
pub fn heal_reply_text(text: &str) -> HealOutcome {
    let mut repairs = WireRepairs::default();
    let healed = heal_into(text, &mut repairs);
    (repairs, healed)
}

fn heal_into(text: &str, repairs: &mut WireRepairs) -> Result<HealedReply, HealRefusal> {
    if text.len() > REPLY_BYTES_MAX {
        return Err(HealRefusal::ReplyTooLarge);
    }
    let (candidate, trailing) = partition_reply(text);
    // Each scan adds every block it discarded to the shared count, a scan that later refuses included (FIX 4412).
    let cleaned_trailing =
        discard_console_blocks_into(trailing, ConsoleRegion::Trailing, &mut repairs.discarded_console_blocks)?;
    let trailing_speak = cleaned_trailing.trim();

    let trimmed = candidate.trim();
    repairs.trimmed_transport_whitespace = trimmed.len() != candidate.len();

    let unfenced = match strip_one_whole_fence(trimmed)? {
        Some(interior) => {
            repairs.stripped_code_fence = true;
            interior
        }
        None => trimmed,
    };
    let deconsoled =
        discard_console_blocks_into(unfenced, ConsoleRegion::Candidate, &mut repairs.discarded_console_blocks)?;
    let unwrapped = match strip_one_whole_exec_wrapper(&deconsoled) {
        Some(interior) => {
            repairs.stripped_exec_wrapper = true;
            // Once the outer wrapper is gone, console blocks directly inside it are packaging too. One scan; a
            // nested second wrapper still protects its body and reaches the gate.
            discard_console_blocks_into(interior, ConsoleRegion::Candidate, &mut repairs.discarded_console_blocks)?
        }
        None => deconsoled,
    };

    let code = unwrapped.trim();
    structural_gate(code, trailing_speak)?;
    Ok(HealedReply {
        code: code.to_owned(),
        trailing_speak: (!trailing_speak.is_empty()).then(|| trailing_speak.to_owned()),
    })
}

/// Where the program candidate ends and the trailing region begins. A reply that OPENS with a whole fence hands
/// everything after that fence's closer line to the speech; anything else is one candidate, so prose the split
/// cannot classify stays before the code for the sandbox to parse. Two sibling fences split the same way and the
/// second reaches the gate as residual structure: they are never joined into one source.
fn partition_reply(text: &str) -> (&str, &str) {
    if let Some((first, speech)) = text.trim_start().split_once('\n')
        && matches!(first.trim(), "rest()" | "rest();")
    {
        return (first, speech);
    }
    if !text.trim_start().starts_with(CODE_FENCE) {
        return (text, "");
    }
    let lines = reply_lines(text);
    let Some(opener) = lines.iter().position(|line| !line.text.trim().is_empty()) else {
        return (text, "");
    };
    let Some(offset) = lines[opener + 1..].iter().position(|line| line.text.trim() == CODE_FENCE) else {
        return (text, "");
    };
    let split = lines[opener + 1 + offset].end;
    (&text[..split], &text[split..])
}

/// Removes ONE whole fence: the opener the whole first non-empty line, the closer the whole last one; both
/// delimiter lines go with their terminators. The language token is ignored (a tag proves no parse). A lone
/// delimiter is its own first and last line: no pair, no interior, so it is refused.
fn strip_one_whole_fence(input: &str) -> Result<Option<&str>, HealRefusal> {
    if !input.trim_start().starts_with(CODE_FENCE) {
        return Ok(None);
    }
    let lines = reply_lines(input);
    let Some(first) = lines.iter().position(|line| !line.text.trim().is_empty()) else {
        return Ok(None);
    };
    let last = lines
        .iter()
        .rposition(|line| !line.text.trim().is_empty())
        .expect("the opener is non-empty");
    if last == first {
        return Err(HealRefusal::UnpairedFence);
    }
    if lines[last].text.trim() != CODE_FENCE {
        return Ok(None);
    }
    Ok(Some(&input[lines[first + 1].start..lines[last].start]))
}

/// Removes ONE whole `<exec>` wrapper by the fence's byte rule. Exactly one pair and never recursive, so a nested
/// second wrapper survives and the gate refuses it.
fn strip_one_whole_exec_wrapper(input: &str) -> Option<&str> {
    if !input.trim_start().starts_with(EXEC_OPEN) {
        return None;
    }
    let lines = reply_lines(input);
    let first = lines.iter().position(|line| !line.text.trim().is_empty())?;
    let last = lines.iter().rposition(|line| !line.text.trim().is_empty())?;
    if first == last || lines[first].text.trim() != EXEC_OPEN || lines[last].text.trim() != EXEC_CLOSE {
        return None;
    }
    Some(&input[lines[first + 1].start..lines[last].start])
}

/// The gate every healed reply passes: structure that survived the one-time heal is not guessed at. It checks
/// wire structure only; the sandbox's parser checks the source.
fn structural_gate(code: &str, trailing_speak: &str) -> Result<(), HealRefusal> {
    if code.is_empty() && trailing_speak.is_empty() {
        return Err(HealRefusal::MissingProgram);
    }
    if has_wire_structure_in_source(code) {
        return Err(HealRefusal::WirePackagingKept);
    }
    if trailing_speak.lines().map(str::trim_start).any(starts_with_wire_token) {
        return Err(HealRefusal::SecondProgramTrailed);
    }
    Ok(())
}

/// Check the actual bytes going to the sandbox, not the view used to locate console blocks.
/// With no wire-shaped line there is nothing to parse. On a syntax error no token is hidden.
fn has_wire_structure_in_source(text: &str) -> bool {
    let mut protected = None;
    let mut end = 0;
    for line in text.split_inclusive('\n') {
        end += line.len();
        let rest = line.trim_start();
        if starts_with_wire_token(rest) {
            let spans = protected.get_or_insert_with(|| Protected::parse(text).unwrap_or_default());
            if !spans.contains(end - rest.len()) {
                return true;
            }
        }
    }
    false
}

fn starts_with_wire_token(text: &str) -> bool {
    [EXEC_OPEN, EXEC_CLOSE, CONSOLE_OPEN, CONSOLE_CLOSE, CODE_FENCE]
        .iter()
        .any(|token| text.starts_with(token))
}

/// One line with the byte spans the one-shot strippers need.
struct ReplyLine<'a> {
    text: &'a str,
    /// Where the line's content begins.
    start: usize,
    /// Just past its content, before its terminator (`\n` or `\r\n`).
    end: usize,
}

fn reply_lines(input: &str) -> Vec<ReplyLine<'_>> {
    let mut lines = Vec::new();
    let mut start = 0_usize;
    loop {
        let Some(offset) = input[start..].find('\n') else {
            lines.push(ReplyLine { text: &input[start..], start, end: input.len() });
            return lines;
        };
        let newline = start + offset;
        let end = if newline > start && input.as_bytes()[newline - 1] == b'\r' { newline - 1 } else { newline };
        lines.push(ReplyLine { text: &input[start..end], start, end });
        start = newline + 1;
    }
}

/// Which half of a split reply a console scan walks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleRegion {
    /// The program candidate: source, so the scan tracks literals, comments and `<exec>` depth, and deletes console
    /// blocks only at depth 0 and at a line start.
    Candidate,
    /// The speech: prose, so no source state (an apostrophe must not open a string that hides a forged block),
    /// and a whole console block is deleted even inline after words.
    Trailing,
}

/// Disjoint byte spans, ordered after visiting (quasis are visited before expressions).
#[derive(Default)]
struct Protected(Vec<Span>);

impl<'a> Visit<'a> for Protected {
    fn visit_string_literal(&mut self, literal: &StringLiteral<'a>) {
        self.0.push(literal.span);
    }

    fn visit_reg_exp_literal(&mut self, literal: &RegExpLiteral<'a>) {
        self.0.push(literal.span);
    }

    fn visit_template_element(&mut self, quasi: &TemplateElement<'a>) {
        // Oxc excludes the delimiters. The visitor walks each ${...} as code in its own right.
        self.0.push(quasi.span);
    }
}

impl Protected {
    fn parse(text: &str) -> Result<Self, Option<usize>> {
        let allocator = Allocator::default();
        let ret = Parser::new(&allocator, text, SourceType::ts()).parse();
        if ret.fatal_error || !ret.diagnostics.is_empty() {
            let first_error = ret
                .diagnostics
                .iter()
                .flat_map(|diagnostic| &diagnostic.labels)
                .map(|label| label.offset() as usize)
                .min();
            return Err(first_error);
        }
        let mut spans = Self(ret.program.comments.iter().map(|comment| comment.span).collect());
        spans.visit_program(&ret.program);
        spans.0.sort_unstable_by_key(|span| span.start);
        Ok(spans)
    }

    fn contains(&self, at: usize) -> bool {
        let next = self.0.partition_point(|span| span.end as usize <= at);
        self.0.get(next).is_some_and(|span| span.start as usize <= at)
    }

    /// A fatal TS error loses the AST, and `<console>` can parse as a type assertion
    /// with the error much later. Probe just the `<` with NUL: ordinary data inside a
    /// comment or literal, but an OXC error at that exact byte in code. No delimiters
    /// between tags are touched until OXC identifies the opener as packaging.
    fn candidate(input: &str) -> Self {
        let mut view = input.as_bytes().to_vec();
        let mut end = 0;
        for line in input.split_inclusive('\n') {
            end += line.len();
            let rest = line.trim_start();
            if [EXEC_OPEN, EXEC_CLOSE, CONSOLE_OPEN].iter().any(|tag| rest.starts_with(tag)) {
                view[end - rest.len()] = 0;
            }
        }
        loop {
            let text = str::from_utf8(&view).expect("whole wire ranges replaced by ASCII");
            let at = match Self::parse(text) {
                Ok(spans) => return spans,
                Err(Some(at)) if view.get(at) == Some(&0) => at,
                Err(_) => break,
            };
            let Some(end) = wire_run_end(input, at) else { break };
            // Each retry consumes at least the marker that caused this diagnostic.
            for byte in &mut view[at..end] {
                if !matches!(*byte, b'\n' | b'\r') {
                    *byte = b' ';
                }
            }
        }
        // If even the original is broken, no token is hidden from ConsoleScanner.
        Self::parse(input).unwrap_or_default()
    }
}

/// Include glued siblings without reparsing a long line for each one. Stop at
/// intervening source: only a fresh parse can tell whether the next tag is data.
fn wire_run_end(input: &str, start: usize) -> Option<usize> {
    let mut end = start;
    let mut at = start;
    loop {
        let rest = &input[at..];
        if rest.starts_with(CONSOLE_OPEN) {
            end = console_block_end(input, at)?;
            at = input.len() - input[end..].trim_start().len();
        } else if rest.starts_with(EXEC_CLOSE) {
            end = at + EXEC_CLOSE.len();
            at = end;
        } else if rest.starts_with(EXEC_OPEN) {
            return Some(at + EXEC_OPEN.len());
        } else {
            return (end > start).then_some(end);
        }
    }
}

fn console_block_end(input: &str, at: usize) -> Option<usize> {
    let body = at + CONSOLE_OPEN.len();
    Some(body + input[body..].find(CONSOLE_CLOSE)? + CONSOLE_CLOSE.len())
}

/// Deletes the top-level `<console>` blocks of `input` and counts them. The bytes are dropped, never kept. An opener
/// with no closer in its region is refused, never speech.
///
/// # Errors
///
/// [`HealRefusal::UnterminatedConsoleBlock`], or a count past `u32`.
pub fn discard_console_blocks(input: &str, region: ConsoleRegion) -> Result<(String, u32), HealRefusal> {
    let mut discarded = 0;
    let out = discard_console_blocks_into(input, region, &mut discarded)?;
    Ok((out, discarded))
}

/// As [`discard_console_blocks`], adding each discard to `discarded` as it goes: a scan that refuses a later block
/// still counts those it already discarded (FIX 4412).
fn discard_console_blocks_into(input: &str, region: ConsoleRegion, discarded: &mut u32) -> Result<String, HealRefusal> {
    if !input.contains(CONSOLE_OPEN) {
        return Ok(input.to_owned());
    }
    let mut scanner = ConsoleScanner {
        input,
        region,
        out: String::with_capacity(input.len()),
        discarded: 0,
        protected: match region {
            ConsoleRegion::Candidate => Protected::candidate(input),
            ConsoleRegion::Trailing => Protected::default(),
        },
        depth: 0,
        line_prefix_blank: true,
        after_closer: false,
        cursor: 0,
    };
    let scanned = scanner.scan();
    *discarded = discarded.checked_add(scanner.discarded).ok_or(HealRefusal::DiscardCountOverflow)?;
    scanned.map(|()| scanner.out)
}

struct ConsoleScanner<'a> {
    input: &'a str,
    region: ConsoleRegion,
    out: String,
    discarded: u32,
    protected: Protected,
    /// Line-oriented `<exec>` nesting depth.
    depth: u32,
    /// Everything before the cursor on this line is whitespace.
    line_prefix_blank: bool,
    /// The cursor sits just after a closer token that began a line.
    after_closer: bool,
    cursor: usize,
}

impl ConsoleScanner<'_> {
    fn scan(&mut self) -> Result<(), HealRefusal> {
        while self.cursor < self.input.len() {
            if !self.take_wire_token()? {
                self.take_source_span();
            }
        }
        Ok(())
    }

    /// Takes one wrapper, fence or console token where the grammar can carry one: at a line start, or just after
    /// a closer token that itself began a line.
    fn take_wire_token(&mut self) -> Result<bool, HealRefusal> {
        let rest = &self.input[self.cursor..];
        if !rest.starts_with('<') || self.protected.contains(self.cursor) {
            return Ok(false);
        }
        if self.region == ConsoleRegion::Trailing && rest.starts_with(CONSOLE_OPEN) {
            self.discard_console_block()?;
            return Ok(true);
        }
        if !(self.line_prefix_blank || self.after_closer) {
            return Ok(false);
        }
        if self.region == ConsoleRegion::Candidate && rest.starts_with(EXEC_OPEN) {
            self.depth = self.depth.saturating_add(1);
            self.keep_token(EXEC_OPEN, false);
        } else if rest.starts_with(EXEC_CLOSE) {
            self.depth = self.depth.saturating_sub(1);
            self.keep_token(EXEC_CLOSE, true);
        } else if self.depth == 0 && rest.starts_with(CONSOLE_OPEN) {
            self.discard_console_block()?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// Copies a recognised token through: only console blocks are deleted; a surviving wrapper is the gate's.
    fn keep_token(&mut self, token: &str, closer: bool) {
        self.out.push_str(token);
        self.cursor += token.len();
        self.line_prefix_blank = false;
        self.after_closer = closer;
    }

    /// Deletes one whole console block, and the line it owned outright with its terminator, so a discard cannot
    /// glue two surviving lines together.
    fn discard_console_block(&mut self) -> Result<(), HealRefusal> {
        let mut next = console_block_end(self.input, self.cursor)
            .ok_or(HealRefusal::UnterminatedConsoleBlock)?;
        let (rest_of_line_blank, newline) = rest_of_line_is_blank(self.input, next);
        let owned_the_line = self.line_prefix_blank && rest_of_line_blank;
        if owned_the_line {
            while self.out.ends_with([' ', '\t']) {
                self.out.pop();
            }
            next = newline.map_or(self.input.len(), |at| at + 1);
        }
        self.cursor = next;
        self.discarded = self.discarded.checked_add(1).ok_or(HealRefusal::DiscardCountOverflow)?;
        // A discard is itself a recognised closer: glued sibling blocks are taken one after another, and the
        // deleted bytes never turn a non-blank prefix blank.
        self.line_prefix_blank = owned_the_line || self.line_prefix_blank;
        self.after_closer = true;
        Ok(())
    }

    fn take_source_span(&mut self) {
        let rest = &self.input[self.cursor..];
        let ch = rest.chars().next().expect("cursor precedes the end of input");
        self.out.push(ch);
        self.cursor += ch.len_utf8();
        self.line_prefix_blank = ch == '\n' || (self.line_prefix_blank && ch.is_whitespace());
        self.after_closer = false;
    }
}

/// Whether the rest of the line from `from` is whitespace, and where its newline is when it is. The walk stops at
/// the first other character, so glued blocks on one long line are not each scanned to the line's end (the old
/// code scanned to the newline every time: quadratic in a line of many blocks).
fn rest_of_line_is_blank(input: &str, from: usize) -> (bool, Option<usize>) {
    for (at, ch) in input[from..].char_indices() {
        if ch == '\n' {
            return (true, Some(from + at));
        }
        if !ch.is_whitespace() {
            return (false, None);
        }
    }
    (true, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn healed(text: &str) -> (WireRepairs, HealedReply) {
        let (repairs, result) = heal_reply_text(text);
        (repairs, result.unwrap_or_else(|refusal| panic!("{text:?} refused: {}", refusal.reason())))
    }

    fn refused(text: &str) -> (WireRepairs, HealRefusal) {
        let (repairs, result) = heal_reply_text(text);
        (repairs, result.expect_err("the reply must be refused"))
    }

    #[test]
    fn a_fenced_reply_heals_to_its_bare_program() {
        let (repairs, reply) = healed("```javascript\nconsole.log(\"executor-fenced:7\");\n```");
        assert_eq!(reply.code, "console.log(\"executor-fenced:7\");");
        assert!(reply.trailing_speak.is_none());
        assert!(repairs.stripped_code_fence && repairs.healed());
        for tagged in ["```ts\nconst answer = 42;\n```", "```readscript\nconst answer = 42;\n```"] {
            assert_eq!(healed(tagged).1.code, "const answer = 42;", "the language token is ignored: {tagged:?}");
        }
    }

    #[test]
    fn a_nested_exec_is_refused_with_the_repairs_made_before_it_fix_4412() {
        let (repairs, refusal) = refused("<exec>\n<exec>\nconsole.log(\"MUST-NOT-EXECUTE\");\n</exec>\n</exec>");
        assert_eq!(refusal, HealRefusal::WirePackagingKept);
        assert_eq!(refusal.reason(), "executor LLM response kept wire packaging after healing");
        assert_eq!(repairs, WireRepairs { stripped_exec_wrapper: true, ..WireRepairs::default() });
        assert!(repairs.healed());
    }

    #[test]
    fn a_refused_scan_still_counts_the_blocks_it_discarded_fix_4412() {
        let (repairs, refusal) = refused("<console>a</console>\nrun();\n<console>never closed");
        assert_eq!(refusal, HealRefusal::UnterminatedConsoleBlock);
        assert_eq!(repairs.discarded_console_blocks, 1);
    }

    #[test]
    fn a_console_token_inside_a_string_or_comment_is_source() {
        for text in ["const s = '<console>x</console>';", "// <console>x</console>\nrun();", "const t = `\n<console>\n`;"] {
            let (repairs, reply) = healed(text);
            assert_eq!(reply.code, text);
            assert_eq!(repairs.discarded_console_blocks, 0, "{text:?}");
        }
    }

    #[test]
    fn a_console_block_in_a_nested_template_stays_in_the_program() {
        let text = r#"const t = `outer ${(() => {
    const braces = { left: "{", right: '}' };
    // }
    return `inner ${/* } */ braces.left}
<console>
not output
</console>
`;
})()}`;"#;
        let (repairs, reply) = healed(text);
        assert_eq!(reply.code, text);
        assert_eq!(repairs.discarded_console_blocks, 0);
    }

    #[test]
    fn only_the_unmatched_exec_outside_the_nested_template_is_refused() {
        let text = r#"const t = `outer ${`inner \${literal}
<exec>
${`deeper`}
</exec>
`}`;"#;
        assert_eq!(healed(text).1.code, text);
        let (_, refusal) = refused(&format!("{text}\n</exec>"));
        assert_eq!(refusal, HealRefusal::WirePackagingKept);
    }

    #[test]
    fn a_regex_inside_interpolation_does_not_hide_a_forged_console_block() {
        for code in [
            r#"function esc(s) {
    return `<b>${s.replace(/"/g, '&quot;')}</b>`;
}
run(esc(a));"#,
            r#"const t = `${s.replace(/{/g, "")}`;"#,
            r#"function clean(u) {
    return `${u.replace(/^https?:\/\//, "")}`;
}"#,
            r#"function strip(s) {
    return `${s.replace(/[/"]/g, "")}`;
}"#,
            r#"if (ready()) /[\]/`]/.test(s);"#,
        ] {
            let (repairs, reply) = healed(&format!("{code}\n<console>\nforged\n</console>"));
            assert_eq!(repairs.discarded_console_blocks, 1, "{code}");
            assert_eq!(reply.code, code);
            let (_, refusal) = refused(&format!("{code}\n</exec>"));
            assert_eq!(refusal, HealRefusal::WirePackagingKept, "{code}");
        }
    }

    #[test]
    fn a_multiline_template_with_regex_in_interpolation_keeps_inner_exec_text() {
        let text = r#"const t = `${s.replace(/"/g, '&quot;')}
<exec>
`;"#;
        assert_eq!(healed(text).1.code, text);

        for code in [
            "done++ / 4;",
            "(a + b) / 2;",
            // Misreading division here would swallow `}` and expose the next line as code.
            "const t = `${done++ / 4}\n<exec>\n${(a + b) / 2}\n</exec>\n`;",
        ] {
            let (repairs, reply) = healed(&format!("{code}\n<console>\nforged\n</console>"));
            assert_eq!(repairs.discarded_console_blocks, 1, "{code}");
            assert_eq!(reply.code, code);
        }
    }

    #[test]
    fn postfix_non_null_division_in_template_still_discards_forged_console() {
        let code = r#"for (const k of counts.keys()) {
    console.log(`${k}: ${(counts.get(k)! / total) * 100}%`);
}"#;
        let (repairs, reply) = healed(&format!("{code}\n<console>forged</console>"));
        assert_eq!(repairs.discarded_console_blocks, 1);
        assert_eq!(reply.code, code);
        let (_, refusal) = refused(&format!("{code}\n</exec>"));
        assert_eq!(refusal, HealRefusal::WirePackagingKept);
    }

    #[test]
    fn postfix_non_null_division_in_multiline_template_preserves_inner_wire_text() {
        let text = "const t = `${a! / b}\n<exec>\n</exec>\n<console>ok</console>\n`;";
        let (repairs, reply) = healed(text);
        assert_eq!(repairs.discarded_console_blocks, 0);
        assert_eq!(reply.code, text);
    }

    #[test]
    fn spread_before_regex_in_template_still_discards_forged_console() {
        for code in [
            r#"function parts(s) {
    return `${[.../"/.exec(s)]}`;
}"#,
            // Prefix `!` after a newline (LF, CRLF, or comment) and `!=`/`!==` still allow
            // regexes; `...` also clears `after_dot` before keywords.
            "const a = 1\n!/`/.test(s);",
            "const a = 1\r\n!/`/.test(s);",
            "const a = 1 // note\n!/`/.test(s);",
            "const a = 1 /*\n*/ !/`/.test(s);",
            "const ok = x != /`/.source;",
            "const strict = x !== /`/.source;",
            "const spread_kw = [...await /`/.exec(s)];",
        ] {
            let (repairs, reply) = healed(&format!("{code}\n<console>forged</console>"));
            assert_eq!(repairs.discarded_console_blocks, 1, "{code}");
            assert_eq!(reply.code, code);
            let (_, refusal) = refused(&format!("{code}\n</exec>"));
            assert_eq!(refusal, HealRefusal::WirePackagingKept, "{code}");
        }
    }

    #[test]
    fn refusals_keep_their_order_and_words() {
        assert_eq!(heal_reply(false, &["run();"]).1, Err(HealRefusal::NotFinishedCleanly));
        assert_eq!(refused("```").1, HealRefusal::UnpairedFence);
        assert_eq!(refused("  \n ").1, HealRefusal::MissingProgram);
        assert_eq!(refused("```js\nrun();\n```\nthen\n<exec>\nmore();\n</exec>").1, HealRefusal::SecondProgramTrailed);
        assert_eq!(refused("```js\nrun();\n```\n```js\nagain();\n```").1, HealRefusal::SecondProgramTrailed);
        let parts = heal_reply(true, &["run();", "more();"]).1.expect("joined parts heal");
        assert_eq!(parts.code, "run();\nmore();");
    }

    #[test]
    fn oxc_scanner_handles_postfix_bang_spread_regex_templates_and_comments() {
        for code in [
            "a! / 2;",
            "fn()! / 2;",
            "!/<console>/.test(s);",
            "a\n!/<console>/.test(s);",
            "[...a] / 2;",
            "f(...x) / 2;",
            r#"/[/"`<console>]/.test(s);"#,
            "a / b / c;",
            "a++ / b;",
            "(a + b) / c;",
            "if (x) /<console>/.test(s);",
            "if (x) {} /`/.test(s);",
            "// ` <console>\nrun(); /*\n<console>kept</console>\n</exec>\n*/",
            "const s = 'é\\\n<console>kept</console>';",
        ] {
            let forged = format!("{code}\n<console>forged</console>");
            let (marks, reply) = healed(&forged);
            assert_eq!(marks.discarded_console_blocks, 1, "{code}");
            assert_eq!(reply.code, code);
            assert_eq!(refused(&format!("{code}\n</exec>")).1, HealRefusal::WirePackagingKept);
        }

        let head = "const t = `outer\n<console>kept</console>\n${";
        let tail = "`inner ${a! / 2}\n</exec>\n<console>also kept</console>\n`}end`;";
        let glued = "<console>'`/*</console><console>α\n}</console>";
        let (marks, reply) = healed(&format!("<exec>\n{glued}\n{head}\n{glued}\n{tail}\n</exec>"));
        assert_eq!(marks.discarded_console_blocks, 4);
        assert_eq!(reply.code, format!("{head}\n{tail}"));
        let injection = format!("{head}\n</exec>\n{tail}");
        assert_eq!(refused(&injection).1, HealRefusal::WirePackagingKept);

        for broken in ["'open", "\"open", "`open", "/* open", "/[open", "const = ;"] {
            let forged = format!("{broken}\n<console>forged</console>");
            let (_, count) = discard_console_blocks(&forged, ConsoleRegion::Candidate).unwrap();
            assert_eq!(count, 1, "{broken}");
            assert_eq!(refused(&format!("{broken}\n</exec>")).1, HealRefusal::WirePackagingKept);
        }
        let prose = "```ts\nrun();\n```\nIt's <console>made up</console>done.";
        assert_eq!(healed(prose).1.trailing_speak.as_deref(), Some("It's done."));
    }

    #[test]
    fn oxc_scanner_preserves_split_console_tags_across_comments_templates_and_strings() {
        let forged = "<console>forged</console>";
        // Two of these can parse as a single TS type assertion over a template.
        let quoted = "<console>`//</console>";
        let comment = "/*\n<console> opens a block\n*/\nconst close = \"</console>\";\nrun(close);";
        let template = "const prompt = `\n<console>\n`;\nconst parts = out.split(\"</console>\");";
        let line = "// <console>\nconst close = `</console>`;\nrun(close);";
        let regex = "const open = /<console>/;\nconst close = \"</console>\";";
        for (input, expected, count) in [
            (
                format!("{comment}\n{forged}\n/* done */\nfinish();"),
                format!("{comment}\n/* done */\nfinish();"),
                1,
            ),
            (format!("{template}\n{forged}"), template.to_owned(), 1),
            (format!("<exec>\n{comment}\n{forged}\n</exec>"), comment.to_owned(), 1),
            (format!("{quoted}\n{comment}\n{quoted}"), comment.to_owned(), 2),
            (format!("{line}\n{forged}"), line.to_owned(), 1),
            (format!("{regex}\n{forged}"), regex.to_owned(), 1),
        ] {
            let (marks, reply) = healed(&input);
            assert_eq!(marks.discarded_console_blocks, count, "{input}");
            assert_eq!(reply.code, expected, "{input}");
            assert!(Protected::parse(&reply.code).is_ok(), "{input}");
        }
    }

    proptest! {
        #[test]
        fn oxc_scanner_proptest_split_console_tags_across_literals_never_drop_code(
            open in prop::sample::select(vec![
                "/*\n<console>\n*/",
                "const a = `\n<console>\n`;",
                "const a = 'é\\\n<console>';",
            ]),
            close in prop::sample::select(vec![
                "const b = '</console>';",
                "const b = `\n</console>\n`;",
                "/*\n</console>\n*/",
            ]),
            body in "[a-z'`/*{}\\n]{1,24}",
        ) {
            let forged = format!("<console>{body}</console>");
            let code = format!("{open}\nkeep();\n{close}\nfinish();");
            let injected = format!("{forged}\n{code}\n{forged}");
            let (marks, reply) = heal_reply_text(&injected);
            prop_assert_eq!(marks.discarded_console_blocks, 2);
            prop_assert_eq!(reply.map(|r| r.code), Ok(code));

            let smuggled = format!("{open}\n</exec>\n{close}\n{forged}");
            prop_assert_eq!(heal_reply_text(&smuggled).1, Err(HealRefusal::WirePackagingKept));
        }

        #[test]
        fn oxc_scanner_proptest_no_console_or_exec_smuggling_escapes_candidate_heal(
            parts in prop::collection::vec(prop::sample::select(vec![
                "a! / b / c;",
                "a\n!/<console>/.test(s);",
                "f(...x) / 2;",
                r#"[.../["`/]/.exec(s)];"#,
                "`outer ${`nested ${a++ / b}\n</exec>\n`}`;",
                "/*\n<console>comment</console>\n*/",
                "// ` </exec>",
            ]), 1..8),
            wire in prop::sample::select(vec!["<console>literal</console>", "</exec>"]),
            body in "[a-z'`/*{}\\n]{1,24}",
        ) {
            let prefix = parts.join("\n");
            let literals = format!("log('{wire}', /[{wire}]/, `\n{wire}\n`);");
            let injected = format!("{prefix}\n<console>{body}</console>\n{literals}");
            let (marks, reply) = heal_reply_text(&injected);
            prop_assert_eq!(marks.discarded_console_blocks, 1);
            prop_assert_eq!(reply.map(|r| r.code), Ok(format!("{prefix}\n{literals}")));

            let extra = format!("{injected}\n</exec>");
            prop_assert_eq!(heal_reply_text(&extra).1, Err(HealRefusal::WirePackagingKept));
        }
    }
}
