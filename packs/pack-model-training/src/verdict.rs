//! The verdict over the runs of two versions, one run a seed, as a goal names it: pure, over the numbers the runs'
//! records hold. A number is judged by the mean of its differences seed by seed, by the worst seed of each version,
//! or by the mean when a paired t-test over the seeds puts it under the goal's bar of significance; a gain counts past
//! the landed margins (`Noise`: twice the standard error of the mean difference; `Thousandths`: so many thousandths).
//! A number nobody can judge (a time on a card another process shared, a seed with no run) is `Unknown`, never better.

use crate::forms::{Better, Found, GoalNumber, Margin, NumberJudged, Statistic, Verdict};

/// One number of a goal over the two versions' values, seed by seed in the goal's order. `unknown`: why the number
/// cannot be judged at all, which is the answer.
pub fn judge_number(
    number: &GoalNumber,
    statistic: Statistic,
    incumbent: Vec<f64>,
    challenger: Vec<f64>,
    unknown: Option<String>,
) -> NumberJudged {
    let judged = |found, gain, margin| NumberJudged {
        of: number.of,
        name: number.name.clone(),
        found,
        incumbent: incumbent.clone(),
        challenger: challenger.clone(),
        gain,
        margin,
    };
    let unknown = unknown.or_else(|| {
        let paired = !incumbent.is_empty() && incumbent.len() == challenger.len();
        let finite = incumbent
            .iter()
            .chain(&challenger)
            .all(|value| value.is_finite());
        (!paired || !finite).then(|| "the two versions have no finite value for every seed".into())
    });
    let unknown = unknown.or_else(|| {
        let alone = matches!(statistic, Statistic::MeanUnderBar { .. }) && incumbent.len() < 2;
        alone.then(|| "a significance is read over two seeds or more".into())
    });
    if let Some(why) = unknown {
        return judged(Found::Unknown { why }, None, None);
    }
    let sign = match number.better {
        Better::Higher => 1.0,
        Better::Lower => -1.0,
    };
    let gains: Vec<f64> = incumbent
        .iter()
        .zip(&challenger)
        .map(|(was, is)| sign * (is - was))
        .collect();
    let margin = match number.margin {
        Margin::Noise => 2.0 * standard_error(&gains),
        Margin::Thousandths(thousandths) => f64::from(thousandths) / 1_000.0,
    };
    let worst = |values: &[f64]| {
        let oriented = values.iter().map(|value| sign * value);
        oriented.fold(f64::INFINITY, f64::min)
    };
    let gain = match statistic {
        Statistic::Mean | Statistic::MeanUnderBar { .. } => mean(&gains),
        Statistic::Worst => worst(&challenger) - worst(&incumbent),
    };
    let found = match statistic {
        Statistic::MeanUnderBar {
            significance_thousandths,
        } => {
            let bar = f64::from(significance_thousandths) / 1_000.0;
            let losses: Vec<f64> = gains.iter().map(|gain| -gain).collect();
            if gain > margin && chance_of(&gains) < bar {
                Found::Better
            } else if -gain > margin && chance_of(&losses) < bar {
                Found::Worse
            } else {
                Found::Even
            }
        }
        Statistic::Mean | Statistic::Worst if gain > margin => Found::Better,
        Statistic::Mean | Statistic::Worst if -gain > margin => Found::Worse,
        Statistic::Mean | Statistic::Worst => Found::Even,
    };
    judged(found, Some(gain), Some(margin))
}

/// The verdict of a goal: unknown when its axis or a floor is; better when the axis is better and no floor is worse.
pub fn verdict(axis: &NumberJudged, floors: &[NumberJudged]) -> Verdict {
    let unknown = |judged: &NumberJudged| matches!(judged.found, Found::Unknown { .. });
    if unknown(axis) || floors.iter().any(unknown) {
        return Verdict::Unknown;
    }
    let worse = floors.iter().any(|floor| floor.found == Found::Worse);
    if axis.found == Found::Better && !worse {
        Verdict::Better
    } else {
        Verdict::NotBetter
    }
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

/// The sample standard deviation (over `n - 1`); zero for one value.
fn deviation(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }
    let mean = mean(values);
    let squares: f64 = values.iter().map(|value| (value - mean).powi(2)).sum();
    (squares / (values.len() - 1) as f64).sqrt()
}

/// The standard error of the mean. One seed has no noise of its own to read: its gain is its own noise, so twice it
/// is never passed.
fn standard_error(gains: &[f64]) -> f64 {
    match gains {
        [one] => one.abs(),
        _ => deviation(gains) / (gains.len() as f64).sqrt(),
    }
}

/// The chance of a mean gain at least this large were the two versions the same: Student's t over the seeds' gains,
/// one-sided.
fn chance_of(gains: &[f64]) -> f64 {
    let (mean, deviation) = (mean(gains), deviation(gains));
    if deviation == 0.0 {
        return if mean > 0.0 { 0.0 } else { 1.0 };
    }
    let n = gains.len() as f64;
    let t = mean / (deviation / n.sqrt());
    let freedom = n - 1.0;
    let tail = 0.5 * incomplete_beta(freedom / 2.0, 0.5, freedom / (freedom + t * t));
    if t > 0.0 { tail } else { 1.0 - tail }
}

/// The regularized incomplete beta function `I_x(a, b)`, by its continued fraction.
fn incomplete_beta(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let logs = ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln();
    let front = logs.exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        front * continued_fraction(a, b, x) / a
    } else {
        1.0 - front * continued_fraction(b, a, 1.0 - x) / b
    }
}

/// A value kept off zero, for the continued fraction's divisions.
fn off_zero(value: f64) -> f64 {
    const TINY: f64 = 1e-300;
    if value.abs() < TINY { TINY } else { value }
}

fn continued_fraction(a: f64, b: f64, x: f64) -> f64 {
    let (sum, up, down) = (a + b, a + 1.0, a - 1.0);
    let mut c = 1.0;
    let mut d = 1.0 / off_zero(1.0 - sum * x / up);
    let mut h = d;
    for m in 1..=300 {
        let m = f64::from(m);
        let twice = 2.0 * m;
        let even = m * (b - m) * x / ((down + twice) * (a + twice));
        d = 1.0 / off_zero(1.0 + even * d);
        c = off_zero(1.0 + even / c);
        h *= d * c;
        let odd = -(a + m) * (sum + m) * x / ((a + twice) * (up + twice));
        d = 1.0 / off_zero(1.0 + odd * d);
        c = off_zero(1.0 + odd / c);
        let step = d * c;
        h *= step;
        if (step - 1.0).abs() < 1e-15 {
            break;
        }
    }
    h
}

/// The logarithm of the gamma function, by Lanczos' sum (g = 7).
fn ln_gamma(x: f64) -> f64 {
    const LANCZOS: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    use std::f64::consts::PI;
    if x < 0.5 {
        return (PI / (PI * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let t = x + 7.5;
    let terms = LANCZOS[1..].iter().enumerate();
    let sum = terms.fold(LANCZOS[0], |sum, (i, g)| sum + g / (x + i as f64 + 1.0));
    0.5 * (2.0 * PI).ln() + (x + 0.5) * t.ln() - t + sum.ln()
}
