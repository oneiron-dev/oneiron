# forms-themes: notes

The published forms of the pack `themes`. What the pack does and keeps stands in `packs/pack-themes/NOTES.md`; the layout rule of the bytes stands at the top of `src/lib.rs`, and earlier bytes are kept in `kept_bytes.tsv`.

- A face in JSON is a number or an object, and the door cannot list that pair field by field: a picture's `place` may be left out, and the door lists only the fields a type needs. So a face says in one sentence what it is (`FACE_SAYS`), the door's schema shows that sentence, and `FileFace` itself refuses a field it does not have.

## Five-Loss Guard List (break-to-prove)

Run `python3 -I tools/check_guards.py --repeats 3 forms-themes pack-themes` from the workspace root. Each named test must pass on the unchanged code and fail on all three runs with its break applied.

- **sole-copy data lost**: A face sent as a picture is read as that file and version, never as a number. Guard: `tests/kept_bytes.rs::kept_bytes_read_and_write_the_same`. Break: in `src/lib.rs`, `serialize`, `Face::File(file) => serializer.serialize_newtype_variant("Face", 1, "File", file),` becomes `Face::File(file) => serializer.serialize_newtype_variant("Face", 0, "File", file),`.
