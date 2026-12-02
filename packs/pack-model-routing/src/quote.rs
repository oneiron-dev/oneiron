// PORTED FROM crates/oneiron-server/src/models/launch_price.rs @ fc850abbb26
//! The quote of a paid attempt and the cost read back: values in, values out, in `model.unit.micro_usd`.
//!
//! PORT of old `crates/oneiron-server/src/models/launch_price.rs`. Kept: the quote is the largest the request can
//! cost at the offer's frozen prices; cached tokens are counted at their own price; after a paid call the count is
//! the reported usage at those prices, or the quote when none is reported. Replaced: the metering door.

use crate::forms::{Prices, Usage};

/// What a request can use at most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtMost {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub images: u64,
    pub audio_in_secs: u64,
    pub audio_out_secs: u64,
}

/// The most output tokens a request can be charged for: the caller's own `max_output_tokens` when it is at most the
/// model's and the provider's codec carries it to the model, else the model's. (Old `models/output_cap.rs`: a
/// provider's configured ceiling filled the request when the caller named no limit and cut a larger one down; the
/// old `launch_price.rs` quoted a rate for each token and read no output figure.) A figure the wire does not carry
/// bounds nothing, so it must not shrink the hold.
pub fn output_tokens_at_most(asked: Option<u64>, models: u64, carried: bool) -> u64 {
    asked.filter(|asked| carried && *asked <= models).unwrap_or(models)
}

/// The largest a request can cost at these prices, rounded up; it saturates (old `max_rate`, `quote`).
pub fn largest_cost(prices: &Prices, at_most: &AtMost) -> u64 {
    // Every token at the highest of the four token rates: the figure is an upper bound (old `max_rate`).
    let rate = prices.input.max(prices.output).max(prices.cache_read).max(prices.cache_write);
    let tokens = u128::from(at_most.input_tokens) + u128::from(at_most.output_tokens);
    let units = [(at_most.images, prices.image), (at_most.audio_in_secs, prices.audio_in_second), (at_most.audio_out_secs, prices.audio_out_second)];
    let units = units.iter().fold(0_u128, |sum, (n, price)| sum.saturating_add(u128::from(*n) * u128::from(*price)));
    saturate(tokens_cost(tokens.saturating_mul(u128::from(rate))).saturating_add(units))
}

/// The cost of reported usage at these prices, cached tokens at their own price, rounded up.
pub fn cost_of(prices: &Prices, usage: &Usage) -> u64 {
    let input = &usage.input;
    let lines = [
        (crate::cache_usage::uncached_input(usage), prices.input),
        (input.cache_read, prices.cache_read),
        (input.cache_write, prices.cache_write),
        (usage.output.total, prices.output),
    ];
    // Summed exactly and rounded up once, as old `per_unit` kept `ceil(N*U*p/(D*c))`.
    saturate(tokens_cost(lines.iter().fold(0_u128, |sum, (n, price)| sum.saturating_add(u128::from(*n) * u128::from(*price)))))
}

/// What a paid call is counted as: the reported usage at the frozen prices, never more than the quote that was held,
/// or the quote when no usage was reported.
pub fn settled_cost(prices: &Prices, usage: Option<&Usage>, quote: u64) -> u64 {
    // Usage that contradicts itself is not trusted: the call is counted by its quote (old `cache_usage.rs`).
    match usage.map(crate::cache_usage::checked) {
        Some(Ok(usage)) => cost_of(prices, &usage).min(quote),
        _ => quote,
    }
}

/// Micro-USD a million tokens times tokens, as micro-USD rounded up.
fn tokens_cost(per_million_times_tokens: u128) -> u128 {
    per_million_times_tokens.div_ceil(1_000_000)
}

/// A count that does not fit is the largest there is: a quote never wraps to a small one.
fn saturate(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_callers_output_figure_is_taken_only_when_the_codec_carries_it_and_it_is_at_most_the_models() {
        assert_eq!(output_tokens_at_most(Some(100), 1_000, true), 100);
        assert_eq!(output_tokens_at_most(Some(1), 1_000, false), 1_000, "a figure the wire does not carry bounds nothing");
        assert_eq!(output_tokens_at_most(Some(0), 1_000, false), 1_000);
        assert_eq!(output_tokens_at_most(Some(5_000), 1_000, true), 1_000, "a larger figure is cut down to the model's");
        assert_eq!(output_tokens_at_most(None, 1_000, true), 1_000);
    }
    use crate::forms::{InputUsage, OutputUsage};

    fn prices() -> Prices {
        Prices { input: 3_000_000, output: 15_000_000, cache_read: 300_000, cache_write: 3_750_000, image: 40_000, audio_in_second: 100, audio_out_second: 200 }
    }

    #[test]
    fn the_quote_counts_every_token_at_the_highest_token_rate_rounded_up() {
        let at_most = AtMost { input_tokens: 1, output_tokens: 0, ..AtMost::default() };
        // 1 token at 15 USD a million is 15 micro-USD: the output rate, though the token is input.
        assert_eq!(largest_cost(&prices(), &at_most), 15);
        let cheap = Prices { input: 1, ..Prices::default() };
        assert_eq!(largest_cost(&cheap, &AtMost { input_tokens: 1, ..AtMost::default() }), 1, "a part of a micro-USD rounds up");
    }

    #[test]
    fn a_free_model_quotes_zero_fix_9534() {
        // FIX 9534: rates that are all zero cost nothing whatever else the row says.
        let at_most = AtMost { input_tokens: 10_000, output_tokens: 10_000, images: 3, audio_in_secs: 9, audio_out_secs: 9 };
        assert_eq!(largest_cost(&Prices::default(), &at_most), 0);
    }

    #[test]
    fn a_unit_other_than_tokens_is_priced_at_its_own_rate_fix_3041() {
        // FIX 3041: an image or a second of audio is priced by the rate for that unit, never read as tokens.
        let at_most = AtMost { images: 2, audio_in_secs: 10, audio_out_secs: 5, ..AtMost::default() };
        assert_eq!(largest_cost(&prices(), &at_most), 2 * 40_000 + 10 * 100 + 5 * 200);
    }

    #[test]
    fn a_quote_that_does_not_fit_saturates() {
        let dear = Prices { output: u64::MAX, image: u64::MAX, ..Prices::default() };
        assert_eq!(largest_cost(&dear, &AtMost { output_tokens: u64::MAX, images: u64::MAX, ..AtMost::default() }), u64::MAX);
    }

    #[test]
    fn reported_usage_is_counted_line_by_line_and_cached_tokens_once() {
        let usage = Usage { input: InputUsage { total: 1_000_000, cache_read: 400_000, cache_write: 100_000 }, output: OutputUsage { total: 100_000, text: 100_000, reasoning: 0 } };
        let want = 500_000 * 3 + 400_000 * 3 / 10 + 100_000 * 375 / 100 + 100_000 * 15;
        assert_eq!(cost_of(&prices(), &usage), want);
    }

    #[test]
    fn the_settled_cost_is_the_usage_at_most_the_quote_or_the_quote() {
        let usage = Usage { input: InputUsage { total: 10, ..InputUsage::default() }, ..Usage::default() };
        assert_eq!(settled_cost(&prices(), Some(&usage), 1_000), 30, "reported usage at the frozen prices");
        assert_eq!(settled_cost(&prices(), Some(&Usage { output: OutputUsage { total: 1_000_000, ..OutputUsage::default() }, ..Usage::default() }), 7), 7, "never more than the quote");
        assert_eq!(settled_cost(&prices(), None, 7), 7, "no usage: the quote");
        let contradicts = Usage { input: InputUsage { total: 1, cache_read: 2, cache_write: 0 }, ..Usage::default() };
        assert_eq!(settled_cost(&prices(), Some(&contradicts), 7), 7, "usage that contradicts itself: the quote");
    }
}
