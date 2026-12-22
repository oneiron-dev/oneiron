//! Need G3, the parts a body stages: each is on the disk, sealed, from its staging on, and leaves the working memory;
//! the act's commit binds the parts as they lie, and an act that ends refused leaves none of them. Each through a
//! rooted vault in a temporary folder, by `open`, `call` and `tick` only, with the two packs of `bytes_tests`.


fn home() -> core_rows::scope::Place {
    super::bytes_tests::home()
}
