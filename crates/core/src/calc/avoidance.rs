//! Chances to avoid a hit taken, and how luck changes them.

// Behaviour reference: Modules/CalcDefence.lua calcs.defence § Block (lines 1079-1097) @ 868135ae

/// `chance` in percent rolled with luck `luck`: each lucky roll (`luck` above 0) keeps the better
/// of two rolls, `1 − (1 − p)²`; each unlucky roll (below 0) the worse, `p²`.
#[must_use]
pub fn with_luck(chance: f64, luck: i32) -> f64 {
    let mut chance = chance;
    for _ in 0..luck.unsigned_abs() {
        chance = if luck > 0 {
            let missed = 1.0 - chance / 100.0;
            (1.0 - missed * missed) * 100.0
        } else {
            chance / 100.0 * chance
        };
    }
    chance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_luck_rolls_once_per_lucky_or_unlucky_step() {
        let cases: [(i32, f64); 5] = [(0, 50.0), (1, 75.0), (2, 93.75), (-1, 25.0), (-2, 6.25)];
        for (luck, want) in cases {
            assert_eq!(with_luck(50.0, luck).to_bits(), want.to_bits(), "{luck}");
        }
    }
}
