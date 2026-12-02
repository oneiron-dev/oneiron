// PORTED FROM crates/oneiron/src/blob_artifact/esign/template.rs @ fc850abbb26
// (with the forms of crates/oneiron-store/src/blob_artifact/esign/template.rs and `page_tree` of
// crates/oneiron/src/blob_artifact/esign/render.rs)
//! A template and its values become the same PDF bytes every time: HTML of a fixed safe subset is merged with
//! `{{key}}` values in text nodes only (values are text, never HTML) and typeset with the PDF standard fonts. No
//! script, network, file, clock or host font takes part; anything unsafe or unsupported is refused, never dropped.
//! An uploaded PDF needs no template and never enters this module.
use lopdf::{Document, Object, ObjectId, dictionary};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod html;
mod layout;

/// The largest template read (added in the port: the old template had no ceiling).
pub const TEMPLATE_HTML_BYTES_AT_MOST: usize = 4 * 1024 * 1024;
/// The most merge values, and the longest one (added in the port).
pub const MERGE_VALUES_AT_MOST: usize = 4_096;
pub const MERGE_VALUE_BYTES_AT_MOST: usize = 64 * 1024;
/// The most text the merge makes, all text nodes together (added in the port).
pub const MERGED_TEXT_BYTES_AT_MOST: usize = 16 * 1024 * 1024;
/// The most CSS rules a template's style elements declare: each node is matched against each, so the count has
/// a ceiling in code (NEW in the port: the old template took any number). Set high: it is no policy.
pub const CSS_RULES_AT_MOST: usize = 4_096;
/// The most kids one node of the page tree holds before the tree nests (ISO 32000-1 section 7.7.3.2).
const PAGE_TREE_FANOUT: usize = 8191;

type Result<T> = std::result::Result<T, ContentTemplateError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentTemplateError {
    /// Past a ceiling, or a codec's bound such as a PDF beyond the writer's offset width.
    Limit,
    /// A merge field missing or not well formed.
    MergeField,
    /// Unsafe or unsupported HTML or CSS.
    UnsupportedHtml,
    /// An invalid page.
    Geometry,
    /// Text the standard font cannot show.
    Font,
    /// Content that does not fit.
    Overflow,
    /// The PDF writer failed.
    Pdf,
}

/// A page in PDF points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TemplatePage {
    pub width: f64,
    pub height: f64,
    pub margin: f64,
}

impl Default for TemplatePage {
    fn default() -> Self {
        Self {
            width: 595.28,
            height: 841.89,
            margin: 48.,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HtmlContentTemplate {
    pub html: String,
    pub page: TemplatePage,
}

/// The PDF of `template` merged with `values`.
pub fn render_html_template(
    template: &HtmlContentTemplate,
    values: &BTreeMap<String, String>,
) -> Result<Vec<u8>> {
    let p = template.page;
    if [p.width, p.height, p.margin].iter().any(|v| !v.is_finite())
        || p.width < 72.
        || p.height < 72.
        || p.width > 14400.
        || p.height > 14400.
        || p.margin < 0.
        || p.margin * 2. + 36. >= p.width.min(p.height)
    {
        return Err(ContentTemplateError::Geometry);
    }
    if template.html.len() > TEMPLATE_HTML_BYTES_AT_MOST
        || values.len() > MERGE_VALUES_AT_MOST
        || values
            .values()
            .any(|value| value.len() > MERGE_VALUE_BYTES_AT_MOST)
    {
        return Err(ContentTemplateError::Limit);
    }
    let document = html::parse(&template.html, values)?;
    let mut flow = layout::Flow::new(p);
    html::render(&document, &mut flow)?;
    flow.finish()
}

/// Writes the page tree under `root` with `kids`, nesting past one node's kids.
fn page_tree(out: &mut Document, root: ObjectId, kids: Vec<Object>) -> Result<()> {
    let total = kids.len() as i64;
    let mut level: Vec<(Object, i64)> = kids.into_iter().map(|kid| (kid, 1)).collect();
    while level.len() > PAGE_TREE_FANOUT {
        let mut next = Vec::with_capacity(level.len().div_ceil(PAGE_TREE_FANOUT));
        for group in level.chunks(PAGE_TREE_FANOUT) {
            let node = out.new_object_id();
            let mut count = 0;
            let mut node_kids = Vec::with_capacity(group.len());
            for (kid, leaves) in group {
                let reference = kid.as_reference().map_err(|_| ContentTemplateError::Pdf)?;
                let page = out.get_object_mut(reference).and_then(Object::as_dict_mut);
                page.map_err(|_| ContentTemplateError::Pdf)?
                    .set("Parent", node);
                count += leaves;
                node_kids.push(kid.clone());
            }
            let mut tree = dictionary! { "Type" => "Pages", "Parent" => root, "Count" => count };
            tree.set("Kids", node_kids);
            out.objects.insert(node, tree.into());
            next.push((Object::Reference(node), count));
        }
        level = next;
    }
    let kids: Vec<Object> = level.into_iter().map(|(kid, _)| kid).collect();
    out.objects.insert(
        root,
        dictionary! { "Type" => "Pages", "Count" => total, "Kids" => kids }.into(),
    );
    Ok(())
}

#[cfg(test)]
#[path = "html_template_tests.rs"]
mod tests;
