use std::io::{Cursor, Write};

/// A zip of `(name, bytes)` files, stored, and then the symbolic links `(name, target)`.
pub fn zip_of(files: &[(&str, &[u8])], links: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored =
        zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in files {
        writer.start_file(*name, stored).expect("start");
        writer.write_all(bytes).expect("write");
    }
    for (name, target) in links {
        writer.add_symlink(*name, *target, stored).expect("link");
    }
    writer.finish().expect("finish").into_inner()
}
