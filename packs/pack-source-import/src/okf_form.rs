// PORTED FROM crates/oneiron-store/src/serialize/okf_bundle.rs @ fc850abbb26 (the concept, its front matter and its text)
// PORTED FROM crates/oneiron/src/serialize/okf_bundle.rs @ fc850abbb26 (the bundle: one concept for each row, an index for each kind, the root index)
//! The Open Knowledge Format v0.1 form: rows in, the files of a bundle out. Each row is one markdown concept with
//! YAML front matter at `<kind>/<id>.md`; links are bundle-relative markdown links; an `index.md` lists each folder.
//! Lossy by design and labelled so: it is not a full copy and does not import again as one.
//!
//! Values in, values out: no row, no call of the core, no clock (the moment of the export is handed in).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

/// The OKF spec version this bundle follows.
pub const OKF_SPEC_VERSION: &str = "0.1";

const TITLE_CHARS: usize = 120;
const DESCRIPTION_CHARS: usize = 160;
const INLINE_CHARS: usize = 400;

/// What every OKF reader is told the bundle drops.
pub const LOSS_DECLARATION: &str = "This bundle is not a full copy of the vault. It is a lossy \
Open Knowledge Format view for other tools. It drops bi-temporal validity (only the time \
each record was learned is kept, as `timestamp`), confidence, approval and lifecycle, \
per-claim provenance beyond the citations listed, typed edge values (weight, valence, \
provenance), resolved entity identity across bundles, code-run results, skill and pack \
source packages, agent bundles and every custody secret. The full copy is the Owner's \
archive of the whole vault, which a fresh vault takes in.";

/// One row of the caller's view, as the form reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OkfRow {
    /// The row's kind, by its name.
    pub kind: String,
    /// The row's id, in hex.
    pub id: String,
    /// Its title: an entity's label, a claim's predicate; `None` or blank when it has none.
    pub title: Option<String>,
    /// Its main text: a record's text, an entity's document, a claim's value.
    pub text: Option<String>,
    /// Its other named values, shown under "Fields". A value that is the id of an exported row becomes its link.
    pub fields: Vec<(String, String)>,
    /// When it was learned, in seconds since 1 January 1970.
    pub learned_at_s: u64,
    /// Its links: the relation's name and the target row's id.
    pub links: Vec<(String, String)>,
    /// What it cites: ids or words.
    pub citations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Concept {
    pub path: String,
    pub kind: String,
    pub id: String,
    pub title: String,
    pub description: String,
    pub timestamp: String,
}

/// The concept a row becomes: its path, its title (its own, else its kind and the first eight characters of its
/// id) and its description (the start of its text, else a line that names its kind).
pub fn concept(row: &OkfRow) -> Concept {
    let stated = |text: &Option<String>| text.as_deref().filter(|text| !text.trim().is_empty()).map(str::to_owned);
    let short = row.id.get(..8).unwrap_or(&row.id);
    let title = stated(&row.title).map_or_else(|| format!("{} {short}", kind_title(&row.kind)), |title| one_line(&title, TITLE_CHARS));
    let description = stated(&row.text).map_or_else(|| format!("An Oneiron {} record.", row.kind), |text| one_line(&text, DESCRIPTION_CHARS));
    Concept { path: format!("{}/{}.md", row.kind, row.id), kind: row.kind.clone(), id: row.id.clone(), title, description, timestamp: rfc3339(row.learned_at_s) }
}

/// The text of a concept: front matter, its title, its main text, then its fields, links and citations. `titles`
/// names every exported row by its id (its title and its path), so an id becomes a link.
pub fn render_concept(concept: &Concept, row: &OkfRow, titles: &BTreeMap<&str, (&str, &str)>) -> String {
    let mut text = frontmatter(&format!("Oneiron {}", kind_title(&concept.kind)), &concept.title, &concept.description, &concept.timestamp, &[("oneiron_id", concept.id.as_str()), ("oneiron_kind", concept.kind.as_str())]);
    let _ = writeln!(text, "# {}\n", concept.title);
    if let Some(main) = row.text.as_deref().filter(|text| !text.trim().is_empty()) {
        let _ = writeln!(text, "{}\n", main.trim_end());
    }
    if !row.fields.is_empty() {
        let _ = writeln!(text, "# Fields\n");
        for (key, value) in &row.fields {
            let _ = writeln!(text, "- **{key}**: {}", inline(value, titles));
        }
        text.push('\n');
    }
    if !row.links.is_empty() {
        let _ = writeln!(text, "# Links\n");
        for (kind, target) in &row.links {
            match titles.get(target.as_str()) {
                Some((title, path)) => {
                    let _ = writeln!(text, "- {kind}: [{}](/{path})", link_text(title));
                }
                None => {
                    let _ = writeln!(text, "- {kind}: {target}");
                }
            }
        }
        text.push('\n');
    }
    if !row.citations.is_empty() {
        let _ = writeln!(text, "# Citations\n");
        for (index, citation) in row.citations.iter().enumerate() {
            let _ = writeln!(text, "[{}] {}", index + 1, inline(citation, titles));
        }
        text.push('\n');
    }
    text
}

/// OKF front matter: `type` is the one required key; `title`, `description` and `timestamp` are written too, as
/// the format's reference tooling requires them. Strings are YAML double-quoted scalars.
pub fn frontmatter(kind: &str, title: &str, description: &str, timestamp: &str, extra: &[(&str, &str)]) -> String {
    let quote = |text: &str| serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned());
    let mut text = String::from("---\n");
    let _ = writeln!(text, "type: {}", quote(kind));
    let _ = writeln!(text, "title: {}", quote(title));
    let _ = writeln!(text, "description: {}", quote(description));
    let _ = writeln!(text, "timestamp: {}", quote(timestamp));
    let _ = writeln!(text, "tags: [\"oneiron\"]");
    let _ = writeln!(text, "oneiron_copy: \"lossy\"");
    for (key, value) in extra {
        let _ = writeln!(text, "{key}: {}", quote(value));
    }
    text.push_str("---\n\n");
    text
}

/// The files of the bundle, by path: one concept for each row, `<kind>/index.md` for each kind, and the root
/// `index.md` with the declaration of what the bundle drops. The same rows give the same files, whatever their order.
pub fn bundle(rows: &[OkfRow], exported_at_s: u64) -> BTreeMap<String, String> {
    let mut concepts: Vec<(Concept, &OkfRow)> = rows.iter().map(|row| (concept(row), row)).collect();
    concepts.sort_by(|a, b| a.0.path.cmp(&b.0.path));
    let titles: BTreeMap<&str, (&str, &str)> = concepts.iter().map(|(c, _)| (c.id.as_str(), (c.title.as_str(), c.path.as_str()))).collect();
    let stamp = rfc3339(exported_at_s);
    let mut files = BTreeMap::new();
    let mut kinds: BTreeMap<&str, Vec<&Concept>> = BTreeMap::new();
    for (concept, row) in &concepts {
        kinds.entry(concept.kind.as_str()).or_default().push(concept);
        files.insert(concept.path.clone(), render_concept(concept, row, &titles));
    }
    for (kind, list) in &kinds {
        let mut text = frontmatter("Index", &format!("{} ({})", kind_title(kind), list.len()), &format!("Every {kind} record in this lossy OKF view of an Oneiron vault."), &stamp, &[]);
        let _ = writeln!(text, "# {}\n", kind_title(kind));
        for concept in list {
            let _ = writeln!(text, "- [{}](/{}) {}", link_text(&concept.title), concept.path, concept.description);
        }
        files.insert(format!("{kind}/index.md"), text);
    }
    let mut root = frontmatter("Index", "Oneiron vault (OKF export, not a full copy)", "A lossy Open Knowledge Format view of an Oneiron vault, for other tools.", &stamp, &[("okf_version", OKF_SPEC_VERSION)]);
    let _ = writeln!(root, "# Not a full copy\n\n{LOSS_DECLARATION}\n\n# Contents\n");
    for (kind, list) in &kinds {
        let _ = writeln!(root, "- [{}](/{kind}/index.md) {} records", kind_title(kind), list.len());
    }
    files.insert("index.md".to_owned(), root);
    files
}

/// The bundle as one ZIP: its files in path order, deflated. `None` when the archive cannot be written.
pub fn bundle_zip(rows: &[OkfRow], exported_at_s: u64) -> Option<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    for (path, text) in bundle(rows, exported_at_s) {
        zip.start_file(path, options).ok()?;
        zip.write_all(text.as_bytes()).ok()?;
    }
    Some(zip.finish().ok()?.into_inner())
}

/// A value inline in markdown: an exported row's id becomes its link.
fn inline(value: &str, titles: &BTreeMap<&str, (&str, &str)>) -> String {
    match titles.get(value) {
        Some((title, path)) => format!("[{}](/{path})", link_text(title)),
        None => one_line(value, INLINE_CHARS),
    }
}

/// Text on one line, cut after `limit` characters with an ellipsis.
pub fn one_line(text: &str, limit: usize) -> String {
    let line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(limit) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}

pub fn link_text(title: &str) -> String {
    title.replace(['[', ']'], "")
}

pub fn kind_title(kind: &str) -> String {
    let mut chars = kind.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect::<String>().replace('_', " "))
}

pub fn rfc3339(seconds: u64) -> String {
    i64::try_from(seconds)
        .ok()
        .and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0))
        .map_or_else(|| "1970-01-01T00:00:00Z".to_owned(), |stamp| stamp.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn row(kind: &str, id: &str, title: Option<&str>, text: Option<&str>) -> OkfRow {
        OkfRow { kind: kind.into(), id: id.into(), title: title.map(str::to_owned), text: text.map(str::to_owned), learned_at_s: 1_757_840_010, ..OkfRow::default() }
    }

    #[test]
    fn a_concept_has_the_forms_front_matter_its_title_its_text_and_a_link_for_an_exported_id() {
        let mut note = row("notes.note", "aaaaaaaa11111111", Some("Tides [draft]"), Some("Spring tides\nfollow the new moon."));
        note.links = vec![("mentions".into(), "bbbbbbbb22222222".into()), ("mentions".into(), "not-exported".into())];
        note.fields = vec![("author".into(), "bbbbbbbb22222222".into())];
        note.citations = vec!["bbbbbbbb22222222".into(), "a tide table".into()];
        let person = row("people.person", "bbbbbbbb22222222", None, None);
        let files = bundle(&[person, note], 1_757_926_400);
        assert_eq!(files.keys().map(String::as_str).collect::<Vec<_>>(), ["index.md", "notes.note/aaaaaaaa11111111.md", "notes.note/index.md", "people.person/bbbbbbbb22222222.md", "people.person/index.md"]);
        let text = &files["notes.note/aaaaaaaa11111111.md"];
        let expected = "---\ntype: \"Oneiron Notes.note\"\ntitle: \"Tides [draft]\"\ndescription: \"Spring tides follow the new moon.\"\ntimestamp: \"2025-09-14T08:53:30Z\"\ntags: [\"oneiron\"]\noneiron_copy: \"lossy\"\noneiron_id: \"aaaaaaaa11111111\"\noneiron_kind: \"notes.note\"\n---\n\n# Tides [draft]\n\nSpring tides\nfollow the new moon.\n\n# Fields\n\n- **author**: [People.person bbbbbbbb](/people.person/bbbbbbbb22222222.md)\n\n# Links\n\n- mentions: [People.person bbbbbbbb](/people.person/bbbbbbbb22222222.md)\n- mentions: not-exported\n\n# Citations\n\n[1] [People.person bbbbbbbb](/people.person/bbbbbbbb22222222.md)\n[2] a tide table\n\n";
        assert_eq!(text, expected);
        // A row with no title and no text: its kind and the start of its id, and a line that names its kind.
        assert!(files["people.person/bbbbbbbb22222222.md"].contains("description: \"An Oneiron people.person record.\""));
        // The kind's index lists its concepts; brackets leave a link's text. The root says what the bundle drops.
        assert!(files["notes.note/index.md"].contains("- [Tides draft](/notes.note/aaaaaaaa11111111.md) Spring tides follow the new moon."));
        let root = &files["index.md"];
        assert!(root.contains("okf_version: \"0.1\"") && root.contains(LOSS_DECLARATION) && root.contains("- [Notes.note](/notes.note/index.md) 1 records"));
        assert!(root.contains("timestamp: \"2025-09-15T08:53:20Z\""), "the moment of the export is the one handed in");
    }

    #[test]
    fn the_bundle_is_one_zip_of_its_files_and_the_same_rows_give_the_same_bytes() {
        let rows = [row("notes.note", "aa", Some("One"), Some("first")), row("notes.note", "bb", Some("Two"), Some("second"))];
        let zipped = bundle_zip(&rows, 7).expect("a zip");
        let mut reversed = rows.to_vec();
        reversed.reverse();
        assert_eq!(bundle_zip(&reversed, 7).expect("a zip"), zipped, "whatever the order of the rows");
        let mut archive = zip::ZipArchive::new(Cursor::new(zipped)).expect("it reads");
        let names: Vec<String> = (0..archive.len()).map(|at| archive.by_index(at).expect("an entry").name().to_owned()).collect();
        assert_eq!(names, ["index.md", "notes.note/aa.md", "notes.note/bb.md", "notes.note/index.md"]);
    }

    proptest! {
        /// A line is one line, holds at most `limit` characters before its ellipsis, and a moment past the
        /// calendar's end reads as the first day.
        #[test]
        fn one_line_is_one_line_within_its_limit(text in "\\PC{0,60}(\n\\PC{0,20})?", limit in 1usize..50) {
            let line = one_line(&text, limit);
            prop_assert!(!line.contains('\n') && line.trim_end_matches('…').chars().count() <= limit);
            prop_assert_eq!(rfc3339(u64::MAX), "1970-01-01T00:00:00Z");
        }
    }
}
