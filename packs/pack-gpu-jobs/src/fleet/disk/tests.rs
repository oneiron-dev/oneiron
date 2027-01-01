use super::*;
use crate::fit::fixtures::id;

#[test]
fn a_launch_carries_the_leased_place_and_its_volume() {
    let listed = [
        Spot::Role(SCRATCH),
        Spot::Role(FAST),
        Spot::Place(id("cold")),
    ];
    let by_place = format!("{BOUND}.{}", id("cold").to_hex());
    let require = [
        "gpu.require.processes",
        "gpu.require.disk",
        "gpu.require.disk.fast",
        by_place.as_str(),
        "gpu.require.diskless",
    ];
    let require = require.map(|bound| Name::parse(bound).unwrap());
    assert_eq!(named(&require), listed);
    assert_eq!(selected(&require), None, "an ask is no selection");
    let lease = Lease {
        key: id("key"),
        machine: id("machine"),
        place: id("scratch"),
        volume: id("v"),
        generation: Generation {
            membership: 1,
            boot: 2,
        },
        bytes: 1,
        scratch: true,
    };
    let bounds = lease.bounds();
    assert_eq!(selected(&bounds), Some((id("scratch"), id("v"))));
    assert_eq!(named(&bounds), [Spot::Place(id("scratch"))]);

    assert_eq!(lane_of(&bounds), None, "a launch that does not say it");
    // Each axis by itself, whole or named.
    for named_axes in 0..8 {
        let axis = |bit: u32, name: &str| match (named_axes >> bit) & 1 {
            0 => Axis::Whole,
            _ => Axis::One(id(name)),
        };
        let place = Place {
            facet: axis(0, "facet"),
            relationship: axis(1, "relationship"),
            project: axis(2, "project"),
            ..Place::whole_world(id("a"))
        };
        let require = [&bounds[..], &lane_bounds(&place)].concat();
        assert_eq!(lane_of(&require), Some(place));
        assert_eq!(selected(&require), selected(&bounds));
        assert_eq!(named(&require), named(&bounds), "no disk is asked for");
    }
}
