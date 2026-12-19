//! The plan declaration pins the guide and the workflow to the bytes that ship.

use core_pack_api::FileDecl;

#[test]
fn plan_declares_the_guide_and_peer_workflow_once_each() {
    let plan = pack_work_planning::declaration();
    core_pack::validate(&plan).unwrap();

    for expected in [
        FileDecl::of("PACK.md", include_bytes!("../PACK.md")),
        FileDecl::of(
            "skills/team-peer/SKILL.md",
            include_bytes!("../skills/team-peer/SKILL.md"),
        ),
    ] {
        let mut matches = plan.files.iter().filter(|file| file.path == expected.path);
        assert_eq!(matches.next(), Some(&expected));
        assert_eq!(matches.next(), None);
    }
}
