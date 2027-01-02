//! The routing of a corpus collection: what kind a page is, which tags it carries and which project it is of, said
//! as data. Values in, values out: no row, no call of the core, no file.
//!
//! Two rule sets ship, each the table of a folder mirror that ran outside the vault: [`memory_mirror`] and
//! [`delta_ingest`]. A source names one at its attach ([`crate::forms::SourceRoute::preset`]), adds rules of its own
//! before it, and the Setting `import.route.rules` adds the vault's after it.

use crate::forms::{RetractMode, RouteField, RouteMatch, RoutePreset, RouteRule, RouteTest};

/// The most tags one item carries, and the most characters of one (the mirror's own cut).
pub const TAGS_CEILING: usize = 64;
pub const TAG_CHARS_CEILING: usize = 120;
/// The characters of an item's text a rule on [`RouteField::Sniff`] reads, after its name: the delta ingest's 2500.
pub const SNIFF_CHARS: usize = 2500;

/// Where an item's title comes from when its front matter names none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleFrom {
    /// The first `# ` heading of the page, else the file's stem (a folder of text files, as before).
    HeadingThenStem,
    /// The file's stem alone (the memory mirror: `name`, else the stem).
    Stem,
    /// The first `# ` heading among the first lines, else the stem with its dashes as spaces (the delta ingest).
    HeadingInFirstLines(usize),
}

/// The rule set in force for one source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteSet {
    /// A front matter `type` and the kind it is: the mirror's table. A type it does not name is `kind_unknown`.
    pub kind_map: Vec<(&'static str, &'static str)>,
    pub kind_unknown: Option<&'static str>,
    /// The type of a page whose front matter names none, by the shape of its file name: the first that fits.
    pub type_by_name: Vec<(&'static str, &'static str)>,
    /// The type of a page neither names.
    pub type_default: Option<&'static str>,
    /// The kinds whose pages are not cut into chunks (the mirror's kinds with extraction disabled): the page stays
    /// one document, found by its words, and no row of it gets a vector.
    pub no_chunk_kinds: Vec<&'static str>,
    /// The tags of every item: a plain tag, or one with `{type}`, `{stem}` or `{study}` in it, which is left out
    /// where the item has no such value.
    pub tags: Vec<&'static str>,
    /// The rules, in order: each that holds adds its tags, and the first that holds and names a project gives it.
    pub rules: Vec<RouteRule>,
    pub default_project: Option<String>,
    /// A page's own front matter `project` stands before the rules'. The two mirrors never read one.
    pub front_project: bool,
    pub sniff_chars: usize,
    /// The shapes of a rolling draft's file name, each with one `#+`: the drafts of one family are one item, and
    /// the highest number stands.
    pub drafts: Vec<&'static str>,
    pub title_from: TitleFrom,
    /// Put before a title made from a heading or a stem, and before the stem of a JSON record.
    pub title_prefix: Option<&'static str>,
    pub json_title_prefix: Option<&'static str>,
    /// The most characters of a title (the delta ingest's 180); 0 is no cut of its own.
    pub title_chars: usize,
    /// A `.json` file lands as a page with its name as the heading and its words in a fenced block.
    pub wrap_json: bool,
    pub retract_mode: RetractMode,
}

impl Default for RouteSet {
    fn default() -> Self {
        RouteSet {
            kind_map: Vec::new(),
            kind_unknown: None,
            type_by_name: Vec::new(),
            type_default: None,
            no_chunk_kinds: Vec::new(),
            tags: Vec::new(),
            rules: Vec::new(),
            default_project: None,
            front_project: true,
            sniff_chars: SNIFF_CHARS,
            drafts: Vec::new(),
            title_from: TitleFrom::HeadingThenStem,
            title_prefix: None,
            json_title_prefix: None,
            title_chars: 0,
            wrap_json: false,
            retract_mode: RetractMode::Archive,
        }
    }
}

/// The kinds the memory mirror registered with extraction disabled (`NO_EXTRACTION`).
pub const MEMORY_NO_EXTRACTION: [&str; 4] = ["hub", "index", "rules", "pointer"];

/// The memory mirror's table of a page's `type` and its kind (`KIND`); a type it does not name is a `fact`.
pub const MEMORY_KIND_MAP: [(&str, &str); 10] = [
    ("fact", "fact"),
    ("hub", "hub"),
    ("owner ruling", "owner-ruling"),
    ("pointer", "pointer"),
    ("lesson", "lesson"),
    ("reference", "reference"),
    ("project", "project"),
    ("feedback", "feedback"),
    ("rules", "rules"),
    ("index", "index"),
];

/// The keywords by which the delta ingest calls a numbered study or a brief one of the Research Lab.
/// A research brief's own name holds the first.
pub const RESEARCH_TOPIC_WORDS: [&str; 17] = [
    "research-brief",
    "benchmark",
    "protocol",
    "compiler",
    "kernel",
    "math",
    "proof",
    "neural",
    "transformer",
    "systems",
    "storage",
    "network",
    "database",
    "graphics",
    "crypto",
    "robotics",
    "simulation",
];

/// The shapes of a numbered study (`S<digits>-`), a company brief (`B-<8 digits>-`) and a research brief.
pub const DELTA_STUDY_SHAPES: [&str; 3] = ["S#+-*", "B-########-*", "research-brief-*"];

/// The rolling hits of a research brief: `research-brief-<name>-hits-DRAFT-<n>.md`, the highest `n` standing.
pub const DELTA_DRAFT_SHAPE: &str = "research-brief-?*-hits-DRAFT-#+.md";

/// The memory mirror's rules: one folder of `*.md` pages at one place, each a note of the kind its front matter's
/// `type` names (`MEMORY.md` is the index and a `HOW-TO*` page is rules where it names none), tagged
/// `memory-mirror`, `type:<type>`, `file:<stem>` (the host adds `hub:<parent>` from the link graph, which it alone
/// sees whole). A page that leaves the folder stays readable: the ledger alone says it is gone.
#[must_use]
pub fn memory_mirror() -> RouteSet {
    RouteSet {
        kind_map: MEMORY_KIND_MAP.to_vec(),
        kind_unknown: Some("fact"),
        type_by_name: vec![("MEMORY.md", "index"), ("HOW-TO*", "rules")],
        type_default: Some("fact"),
        no_chunk_kinds: MEMORY_NO_EXTRACTION.to_vec(),
        tags: vec!["memory-mirror", "type:{type}", "file:{stem}"],
        front_project: false,
        title_from: TitleFrom::Stem,
        retract_mode: RetractMode::Keep,
        ..RouteSet::default()
    }
}

/// The delta ingest's rules: `.md`, `.txt` and `.json` files, each a `research` page, routed by its name and its
/// first 2500 characters to `Research Lab`, `Oneiron Engine`, `Jobs & Grants` or `House Research`, tagged
/// `source:delta-ingest`, `study:s<n>` and one `kind:*`. The rolling drafts of a research brief's hits are one item, the
/// highest number standing. Nothing is cut at 480 000 bytes: a long page is cut into chunks and kept whole.
#[must_use]
pub fn delta_ingest() -> RouteSet {
    let test = |field, is, values: &[&str], not| RouteTest {
        field,
        is,
        values: values.iter().map(|value| (*value).to_owned()).collect(),
        not,
    };
    let study = || {
        test(
            RouteField::Name,
            RouteMatch::Shape,
            &DELTA_STUDY_SHAPES,
            false,
        )
    };
    let sniff = |words: &[&str]| test(RouteField::Sniff, RouteMatch::Contains, words, false);
    let named = |word: &str, not| test(RouteField::Name, RouteMatch::Contains, &[word], not);
    let to = |when: Vec<RouteTest>, project: &str| RouteRule {
        when,
        project: Some(project.to_owned()),
        tags: Vec::new(),
    };
    let tagged = |when: Vec<RouteTest>, tag: &str| RouteRule {
        when,
        project: None,
        tags: vec![tag.to_owned()],
    };
    RouteSet {
        type_default: Some("research"),
        tags: vec!["source:delta-ingest", "study:{study}"],
        rules: vec![
            to(vec![study(), sniff(&RESEARCH_TOPIC_WORDS)], "Research Lab"),
            to(vec![study()], "House Research"),
            to(
                vec![sniff(&["oneiron", "engine", "vault", "codemode"])],
                "Oneiron Engine",
            ),
            to(
                vec![sniff(&["freelance", "案件", "クラウドワークス"])],
                "Jobs & Grants",
            ),
            // The ingest's `if / elif` chain: the first of the four that fits names the kind.
            tagged(vec![named("RECORD", false)], "kind:record-json"),
            tagged(
                vec![named("-post-", false), named("RECORD", true)],
                "kind:post-draft",
            ),
            tagged(
                vec![
                    named("-report-", false),
                    named("RECORD", true),
                    named("-post-", true),
                ],
                "kind:study-report",
            ),
            tagged(
                vec![
                    named("research-brief", false),
                    named("RECORD", true),
                    named("-post-", true),
                    named("-report-", true),
                ],
                "kind:research-hits",
            ),
        ],
        default_project: Some("House Research".to_owned()),
        front_project: false,
        drafts: vec![DELTA_DRAFT_SHAPE],
        title_from: TitleFrom::HeadingInFirstLines(25),
        title_prefix: Some("[Delta] "),
        json_title_prefix: Some("[Delta Record] "),
        title_chars: 180,
        wrap_json: true,
        retract_mode: RetractMode::Keep,
        ..RouteSet::default()
    }
}

/// The shipped rule set of a name.
#[must_use]
pub fn preset(preset: RoutePreset) -> RouteSet {
    match preset {
        RoutePreset::MemoryMirror => memory_mirror(),
        RoutePreset::DeltaIngest => delta_ingest(),
    }
}

/// What a rule set reads of one item.
#[derive(Clone, Copy, Debug)]
pub struct Routed<'a> {
    /// The item's own id: a path inside its folder, never one of the machine.
    pub own_id: &'a str,
    pub text: &'a str,
    /// The `type` its front matter names.
    pub stated_type: Option<&'a str>,
    /// The tags it has so far (its front matter's, the host's).
    pub tags: &'a [String],
}

/// What a rule set says of one item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Route {
    /// The kind the page is (`type` of its document), where the set names one.
    pub kind: Option<String>,
    pub tags: Vec<String>,
    pub project: Option<String>,
    /// The page is of a kind that is not cut into chunks.
    pub no_chunks: bool,
}

/// The last part of an id: the file's name.
#[must_use]
pub fn file_name(own_id: &str) -> &str {
    own_id.rsplit('/').next().unwrap_or(own_id)
}

/// A file's name without its last extension (`notes.tar.gz` is `notes.tar`; `.env` is `.env`).
#[must_use]
pub fn file_stem(own_id: &str) -> &str {
    let name = file_name(own_id);
    match name.rfind('.') {
        Some(at) if at > 0 => &name[..at],
        _ => name,
    }
}

/// A tag as the mirrors wrote it: lower case, every character that is no letter, digit or one of `-_:./` a dash,
/// cut at 120 characters.
#[must_use]
pub fn tag(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_:./".contains(c) {
                c
            } else {
                '-'
            }
        })
        .take(TAG_CHARS_CEILING)
        .collect()
}

/// The digits a shape's first `#+` took from `name` (where they stand, in bytes), when `name` is of the shape. A
/// shape is read from the first character to the last: `#` is one digit, `#+` one digit or more, `?` any one
/// character, `*` any run of characters (the longest that fits), every other character itself.
#[must_use]
pub fn shape_digits(shape: &str, name: &str) -> Option<Option<(usize, usize)>> {
    let shape: Vec<char> = shape.chars().collect();
    let chars: Vec<char> = name.chars().collect();
    let mut taken = None;
    if !fits_at(&shape, &chars, 0, &mut taken) {
        return None;
    }
    let byte = |n: usize| name.char_indices().nth(n).map_or(name.len(), |(at, _)| at);
    Some(taken.map(|(from, to)| (byte(from), byte(to))))
}

/// True when `name` is of `shape`.
#[must_use]
pub fn fits_shape(shape: &str, name: &str) -> bool {
    shape_digits(shape, name).is_some()
}

/// `taken` is set only on a path that fits to the end, and the leftmost `#+` writes it last: its run stands.
fn fits_at(shape: &[char], name: &[char], at: usize, taken: &mut Option<(usize, usize)>) -> bool {
    let Some((first, rest)) = shape.split_first() else {
        return at == name.len();
    };
    let here = name.get(at);
    match first {
        '*' => (at..=name.len())
            .rev()
            .any(|next| fits_at(rest, name, next, taken)),
        '#' if rest.first() == Some(&'+') => {
            let digits = name[at..].iter().take_while(|c| c.is_ascii_digit()).count();
            for run in (1..=digits).rev() {
                if fits_at(&rest[1..], name, at + run, taken) {
                    *taken = Some((at, at + run));
                    return true;
                }
            }
            false
        }
        '#' => here.is_some_and(char::is_ascii_digit) && fits_at(rest, name, at + 1, taken),
        '?' => here.is_some() && fits_at(rest, name, at + 1, taken),
        literal => here == Some(literal) && fits_at(rest, name, at + 1, taken),
    }
}

/// A rolling draft: the item all the drafts of its family are (the name with `#` where its number stood) and its
/// number. `None` for a name of no draft shape.
#[must_use]
pub fn draft_of(shapes: &[&str], own_id: &str) -> Option<(String, u32)> {
    let name = file_name(own_id);
    let folder = &own_id[..own_id.len() - name.len()];
    shapes.iter().find_map(|shape| {
        let (from, to) = shape_digits(shape, name).flatten()?;
        let number = name[from..to].parse().ok()?;
        Some((format!("{folder}{}#{}", &name[..from], &name[to..]), number))
    })
}

impl RouteSet {
    /// The type a page is said to be of: its front matter's, else by its name, else the set's own.
    fn type_of(&self, item: &Routed<'_>) -> Option<String> {
        let stated = item.stated_type.map(str::trim).filter(|t| !t.is_empty());
        let name = file_name(item.own_id);
        stated
            .map(str::to_owned)
            .or_else(|| {
                let by_name = self.type_by_name.iter();
                by_name
                    .filter(|(shape, _)| fits_shape(shape, name))
                    .map(|(_, kind)| (*kind).to_owned())
                    .next()
            })
            .or_else(|| self.type_default.map(str::to_owned))
    }

    fn kind_of(&self, stated: &str) -> Option<String> {
        if self.kind_map.is_empty() && self.kind_unknown.is_none() {
            return Some(stated.to_owned());
        }
        let mapped = self.kind_map.iter().find(|(from, _)| *from == stated);
        mapped
            .map(|(_, kind)| *kind)
            .or(self.kind_unknown)
            .map(str::to_owned)
    }

    /// What this set says of one item. The tags are the item's own first, then the set's, each once.
    #[must_use]
    pub fn route(&self, item: &Routed<'_>) -> Route {
        let name = file_name(item.own_id);
        let stem = file_stem(item.own_id);
        let stated = self.type_of(item);
        let kind = stated.as_deref().and_then(|stated| self.kind_of(stated));
        // The digits of a numbered study's name (`S<digits>-`), as the ingest's `study:s<n>`.
        let study = shape_digits("S#+-*", name)
            .flatten()
            .map(|(from, to)| format!("s{}", &name[from..to]));
        let sniff = {
            let head: String = item.text.chars().take(self.sniff_chars).collect();
            format!("{name}\n{head}").to_lowercase()
        };
        let mut tags: Vec<String> = Vec::new();
        let add = |tags: &mut Vec<String>, text: String| {
            let made = tag(&text);
            if !made.is_empty() && !tags.contains(&made) && tags.len() < TAGS_CEILING {
                tags.push(made);
            }
        };
        for own in item.tags {
            add(&mut tags, own.clone());
        }
        for template in &self.tags {
            let filled = [
                ("{type}", stated.as_deref()),
                ("{stem}", Some(stem)),
                ("{study}", study.as_deref()),
            ]
            .into_iter()
            .try_fold((*template).to_owned(), |text, (slot, value)| {
                if !text.contains(slot) {
                    return Some(text);
                }
                Some(text.replace(slot, value?))
            });
            if let Some(text) = filled {
                add(&mut tags, text);
            }
        }
        let mut project = None;
        for rule in &self.rules {
            let holds = rule.when.iter().all(|test| {
                let found = match test.field {
                    RouteField::Name => test.values.iter().any(|v| matches(test.is, name, v)),
                    RouteField::Sniff => test
                        .values
                        .iter()
                        .any(|v| matches(test.is, &sniff, &v.to_lowercase())),
                    RouteField::Type => stated
                        .as_deref()
                        .is_some_and(|t| test.values.iter().any(|v| matches(test.is, t, v))),
                    RouteField::Tag => tags
                        .iter()
                        .any(|t| test.values.iter().any(|v| matches(test.is, t, v))),
                };
                found != test.not
            });
            if !holds {
                continue;
            }
            for made in &rule.tags {
                add(&mut tags, made.clone());
            }
            if project.is_none() {
                project = rule.project.clone();
            }
        }
        Route {
            no_chunks: kind
                .as_deref()
                .is_some_and(|kind| self.no_chunk_kinds.contains(&kind)),
            kind,
            tags,
            project: project.or_else(|| self.default_project.clone()),
        }
    }

    /// The title of a page whose front matter names none.
    #[must_use]
    pub fn title(&self, own_id: &str, body: &str) -> String {
        let stem = file_stem(own_id);
        let json = self.wrap_json && is_json(own_id);
        let heading = |lines: usize| {
            body.lines()
                .take(lines)
                .map(str::trim)
                .find_map(|line| line.strip_prefix("# ").map(str::trim))
                .filter(|title| !title.is_empty())
        };
        let (prefix, title) = match self.title_from {
            _ if json => (self.json_title_prefix, stem.to_owned()),
            TitleFrom::Stem => (self.title_prefix, stem.to_owned()),
            TitleFrom::HeadingThenStem => (
                self.title_prefix,
                heading(usize::MAX).unwrap_or(stem).to_owned(),
            ),
            TitleFrom::HeadingInFirstLines(lines) => (
                self.title_prefix,
                heading(lines).map_or_else(|| stem.replace('-', " "), str::to_owned),
            ),
        };
        let title = format!("{}{title}", prefix.unwrap_or(""));
        if self.title_chars == 0 {
            title
        } else {
            title.chars().take(self.title_chars).collect()
        }
    }
}

fn matches(is: RouteMatch, text: &str, value: &str) -> bool {
    match is {
        RouteMatch::Contains => text.contains(value),
        RouteMatch::StartsWith => text.starts_with(value),
        RouteMatch::Equals => text == value,
        RouteMatch::Shape => fits_shape(value, text),
    }
}

/// True for an id whose file is a JSON record.
#[must_use]
pub fn is_json(own_id: &str) -> bool {
    file_name(own_id).to_ascii_lowercase().ends_with(".json")
}

/// A JSON record as a page: its name as the heading and its words, laid out where they read as JSON, in a fenced
/// block (the delta ingest's form).
#[must_use]
pub fn json_page(own_id: &str, text: &str) -> String {
    let laid_out = serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok());
    format!(
        "# {}\n\n```json\n{}\n```",
        file_name(own_id),
        laid_out.as_deref().unwrap_or(text)
    )
}

/// Why an id is not one of an item inside its folder. An id is a path below the folder the host watches, with `/`
/// between its parts: it never starts at the machine's root or a home folder, names no drive, and climbs nowhere.
#[must_use]
pub fn not_a_relative_id(own_id: &str) -> Option<&'static str> {
    if own_id.is_empty() {
        return Some("it is empty");
    }
    if own_id.starts_with('/') || own_id.starts_with('~') {
        return Some("it starts at the machine's root or a home folder");
    }
    if own_id.contains('\\') {
        return Some("it holds a backslash");
    }
    if own_id.chars().any(char::is_control) {
        return Some("it holds a control character");
    }
    if own_id
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Some("it holds an empty part, `.` or `..`");
    }
    let first = own_id.split('/').next().unwrap_or("");
    if first.ends_with(':') || own_id.contains("://") {
        return Some("it names a drive or an address");
    }
    None
}

/// Why a name is not a repository's. The rules are the Git organ's own (`git_organ::backend::validate_repo_name`):
/// 1 to 128 ASCII bytes, a letter or digit first, then letters, digits, `.`, `_` and `-`, no `..`; one trailing
/// `.git` is not part of the name. A path of the machine is none of these, so none is ever kept.
pub fn repo_name(raw: &str) -> Result<String, &'static str> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() || bytes.len() > 128 {
        return Err("a repository's name has 1 to 128 bytes");
    }
    if raw.contains('/') || raw.contains('\\') {
        return Err(
            "a repository's name holds no `/` and no `\\`: a path of a machine is not a name",
        );
    }
    if raw.contains("..") {
        return Err("a repository's name holds no `..`");
    }
    if !bytes[0].is_ascii_alphanumeric() {
        return Err("a repository's name starts with an ASCII letter or digit");
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err("a repository's name holds ASCII letters, digits, `.`, `_` and `-` alone");
    }
    let stripped = raw.strip_suffix(".git").unwrap_or(raw);
    if stripped.is_empty() {
        return Err("a repository's name is more than `.git`");
    }
    Ok(stripped.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routed<'a>(own_id: &'a str, text: &'a str, stated_type: Option<&'a str>) -> Routed<'a> {
        Routed {
            own_id,
            text,
            stated_type,
            tags: &[],
        }
    }

    #[test]
    fn shapes_read_digits_runs_and_any_run() {
        assert!(fits_shape("S#+-*", "S12-compiler-note.md"));
        assert!(!fits_shape("S#+-*", "S-compiler.md") && !fits_shape("S#+-*", "s12-compiler.md"));
        assert!(fits_shape("B-########-*", "B-20261228-brief.md"));
        assert!(!fits_shape("B-########-*", "B-2026122-brief.md"));
        assert!(fits_shape("HOW-TO*", "HOW-TO") && fits_shape("HOW-TO*", "HOW-TO-SHIP.md"));
        assert!(fits_shape("MEMORY.md", "MEMORY.md") && !fits_shape("MEMORY.md", "MEMORY.mdx"));
        assert!(
            !fits_shape(DELTA_DRAFT_SHAPE, "research-brief--hits-DRAFT-3.md"),
            "`.+` takes one character at least"
        );
        assert_eq!(shape_digits("S#+-*", "S042-x"), Some(Some((1, 4))));
        assert_eq!(shape_digits("HOW-TO*", "HOW-TO-x"), Some(None));
    }

    #[test]
    fn the_drafts_of_one_family_are_one_item_and_keep_their_number() {
        let shapes = [DELTA_DRAFT_SHAPE];
        let draft = |name| draft_of(&shapes, name);
        assert_eq!(
            draft("research-brief-B-20261228-compiler-hits-DRAFT-007.md"),
            Some((
                "research-brief-B-20261228-compiler-hits-DRAFT-#.md".to_owned(),
                7
            ))
        );
        assert_eq!(
            draft("research-brief-B-20261228-compiler-hits-DRAFT-12.md")
                .unwrap()
                .0,
            draft("research-brief-B-20261228-compiler-hits-DRAFT-007.md")
                .unwrap()
                .0
        );
        assert_ne!(
            draft("research-brief-a-hits-DRAFT-1.md").unwrap().0,
            draft("research-brief-b-hits-DRAFT-1.md").unwrap().0
        );
        assert_eq!(draft("research-brief-a-hits-DRAFT-1.txt"), None);
        assert_eq!(draft("S12-report-final.md"), None);
        assert_eq!(
            draft("sub/research-brief-a-hits-DRAFT-2.md").unwrap().0,
            "sub/research-brief-a-hits-DRAFT-#.md"
        );
    }

    /// The memory mirror's table, row by row.
    #[test]
    fn memory_mirror_maps_kinds_falls_back_by_name_and_tags_as_the_mirror_did() {
        let set = memory_mirror();
        for (stated, kind) in MEMORY_KIND_MAP {
            assert_eq!(
                set.route(&routed("a.md", "", Some(stated))).kind.as_deref(),
                Some(kind)
            );
        }
        let of = |name: &str, stated| set.route(&routed(name, "words", stated));
        assert_eq!(
            of("a.md", Some("something new")).kind.as_deref(),
            Some("fact")
        );
        assert_eq!(of("MEMORY.md", None).kind.as_deref(), Some("index"));
        assert_eq!(of("HOW-TO-SHIP.md", None).kind.as_deref(), Some("rules"));
        assert_eq!(of("compiler-note.md", None).kind.as_deref(), Some("fact"));
        assert_eq!(
            of("MEMORY.md", Some("hub")).kind.as_deref(),
            Some("hub"),
            "a stated type stands before the name"
        );
        for kind in MEMORY_NO_EXTRACTION {
            assert!(
                of("a.md", Some(kind)).no_chunks,
                "{kind} is not cut into chunks"
            );
        }
        assert!(!of("a.md", Some("lesson")).no_chunks && !of("a.md", None).no_chunks);
        assert!(of("MEMORY.md", None).no_chunks && of("HOW-TO.md", None).no_chunks);
        assert_eq!(
            of("Owner-Ruling 7.md", Some("owner ruling")).tags,
            ["memory-mirror", "type:owner-ruling", "file:owner-ruling-7"]
        );
        assert_eq!(set.retract_mode, RetractMode::Keep);
        assert_eq!(
            of("a.md", None).project,
            None,
            "the mirror wrote to one place"
        );
        assert_eq!(
            set.title("notes/compiler-note.md", "# A heading\n"),
            "compiler-note"
        );
    }

    /// The delta ingest's `choose_project` and `build_tags`.
    #[test]
    fn delta_ingest_routes_by_name_and_first_words_and_tags_as_the_ingest_did() {
        let set = delta_ingest();
        let of = |name: &str, text: &str| set.route(&routed(name, text, None));
        assert_eq!(
            of("S12-compiler-passes.md", "notes").project.as_deref(),
            Some("Research Lab")
        );
        assert_eq!(
            of("S12-tax-forms.md", "forms").project.as_deref(),
            Some("House Research")
        );
        assert_eq!(
            of("S12-tax-forms.md", "the Oneiron engine")
                .project
                .as_deref(),
            Some("House Research"),
            "a study is never the engine's"
        );
        assert_eq!(
            of("B-20261228-brief.md", "a Transformer")
                .project
                .as_deref(),
            Some("Research Lab")
        );
        assert_eq!(
            of("research-brief-x-hits-DRAFT-1.md", "nothing")
                .project
                .as_deref(),
            Some("Research Lab"),
            "its own name holds the word"
        );
        assert_eq!(
            of("notes.md", "The Vault door").project.as_deref(),
            Some("Oneiron Engine")
        );
        assert_eq!(
            of("gigs.md", "クラウドワークス の 案件").project.as_deref(),
            Some("Jobs & Grants")
        );
        assert_eq!(
            of("gigs.md", "freelance work on the engine")
                .project
                .as_deref(),
            Some("Oneiron Engine"),
            "the first rule that holds"
        );
        assert_eq!(
            of("recipes.txt", "soup").project.as_deref(),
            Some("House Research")
        );
        let late = format!("{}oneiron", "x".repeat(SNIFF_CHARS));
        assert_eq!(
            of("recipes.txt", &late).project.as_deref(),
            Some("House Research"),
            "past the first 2500 characters"
        );

        assert_eq!(
            of("S042-report-final.md", "").tags,
            ["source:delta-ingest", "study:s042", "kind:study-report"]
        );
        assert_eq!(
            of("S7-RECORD-post-x.json", "").tags,
            ["source:delta-ingest", "study:s7", "kind:record-json"]
        );
        assert_eq!(
            of("x-post-draft.md", "").tags,
            ["source:delta-ingest", "kind:post-draft"]
        );
        assert_eq!(
            of("research-brief-x-hits-DRAFT-1.md", "").tags,
            ["source:delta-ingest", "kind:research-hits"]
        );
        assert_eq!(
            of("research-brief-x-report-1.md", "").tags,
            ["source:delta-ingest", "kind:study-report"]
        );
        assert_eq!(of("plain.md", "").tags, ["source:delta-ingest"]);
        assert_eq!(of("plain.md", "").kind.as_deref(), Some("research"));

        assert_eq!(
            set.title("S12-compiler-passes.md", "intro\n# Compiler passes\n"),
            "[Delta] Compiler passes"
        );
        assert_eq!(
            set.title("S12-compiler-passes.md", "no heading"),
            "[Delta] S12 compiler passes"
        );
        assert_eq!(
            set.title("S12-RECORD.json", "{}"),
            "[Delta Record] S12-RECORD"
        );
        assert_eq!(
            set.title("a.md", &format!("# {}", "t".repeat(400)))
                .chars()
                .count(),
            180
        );
        assert_eq!(
            json_page("r.json", r#"{"a":1}"#),
            "# r.json\n\n```json\n{\n  \"a\": 1\n}\n```"
        );
        assert_eq!(
            json_page("r.json", "not json"),
            "# r.json\n\n```json\nnot json\n```"
        );
    }

    #[test]
    fn an_items_own_tags_come_first_and_a_rule_reads_them() {
        let set = RouteSet {
            rules: vec![RouteRule {
                when: vec![RouteTest {
                    field: RouteField::Tag,
                    is: RouteMatch::Equals,
                    values: vec!["hub:memory".to_owned()],
                    not: false,
                }],
                project: Some("Research Lab".to_owned()),
                tags: vec!["Routed By Tag".to_owned()],
            }],
            ..RouteSet::default()
        };
        let tags = ["Hub:MEMORY".to_owned(), "hub:memory".to_owned()];
        let route = set.route(&Routed {
            own_id: "a.md",
            text: "",
            stated_type: Some("note"),
            tags: &tags,
        });
        assert_eq!(route.tags, ["hub:memory", "routed-by-tag"]);
        assert_eq!(route.project.as_deref(), Some("Research Lab"));
        assert_eq!(
            route.kind.as_deref(),
            Some("note"),
            "a set with no table keeps the stated type"
        );
    }

    #[test]
    fn an_id_is_a_path_inside_its_folder_and_never_one_of_the_machine() {
        for id in [
            "a.md",
            "notes/a.md",
            "a b/c.d.md",
            "日本/案件.md",
            ".hidden",
        ] {
            assert_eq!(not_a_relative_id(id), None, "{id}");
        }
        for id in [
            "",
            "/var/example/notes/a.md",
            "/mnt/archive/a.md",
            "~/a.md",
            "../a.md",
            "notes/../a.md",
            "./a.md",
            "notes//a.md",
            "D:\\example\\a.md",
            "D:/example/a.md",
            "file:///var/example/a.md",
            "a\nb.md",
        ] {
            assert!(not_a_relative_id(id).is_some(), "{id:?} is refused");
        }
    }

    #[test]
    fn a_repositorys_name_is_a_name_and_no_path() {
        assert_eq!(repo_name("oneiron").as_deref(), Ok("oneiron"));
        assert_eq!(repo_name("oneiron.git").as_deref(), Ok("oneiron"));
        assert_eq!(
            repo_name("Oneiron-Docs_2.0").as_deref(),
            Ok("Oneiron-Docs_2.0")
        );
        for raw in [
            "",
            ".git",
            "/var/example/git/oneiron.git",
            "/var/example/work-tree/oneiron",
            "srv/oneiron",
            "..",
            "a..b",
            "C:\\repos\\oneiron",
            "-oneiron",
            ".oneiron",
            "one iron",
            "oneiron\n",
            "file://oneiron",
            "~oneiron",
        ] {
            assert!(repo_name(raw).is_err(), "{raw:?} is refused");
        }
        assert!(repo_name(&"a".repeat(129)).is_err() && repo_name(&"a".repeat(128)).is_ok());
    }
}
