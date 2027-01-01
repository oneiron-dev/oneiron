use super::*;

#[test]
fn the_owners_export_of_another_persons_data_is_not_his_own_export() {
    let owner = actor("owner1", PersonKind::Human, roles::OWNER);
    let member = person("member1");
    for secrets in [false, true] {
        let mut a = act(classes::REVERSIBLE_WORK, &[Name::new("export.copies")], Undo::OneWay);
        if secrets {
            a.reaches.insert(effects::SECRETS_OUT_IN_BULK);
        }
        a.owner_own = Some(OwnerOwnAct::OwnExport);
        a.own_data = Some(OwnData { about: member, standing_yes: false });
        let d = decide_for(&a, &owner, &mode_in(Mode::AlwaysAsk), None, 1);
        asked(d, AskTo::OwnData(member), Mode::AlwaysAsk);
    }
}
