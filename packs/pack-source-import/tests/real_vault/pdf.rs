use crate::fixtures::{
    attach, document, home, installed, only_document, request, run, stored_documents, upload,
};
use core_pack_api::base::{fingerprint::Id, register::Name};
use core_pack_api::decls::setting::Value;
use miniz_oxide::deflate::compress_to_vec_zlib;
use pack_source_import::forms::{Adapter, Format};
use pack_source_import::{keys, verbs, words};
use proofs_host::{Vault, refused};
use std::io::Write;

struct Pdf {
    vault: Vault,
    source: Id,
}

impl Pdf {
    fn open() -> Self {
        let mut vault = installed();
        let source = attach(&mut vault, Adapter::Shipped(Format::Pdf), false);
        Self { vault, source }
    }

    fn text(&mut self, bytes: &[u8]) -> String {
        let v = &mut self.vault;
        let ran = run(v, self.source, bytes, Some("guide"));
        assert_eq!(ran.counts.landed, 1);
        let id = only_document(v, ran.batch);
        let seen = document(v, id);
        assert!(!seen.of_turns);
        assert_eq!(seen.title, "guide");
        seen.text
    }

    fn refuses(&mut self, bytes: &[u8], word: Name) {
        let v = &mut self.vault;
        let before = stored_documents(v);
        let args = request(self.source, Some(upload(v, bytes)), Some("guide"));
        assert_eq!(
            refused(v.owner_answer(verbs::RUN, &args, home())).word,
            word
        );
        assert_eq!(stored_documents(v), before);
    }
}

fn stream(pdf: &mut Vec<u8>, id: usize, dict: &str, data: &[u8]) {
    writeln!(
        pdf,
        "{id} 0 obj\n<< {dict} /Length {} >>\nstream",
        data.len()
    )
    .unwrap();
    pdf.extend(data);
    pdf.extend(b"\nendstream\nendobj\n");
}

const ONE_PAGE: &[u8] = b"%PDF-1.5\n\
    1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
    2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n";
const TWO_PAGES: &[u8] = b"%PDF-1.5\n\
    1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
    2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >> endobj\n";
const TRAILER: &[u8] = b"startxref\n0\n%%EOF\n";
const OBJECT_STREAM: &str = "/Type /ObjStm /N 1 /First 4 /Filter /FlateDecode";

#[test]
fn plain_and_compressed_revisions_supersede_only_the_named_page() {
    let mut file = TWO_PAGES.to_vec();
    stream(&mut file, 5, "", b"BT (old page one) Tj ET");
    stream(&mut file, 6, "", b"BT (compressed page two) Tj ET");
    let pages = b"3 0 4 48\n\
        << /Type /Page /Parent 2 0 R /Contents 5 0 R >>\n\
        << /Type /Page /Parent 2 0 R /Contents 6 0 R >>\n";
    stream(
        &mut file,
        10,
        "/Type /ObjStm /N 2 /First 9 /Filter /FlateDecode",
        &compress_to_vec_zlib(pages, 6),
    );
    file.extend(TRAILER);
    assert_eq!(Pdf::open().text(&file), "old page one\ncompressed page two");
    stream(&mut file, 7, "", b"BT (updated page one) Tj ET");
    file.extend(b"3 0 obj << /Type /Page /Parent 2 0 R /Contents 7 0 R >> endobj\n");
    file.extend(TRAILER);
    let revised = Pdf::open().text(&file);
    assert!(revised.contains("updated page one") && revised.contains("compressed page two"));
    assert!(!revised.contains("old page one"));

    let mut file = ONE_PAGE.to_vec();
    file.extend(b"3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R >> endobj\n");
    stream(&mut file, 4, "", b"BT (stale plain page) Tj ET");
    file.extend(TRAILER);
    stream(&mut file, 5, "", b"BT (fresh objstm page) Tj ET");
    let page = b"3 0\n<< /Type /Page /Parent 2 0 R /Contents 5 0 R >>\n";
    stream(&mut file, 10, OBJECT_STREAM, &compress_to_vec_zlib(page, 6));
    file.extend(TRAILER);
    assert_eq!(Pdf::open().text(&file), "fresh objstm page");
}

#[test]
fn unreadable_page_index_keeps_plain_text_but_excludes_binary_noise() {
    let mut file = TWO_PAGES.to_vec();
    stream(
        &mut file,
        10,
        "/Type /ObjStm /N 1 /First 4 /Filter /ASCII85Decode",
        b"9jqo^BlbD-Bl",
    );
    file.extend(b"3 0 obj << /Type /Page /Parent 2 0 R /Contents 5 0 R >> endobj\n");
    stream(&mut file, 5, "", b"BT (plain page one) Tj ET");
    stream(&mut file, 6, "", b"BT (unreferenced page two) Tj ET");
    stream(&mut file, 7, "", b"\x00\xff BT (binary noise) Tj (");
    file.extend(TRAILER);
    assert_eq!(
        Pdf::open().text(&file),
        "plain page one\nunreferenced page two"
    );
}

#[test]
fn object_stream_and_content_share_the_decoded_byte_budget() {
    let padded = |s: &str| compress_to_vec_zlib(format!("{s:1024}").as_bytes(), 6);
    let mut file = ONE_PAGE.to_vec();
    let page = padded("3 0\n<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>\n");
    stream(&mut file, 10, OBJECT_STREAM, &page);
    stream(
        &mut file,
        4,
        "/Filter /FlateDecode",
        &padded("BT (budget check) Tj ET"),
    );
    file.extend(TRAILER);
    assert!(file.len() < 1024);
    let mut pdf = Pdf::open();
    for limit in [2048, 2047, 1023] {
        let bounds = Value::Map([("note_bytes".into(), Value::Int(limit))].into());
        pdf.vault.put_setting(keys::PARSE_BOUNDS, bounds);
        if limit == 2048 {
            assert_eq!(pdf.text(&file), "budget check");
        } else {
            pdf.refuses(&file, words::OVER_CEILING);
        }
    }
    let mut too_many = b"%PDF-1.5\n".to_vec();
    stream(
        &mut too_many,
        10,
        "/Type /ObjStm /N 16385 /First 4",
        b"3 0 0",
    );
    stream(&mut too_many, 4, "", b"BT (hi) Tj ET");
    too_many.extend(TRAILER);
    Pdf::open().refuses(&too_many, words::OVER_CEILING);
}

#[test]
fn pdf_reader_handles_incremental_linearized_indirect_length_and_bdc_inline_images() {
    let mut pdf = b"%PDF-1.7\n8 0 obj << /Linearized 1 /L 0876 /O 3 /N 1 >> endobj\n\
        xref\n8 1\n0000000009 00000 n \n\
        trailer\n<< /Size 9 /Root 1 0 R /Prev 0670 >>\nstartxref\n0\n%%EOF\n\
        1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
        2 0 obj << /Type /Pages /Count 1 /Kids [3 0 R] >> endobj\n\
        3 0 obj\n<< /Type /Page /Parent 2 0 R /Contents [4 0 R 5 0 R] >>\nendobj\n\
        4 0 obj\n<< /Length 21 >>\nstream\nBT (superseded) Tj ET\nendstream\nendobj\n\
        5 0 obj\n<< /Length 139 >>\nstream\n\
        BT /Artifact << /Attached [/Bottom] /Type /Pagination >> BDC (bottom) Tj EMC ET\n\
        BI /W 3 /H 1 /CS /G /BPC 8 ID (\xff< EI\nBT (after image) Tj ET\nendstream\nendobj\n\
        7 0 obj\n<< /N 3 /Length 23 >>\nstream\n\x00\xff BT (profile) Tj ET (\nendstream\nendobj\n\
        xref\n0 6\n0000000000 65535 f \n0000000154 00000 n \n0000000203 00000 n \n\
        0000000260 00000 n \n0000000331 00000 n \n0000000402 00000 n \n7 1\n0000000592 00000 n \n\
        trailer\n<< /Size 9 /Root 1 0 R >>\nstartxref\n62\n%%EOF\n"
        .to_vec();
    let first = Pdf::open().text(&pdf);
    assert!(first.contains("superseded"));
    assert!(first.contains("bottom") && first.contains("after image"));
    assert!(!first.contains("profile"));

    // Replace object 4. The last byte of the zlib checksum is CR; only the LF is a delimiter.
    pdf.extend(b"4 0 obj\n<< /Length 6 0 R /Filter /FlateDecode >>\nstream\n");
    pdf.extend([
        120, 156, 115, 10, 81, 208, 40, 74, 77, 81, 40, 74, 77, 77, 41, 214, 84, 8, 201, 82, 112,
        13, 1, 0, 63, 169, 6, 13,
    ]);
    pdf.extend(
        b"\nendstream\nendobj\n6 0 obj 28 endobj\n\
        xref\n4 1\n0000000876 00000 n \n6 1\n0000000978 00000 n \n\
        trailer\n<< /Size 9 /Root 1 0 R /Prev 62 >>\nstartxref\n996\n%%EOF",
    );
    let revised = Pdf::open().text(&pdf);
    assert!(!revised.contains("superseded"));
    assert!(revised.contains("red reeds") && revised.contains("after image"));
}

#[test]
fn bounded_pdf_accepts_plain_and_deflated_text_but_never_lands_a_prefix() {
    let pdf = |compressed: &[u8]| {
        let plain = br#"% (outside) Tj
BT /F1 12 Tf (first \(page\)) Tj (a\040b) ' 0 0 <6364> " ET"#;
        let mut file = b"%PDF-1.7\n%\x80\x81\x82\x83\n".to_vec();
        let mut xref = String::from("xref\n0 7\n0000000000 65535 f \n");
        let mut object = |n, body: &str, data: Option<&[u8]>| {
            xref.push_str(&format!("{:010} 00000 n \n", file.len()));
            file.extend(format!("{n} 0 obj\n{body}\n").as_bytes());
            if let Some(stream) = data {
                file.extend(b"stream\r\n");
                file.extend(stream);
                file.extend(b"\nendstream\n");
            }
            file.extend(b"endobj\n");
        };
        object(1, "<< /Type /Catalog /Pages 2 0 R >>", None);
        object(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", None);
        object(
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
            /Resources << /Font << /F1 4 0 R >> >> /Contents [5 0 R 6 0 R] >>",
            None,
        );
        object(
            4,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
            None,
        );
        object(5, &format!("<< /Length {} >>", plain.len()), Some(plain));
        object(
            6,
            &format!("<< /Filter /FlateDecode /Length {} >>", compressed.len()),
            Some(compressed),
        );
        let start = file.len();
        file.extend(
            format!("{xref}trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF")
                .as_bytes(),
        );
        file
    };
    let mut v = Pdf::open();
    let mut flate = compress_to_vec_zlib(b"BT (second) Tj [<6e6578> -20 (t)] TJ ET", 6);
    assert_eq!(v.text(&pdf(&flate)), "first (page)\na b\ncd\nsecond\nnext");

    // A zlib stream of 4 MiB + 1 spaces. An earlier valid stream must not land alone.
    let mut bomb = vec![
        120, 156, 237, 193, 129, 0, 0, 0, 0, 195, 32, 149, 249, 83, 30, 228, 85, 1,
    ];
    bomb.extend(std::iter::repeat_n(0, 4063));
    bomb.extend([156, 27, 197, 16, 120, 33]);
    *flate.last_mut().unwrap() ^= 1;
    v.refuses(&pdf(&bomb), words::OVER_CEILING);
    v.refuses(&pdf(&flate), words::INPUT_UNREADABLE);
    assert_eq!(stored_documents(&mut v.vault), ["guide"]);
}
