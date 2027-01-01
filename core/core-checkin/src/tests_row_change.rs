use super::*;

#[test]
fn an_owners_row_reaches_the_guard_only_when_it_is_looser_than_it_stood() {
    use Mode::*;
    let policy = |mode| row(
        Subject::Effect(effects::ERASE), Reach::At(project_place("p1")),
        Whom::Role(roles::DEPUTY), mode, Author::OwnerLoosening(person("owner")),
    );
    for (from, loosens_to) in [
        (AlwaysAsk, &[NeverAsk, AskWhenUnsure][..]),
        (AskWhenUnsure, &[NeverAsk]),
        (NeverAsk, &[]),
    ] {
        for to in [AlwaysAsk, AskWhenUnsure, NeverAsk] {
            let found = row_change_reaches(&RowChange::Put(policy(to)), Some(&policy(from)));
            let expected = if loosens_to.contains(&to) {
                [effects::SECURITY_CONTROL_OFF].into()
            } else {
                BTreeSet::new()
            };
            assert_eq!(found, expected, "{from:?} to {to:?}");
        }
    }
    let off = policy(NeverAsk);
    let tight = row(
        off.about.clone(), off.at, off.whom.clone(), AlwaysAsk, Author::PolicyHolder(person("owner")),
    );
    let reaches = |change| row_change_reaches(&change, None);
    assert!(reaches(RowChange::Clear(off.id)).is_empty());
    assert_eq!(reaches(RowChange::Put(off)), [effects::SECURITY_CONTROL_OFF].into());
    assert!(reaches(RowChange::Put(tight)).is_empty());
}
