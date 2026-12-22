//! THE CODE MODE GUIDE (row code-mode-guide-at-the-start-and-in-verbs): what a model needs to write and run its first
//! program, said in one place. [`lines`] is the only source of its words. A keyframe start shows them to a seat that
//! may run programs ([`crate::hook`]), the MCP server's own tool [`HELP_TOOL`] and a program's `help()` say them before
//! the seat's verbs ([`crate::code_mode_help`]), and the description of `execute` carries the first of them
//! ([`first_call`]).
//!
//! `hosts/home/tests/code_mode_guide.rs` runs the example as it stands here and proves the claim of each line at a live
//! door: a line changed here is proved again there. The two calls of `help` in a program are run as they stand here by
//! `packs/pack-code-mode/tests/help.rs`.

/// The tool of the MCP server's own (no verb of the vault) that says the guide.
pub const HELP_TOOL: &str = "help";
/// How a start names the guide's part, and the one call that reads it again.
pub const NAME: &str = "the Code Mode guide";
pub const READ: &str = "help {}";

/// The most bytes the guide takes of a start, the end of each line counted.
pub const MOST: usize = 1_500;

/// A short line a fact. No line begins with a verb's name, for the listing after them is read by its lines, and none
/// ends in three dots, which in a start mean a text cut short.
const GUIDE: [&str; 14] = [
    "Code Mode: the vault's tools are `execute`, `resume` and `help`. `execute` runs a program in JavaScript or TypeScript.",
    "Every verb is an async function by its dotted name: `await` it.",
    "`finish(<text>)` gives the reply; without it the output is empty. No `return` at the top.",
    "A whole program (find notes, pick fields, finish):",
    "```js",
    r#"const found = await notes.find({ words: "plan", count: 5 });"#,
    "const picked = found.map(({ note }) => ({ id: note.note, title: note.title }));",
    "finish(JSON.stringify(picked));",
    "```",
    "A refused call throws `Denied` (`e.word`, `e.message`), a held one `Held`: catch them or the run fails.",
    "A call the start prints as `<verb> <args>` is `await <verb>(<args>)` in a program.",
    r#"`help` lists the names; `help {"path": "notes.find"}` gives one verb's fields; `help {"search": "note"}` finds one. In a program: `await help()`, `await help("notes.find")`."#,
    "One program may make several calls: read, decide and write in one reply.",
    "Vault IDs like pr12 (person) and tn17 (turn) work wherever an ID is asked for here; full IDs still work. Use the issuing vault.",
];

/// How many of the lines a first call needs: to the end of the example.
const FIRST_CALL: usize = 9;

const fn bytes(lines: &[&str]) -> usize {
    let (mut all, mut i) = (0, 0);
    while i < lines.len() {
        all += lines[i].len() + 1;
        i += 1;
    }
    all
}

// A longer guide does not build.
const _: () = assert!(bytes(&GUIDE) <= MOST);

/// The guide, in the order it is read.
pub fn lines() -> &'static [&'static str] {
    &GUIDE
}

/// The guide's first lines and its example: enough for a model whose harness shows it no more than the description of
/// `execute`.
pub fn first_call() -> &'static [&'static str] {
    &lines()[..FIRST_CALL]
}
