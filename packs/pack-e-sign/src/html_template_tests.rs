// COPIED FROM crates/oneiron/src/blob_artifact/esign/template_tests.rs @ fc850abbb26 (the ceilings added below)
//! Parsed output tests of the native HTML renderer.
use super::*;
use lopdf::Document;
fn template(html: &str) -> HtmlContentTemplate {
    HtmlContentTemplate {
        html: html.into(),
        page: TemplatePage::default(),
    }
}
#[test]
fn template_does_not_execute_fetch_or_silently_drop_unsupported_visual_content() {
    for html in [
        "<script>alert(1)</script>",
        "<img src='https://outside.test/a'>",
        "<p onclick='evil()'>x</p>",
        "<p style='position:absolute'>x</p>",
        "<style>@import url(https://outside.test)</style><p>x</p>",
    ] {
        assert_eq!(
            render_html_template(&template(html), &BTreeMap::new()).unwrap_err(),
            ContentTemplateError::UnsupportedHtml
        );
    }
    assert_eq!(
        render_html_template(&template("<p>{{missing}}</p>"), &BTreeMap::new()).unwrap_err(),
        ContentTemplateError::MergeField
    );
    assert_eq!(
        render_html_template(
            &template("<p title='{{value}}'>x</p>"),
            &BTreeMap::from([("value".into(), "x".into())])
        )
        .unwrap_err(),
        ContentTemplateError::UnsupportedHtml
    );
    let bytes = render_html_template(
        &template("<p>{{value}}</p>"),
        &BTreeMap::from([("value".into(), "<script>not executed</script>".into())]),
    )
    .unwrap();
    assert!(
        Document::load_mem(&bytes)
            .unwrap()
            .extract_text(&[1])
            .unwrap()
            .contains("<script>not executed</script>")
    );
}

#[test]
fn a_template_past_its_ceilings_is_refused_and_the_same_input_gives_the_same_bytes() {
    let values = BTreeMap::from([("value".into(), "x".repeat(MERGE_VALUE_BYTES_AT_MOST))]);
    let repeated =
        "<p>{{value}}</p>".repeat(MERGED_TEXT_BYTES_AT_MOST / MERGE_VALUE_BYTES_AT_MOST + 1);
    assert_eq!(
        render_html_template(&template(&repeated), &values).unwrap_err(),
        ContentTemplateError::Limit
    );
    // The old template took any number of rules: 257 are no ceiling's business.
    let few: String = (0..257).map(|i| format!(".c{i} {{ }}")).collect();
    assert!(render_html_template(&template(&format!("<style>{few}</style><p>x</p>")), &BTreeMap::new()).is_ok());
    let rules: String = (0..=CSS_RULES_AT_MOST)
        .map(|i| format!(".c{i} {{ }}"))
        .collect();
    let styled = format!("<style>{rules}</style><p>x</p>");
    assert_eq!(
        render_html_template(&template(&styled), &BTreeMap::new()).unwrap_err(),
        ContentTemplateError::Limit
    );
    let page = "<h1>Lease</h1><p>{{name}} agrees.</p><table><tr><td>a</td><td>b</td></tr></table>";
    let values = BTreeMap::from([("name".into(), "A. Tenant".into())]);
    let first = render_html_template(&template(page), &values).unwrap();
    assert_eq!(
        first,
        render_html_template(&template(page), &values).unwrap()
    );
    assert!(
        Document::load_mem(&first)
            .unwrap()
            .extract_text(&[1])
            .unwrap()
            .contains("A. Tenant")
    );
}
