//! Whole amounts in one unit. A charge is rounded up and a balance down; an amount that does not fit is `None`.

/// `a * b / per`, rounded up: what something costs.
pub fn mul_div_up(a: u64, b: u64, per: u64) -> Option<u64> {
    let whole = u128::from(a) * u128::from(b);
    u64::try_from(whole.div_ceil(nonzero(per)?)).ok()
}

/// `a * b / per`, rounded down: what is left.
pub fn mul_div_down(a: u64, b: u64, per: u64) -> Option<u64> {
    let whole = u128::from(a) * u128::from(b);
    u64::try_from(whole / nonzero(per)?).ok()
}

fn nonzero(per: u64) -> Option<u128> {
    (per > 0).then_some(u128::from(per))
}

pub fn sum(amounts: impl IntoIterator<Item = u64>) -> Option<u64> {
    amounts.into_iter().try_fold(0u64, u64::checked_add)
}

/// The cost of `ms` at a price by the hour, billed in steps of `rounding_ms` and for `least_ms` at the least.
pub fn for_time(per_hour: u64, ms: u64, rounding_ms: u64, least_ms: u64) -> Option<u64> {
    const HOUR_MS: u64 = 3_600_000;
    let billed = ms
        .max(least_ms)
        .checked_next_multiple_of(rounding_ms.max(1))?;
    mul_div_up(per_hour, billed, HOUR_MS)
}

/// A decimal text (`"12.345678"`) in units of `10^-places`, for a cost: what is finer is rounded up.
pub fn decimal_up(text: &str, places: u32) -> Option<u64> {
    let (whole, finer) = decimal(text, places)?;
    whole.checked_add(u64::from(finer))
}

/// As [`decimal_up`], for a balance: what is finer is left out.
pub fn decimal_down(text: &str, places: u32) -> Option<u64> {
    decimal(text, places).map(|(whole, _)| whole)
}

/// The whole units of the text, and whether more stands behind them. A sign, an exponent or a space is no amount.
fn decimal(text: &str, places: u32) -> Option<(u64, bool)> {
    let (units, part) = text.split_once('.').unwrap_or((text, "0"));
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if !digits(units) || !digits(part) {
        return None;
    }
    let kept = (places as usize).min(part.len());
    let scale = 10u64.checked_pow(places)?;
    let fraction = match &part[..kept] {
        "" => 0,
        kept_digits => kept_digits
            .parse::<u64>()
            .ok()?
            .checked_mul(10u64.checked_pow(places - kept as u32)?)?,
    };
    let whole = units
        .parse::<u64>()
        .ok()?
        .checked_mul(scale)?
        .checked_add(fraction)?;
    Some((whole, part[kept..].bytes().any(|b| b != b'0')))
}
