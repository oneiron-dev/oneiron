// Each fixture has the same name as the two independently compiled types.
macro_rules! matching_forms {
    ($kept:ident, $source:ident, $publisher:path; $($name:ident),+ $(,)?) => {{
        use $publisher as published_forms;
        $(
            $kept.holds::<$source::$name, published_forms::$name>(stringify!($name));
        )+
    }};
}
