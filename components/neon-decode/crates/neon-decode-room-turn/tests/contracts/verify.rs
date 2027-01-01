// SPDX-License-Identifier: Apache-2.0
use neon_decode_room_turn::verify::{greedy, verify_row, verify_window, DraftKind, Prng};

#[test]
fn draft_names_and_seeded_stream() {
    let names = [
        "plain",
        "mtp",
        "dflash2",
        "dspark",
        "solospec",
        "ngram_copy",
    ];
    assert_eq!(DraftKind::ALL.map(DraftKind::name), names);
    assert_eq!(names.map(DraftKind::parse), DraftKind::ALL.map(Some));
    for bad in ["solo_spec", "NgramCopy", ""] {
        assert_eq!(DraftKind::parse(bad), None);
    }

    let mut rng = Prng::new(42);
    let seq = std::array::from_fn::<_, 64, _>(|_| rng.next_u64());
    assert!(seq.iter().any(|&v| v != 0));
    rng.reseed(42);
    assert_eq!(rng, Prng::new(42));
    assert_eq!(seq, std::array::from_fn(|_| rng.next_u64()));
    let mut other = Prng::new(43);
    assert_ne!(
        seq[..8],
        std::array::from_fn::<_, 8, _>(|_| other.next_u64())
    );
    let mut zero = Prng::new(0);
    assert!((0..10_000).all(|_| (0.0..1.0).contains(&zero.next_f64())));
}

#[test]
fn greedy_uses_lowest_maximum_without_weights_or_draws() {
    let mut rng = Prng::new(9);
    for (row, id) in [
        (&[-1., 5., 5., 5.][..], 1),
        (&[-0., 0.], 0),
        (&[0., -0.], 0),
        (&[2., 2., 2.], 0),
        (&[5., 4.99999], 0),
        (&[4.99999, 5.], 1),
        (&[3., 2., 1.], 0),
        (&[1., 2., 3.], 2),
        (&[-7.], 0),
        (&[0., 3., 1.], 1),
    ] {
        assert_eq!(greedy(row), Ok(id));
        for proposal in (0..row.len() as u32).map(Some).chain([None]) {
            for (temp, q) in [(0., None), (-0., Some(&[f32::NAN][..]))] {
                let got = verify_row(row, proposal, q, temp, &mut rng).unwrap();
                assert_eq!((got.id, got.accepted), (id, proposal == Some(id)));
            }
        }
    }
    assert_eq!(rng, Prng::new(9));
}

#[test]
fn invalid_rows_never_advance_the_stream() {
    let mut rng = Prng::new(1);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for logits in [&[bad][..], &[1., bad], &[bad, 1.], &[0., bad, 0.]] {
            assert_eq!(greedy(logits), Err("invalid logit"));
            for temp in [0., 1.] {
                let got = verify_row(logits, None, None, temp, &mut rng);
                assert_eq!(got, Err("invalid logit"));
            }
        }
    }
    assert_eq!(greedy(&[]), Err("empty logits"));
    assert_eq!(
        verify_row(&[], None, None, 1., &mut rng),
        Err("empty logits")
    );
    let mut check =
        |id, q: Option<&[f32]>, t| verify_row(&[0., 0.], id, q, t, &mut rng).unwrap_err();
    for t in [-1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(check(None, None, t), "invalid temperature");
    }
    for t in [0., 1.] {
        assert_eq!(
            check(Some(2), Some(&[0.5, 0.5]), t),
            "proposal id out of range"
        );
    }
    assert_eq!(
        check(Some(0), None, 1.),
        "proposal without draft distribution"
    );
    for (q, why) in [
        (&[1.][..], "draft distribution length mismatch"),
        (&[1., -0.5], "invalid draft probability"),
        (&[1., f32::NAN], "invalid draft probability"),
        (&[0., 0.], "draft distribution has no mass"),
    ] {
        assert_eq!(check(Some(0), Some(q), 1.), why);
    }
    for (id, q) in [(0, [0., 1.]), (1, [1., 0.])] {
        assert_eq!(
            check(Some(id), Some(&q), 1.),
            "proposal outside draft support"
        );
    }
    assert_eq!(rng, Prng::new(1));
}

#[test]
fn proposal_acceptance_and_residual_draws() {
    let (mut rng, mut expected) = (Prng::new(3), Prng::new(3));
    let uniform = &[0.5, 0.5][..];
    for _ in 0..200 {
        let pick = verify_row(&[0., -1000.], Some(1), Some(uniform), 1., &mut rng).unwrap();
        assert_eq!((pick.id, pick.accepted), (0, false));
        expected.next_u64();
        assert_eq!(rng, expected);
    }
    let (mut rng, mut expected) = (Prng::new(4), Prng::new(4));
    for q in [uniform, &[2., 2.], &[1., 3.]] {
        for id in 0..=1 {
            if q[id] <= q[1 - id] {
                let pick = verify_row(&[0., 0.], Some(id as u32), Some(q), 1., &mut rng).unwrap();
                assert_eq!((pick.id, pick.accepted), (id as u32, true));
                assert_eq!(rng, expected);
            }
        }
    }
    for q in [None, Some(&[f32::NAN][..])] {
        let pick = verify_row(&[0., 0.], None, q, 1., &mut rng).unwrap();
        assert_eq!(pick.id, u32::from(expected.next_f64() >= 0.5));
        assert!(!pick.accepted);
        assert_eq!(rng, expected);
    }
    let mut accepts = 0;
    for seed in 0..1000 {
        let (mut rng, mut expected) = (Prng::new(seed), Prng::new(seed));
        let pick = verify_row(&[0., 0.], Some(0), Some(&[0.9, 0.1]), 1., &mut rng).unwrap();
        let accepted = expected.next_f64() < 5. / 9.;
        accepts += usize::from(accepted);
        if !accepted {
            expected.next_u64();
        }
        assert_eq!((pick.id, pick.accepted), (u32::from(!accepted), accepted));
        assert_eq!(rng, expected);
    }
    assert!((1..1000).contains(&accepts));
}

#[test]
fn sampled_distributions_respect_temperature_and_residual_support() {
    for (seed, temp, prob) in [(21, 1., 0.8808), (22, 2., 0.7311)] {
        let mut rng = Prng::new(seed);
        let hits = (0..40_000)
            .filter(|_| {
                let id = verify_row(&[0., 2.], None, None, temp, &mut rng)
                    .unwrap()
                    .id;
                assert!(id < 2);
                id == 1
            })
            .count();
        assert!((hits as f64 / 40_000. - prob).abs() <= 0.012);
    }

    let mut rng = Prng::new(8);
    let logits = [0.5, 0.4, 0.1].map(f32::ln);
    let q = [0.2, 0.2, 0.6];
    let mut counts = [0usize; 3];
    for _ in 0..60_000 {
        let got = verify_row(&logits, Some(2), Some(&q), 1., &mut rng).unwrap();
        assert_eq!(got.accepted, got.id == 2);
        counts[got.id as usize] += 1;
    }
    // Proposal 2 is accepted with probability 1/6, else sample [0.6, 0.4, 0].
    for (count, prob) in counts.into_iter().zip([0.5, 1. / 3., 1. / 6.]) {
        assert!((count as f64 / 60_000. - prob).abs() <= 0.01, "{counts:?}");
    }

    let (mut rng, mut proposals) = (Prng::new(12345), Prng::new(67890));
    let logits = [0.5, 0.3, 0.2].map(f32::ln);
    let q = [0.25, 0.25, 0.5];
    let mut counts = [0usize; 3];
    let mut accepts = 0;
    for _ in 0..120_000 {
        let id = ((proposals.next_f64() * 4.) as u32).min(2);
        let got = verify_row(&logits, Some(id), Some(&q), 1., &mut rng).unwrap();
        assert_eq!(got.accepted, got.id == id);
        counts[got.id as usize] += 1;
        accepts += usize::from(got.accepted);
    }
    // Sampling proposals from q recovers p, with total acceptance sum(min(p,q)).
    assert!((accepts as f64 / 120_000. - 0.7).abs() <= 0.008);
    for (count, prob) in counts.into_iter().zip([0.5, 0.3, 0.2]) {
        assert!(
            (count as f64 / 120_000. - prob).abs() <= 0.008,
            "{counts:?}"
        );
    }
}

#[test]
fn every_greedy_window_cut_yields_the_plain_argmax_prefix() {
    let mut prng = Prng::new(2024);
    for trial in 0..200 {
        let rows: Vec<[f32; 37]> = (0..12)
            .map(|_| std::array::from_fn(|_| (prng.next_u64() % 41) as f32 - 20.))
            .collect();
        let rows: Vec<_> = rows.iter().map(|row| row.as_slice()).collect();
        let ids: Vec<_> = rows
            .iter()
            .map(|row| {
                row.iter()
                    .position(|&v| row.iter().all(|&x| x <= v))
                    .unwrap() as u32
            })
            .collect();
        let kind = DraftKind::ALL[trial % 6];
        let mut rng = Prng::new(trial as u64);
        let first = (prng.next_u64() % 11) as usize;
        for cut in (first..=11).chain(0..first) {
            let mut draft = ids[..11].iter().copied().map(Some).collect::<Vec<_>>();
            if cut < 11 {
                draft[cut] = Some((ids[cut] + 1) % 37);
            }
            let out = verify_window(&rows, &draft, &[], 0., &mut rng, kind).unwrap();
            assert_eq!(out.kind, kind);
            assert_eq!(out.tokens, ids[..=cut]);
            assert_eq!((out.accepted, out.stopped_early), (cut, cut < 11));
        }
        assert_eq!(rng, Prng::new(trial as u64));
    }
}

#[test]
fn window_shape_correction_and_bonus_draws() {
    let mut rng = Prng::new(31);
    let rows: &[&[f32]] = &[&[0., 3., 1.], &[0., 1., 3.], &[2., 0., 1.]];
    let draft = [Some(1), Some(2)];
    for kind in DraftKind::ALL {
        let mut verify = |rows: &[&[f32]], ids: &[Option<u32>]| {
            verify_window(rows, ids, &[], 0., &mut rng, kind)
        };
        for (range, n) in [(0..3, 2), (0..2, 2), (1..2, 0), (0..0, 0)] {
            let out = verify(&rows[range.clone()], &draft[..n]).unwrap();
            assert_eq!(out.tokens, [1, 2, 0][range]);
            assert_eq!(
                (out.kind, out.accepted, out.stopped_early),
                (kind, n, false)
            );
        }
        let out = verify(rows, &[Some(1), Some(1), Some(2)]).unwrap();
        assert_eq!(out.tokens, [1, 2]);
        assert_eq!((out.accepted, out.stopped_early), (1, true));
        assert_eq!(verify(rows, &draft[..1]), Err("window length mismatch"));
        assert_eq!(verify(&rows[..1], &draft), Err("window length mismatch"));
        assert_eq!(verify(&[&[0., f32::NAN]], &[None]), Err("invalid logit"));
    }
    let mut expected = Prng::new(31);
    assert_eq!(rng, expected);
    let q = Some(&[0.5, 0.5][..]);
    let forced: &[&[f32]] = &[&[0., -1000.], &[5., 0.]];
    let draft = [Some(1), Some(0)];
    let mut run = |temp, qs: &[Option<&[f32]>]| {
        verify_window(forced, &draft, qs, temp, &mut rng, DraftKind::DFlash2)
    };
    assert_eq!(run(1., &[]), Err("draft distribution count mismatch"));
    for out in [run(0., &[]), run(1., &[q, q])] {
        let out = out.unwrap();
        assert_eq!(out.tokens, [0]);
        assert_eq!((out.accepted, out.stopped_early), (0, true));
    }
    expected.next_u64();
    assert_eq!(rng, expected);
    let mut bonus = |temp| {
        verify_window(
            &[&[0., 0.][..]; 2],
            &[Some(0)],
            &[q],
            temp,
            &mut rng,
            DraftKind::NgramCopy,
        )
    };
    assert_eq!(bonus(-1.), Err("invalid temperature"));
    let out = bonus(1.).unwrap();
    assert_eq!(out.tokens, [0, u32::from(expected.next_f64() >= 0.5)]);
    assert_eq!((out.accepted, out.stopped_early), (1, false));
    assert_eq!(rng, expected);
}
