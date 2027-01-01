//! Pure helpers a provider and the scheduler must do alike. Total functions over plain values: no stored form, no
//! clock, no JSON and no rule of the scheduler. What one cannot answer is `None`, and never a guess.

pub mod idem;
pub mod label;
pub mod moment;
pub mod money;
pub mod whole;

#[cfg(test)]
mod tests;
