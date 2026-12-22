//! THE DEFAULT POLICY (no row of the Owner's that lets reversible work go unasked): the work `fold.write` makes no
//! held call; its act `fold.land` is asked first (it names no row), then the writer's paid call it makes (it names
//! every row its request is made from). Each try walks the attempts from the first, so a held attempt is found
//! again and no ask opens while one waits.
