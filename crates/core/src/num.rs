//! Shadowrun rounding, the same way Chummer does it.

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

/// Rounds away from zero (2.1 -> 3, -2.1 -> -3).
pub fn round_away(d: Decimal) -> i32 {
    let r = if d.is_sign_negative() { d.floor() } else { d.ceil() };
    r.to_i32().unwrap_or(if d.is_sign_negative() { i32::MIN } else { i32::MAX })
}

/// Integer division that rounds away from zero. `b` must be positive.
pub fn div_away(a: i32, b: i32) -> i32 {
    if a >= 0 {
        (a + b - 1) / b
    } else {
        (a - b + 1) / b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding() {
        assert_eq!(round_away(Decimal::new(21, 1)), 3);
        assert_eq!(round_away(Decimal::new(-21, 1)), -3);
        assert_eq!(round_away(Decimal::from(4)), 4);
        assert_eq!((div_away(7, 2), div_away(-7, 2), div_away(6, 2), div_away(0, 3)), (4, -4, 3, 0));
    }
}
