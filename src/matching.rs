//! When two figures are one exposure, written with different precision.

/// One unit of the last digit written: 0.01 for "0.80", 1e-8 for "8.21e-06", 1 for "20".
pub fn last_place(number: &str) -> f64 {
    let (figure, exponent) = number
        .trim()
        .split_once(['e', 'E'])
        .unwrap_or((number.trim(), "0"));
    let decimals = figure
        .split_once('.')
        .map_or(0, |(_, decimals)| decimals.len());
    10f64.powi(exponent.parse::<i32>().unwrap_or(0).clamp(-400, 400) - decimals.min(400) as i32)
}

/// How far rounding can move a value: half a unit of the last digit, at most 6 %.
fn rounding(step: f64, value: f64) -> f64 {
    (0.5001 * step).min(0.06 * value)
}

/// Whether two values can be one number, written with different precision.
pub fn close(a: f64, step_a: f64, b: f64, step_b: f64) -> bool {
    (a - b).abs() <= rounding(step_a.max(step_b), a.max(b))
}
