//! Rolling d6 pools the Shadowrun way.

/// A small random generator (SplitMix64), so rolls can be repeated in tests.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Rng {
        Rng(seed)
    }

    /// Seeded from the operating system's randomness.
    pub fn from_entropy() -> Rng {
        use std::hash::{BuildHasher, Hasher};
        Rng(std::collections::hash_map::RandomState::new().build_hasher().finish())
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn d6(&mut self) -> u8 {
        // Reject the few values that would make low numbers more likely.
        loop {
            let v = self.next();
            if v < u64::MAX - u64::MAX % 6 {
                return (v % 6) as u8 + 1;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glitch {
    None,
    Glitch,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roll {
    pub dice: Vec<u8>,
    /// Hits before the limit.
    pub raw_hits: i32,
    pub limit: Option<i32>,
    pub glitch: Glitch,
}

impl Roll {
    pub fn hits(&self) -> i32 {
        self.limit.map_or(self.raw_hits, |l| self.raw_hits.min(l.max(0)))
    }

    /// Reads the result off dice that are already on the table. `pool` is
    /// the number of dice before exploding sixes added more.
    pub fn read(dice: Vec<u8>, pool: usize, limit: Option<i32>) -> Roll {
        let raw_hits = dice.iter().filter(|d| **d >= 5).count() as i32;
        let ones = dice.iter().filter(|d| **d == 1).count();
        let glitch = match (ones * 2 > pool, raw_hits) {
            (false, _) => Glitch::None,
            (true, 0) => Glitch::Critical,
            (true, _) => Glitch::Glitch,
        };
        Roll { dice, raw_hits, limit, glitch }
    }
}

/// Rolls a pool. With Push the Limit, sixes are rolled again and the limit
/// does not apply (add the Edge dice to `pool` first).
pub fn roll(rng: &mut Rng, pool: usize, limit: Option<i32>, push_the_limit: bool) -> Roll {
    let mut dice = Vec::with_capacity(pool);
    let mut left = pool;
    while left > 0 {
        let batch: Vec<u8> = (0..left).map(|_| rng.d6()).collect();
        left = if push_the_limit { batch.iter().filter(|d| **d == 6).count() } else { 0 };
        dice.extend(batch);
    }
    Roll::read(dice, pool, if push_the_limit { None } else { limit })
}

/// Second Chance: rolls the dice that did not hit again. It cannot undo a
/// glitch.
pub fn reroll_failures(rng: &mut Rng, first: &Roll) -> Roll {
    let dice: Vec<u8> = first.dice.iter().map(|d| if *d >= 5 { *d } else { rng.d6() }).collect();
    let pool = dice.len();
    Roll { glitch: first.glitch, ..Roll::read(dice, pool, first.limit) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_limits_and_glitches() {
        let r = Roll::read(vec![5, 6, 5, 1], 4, Some(2));
        assert_eq!((r.raw_hits, r.hits(), r.glitch), (3, 2, Glitch::None));
        // exactly half is not a glitch
        assert_eq!(Roll::read(vec![1, 1, 5, 2], 4, None).glitch, Glitch::None);
        assert_eq!(Roll::read(vec![1, 1, 1, 5], 4, None).glitch, Glitch::Glitch);
        assert_eq!(Roll::read(vec![1, 1, 1, 2], 4, None).glitch, Glitch::Critical);
        assert_eq!(Roll::read(vec![], 0, None).glitch, Glitch::None);
    }

    #[test]
    fn sixes_explode_and_dice_are_fair() {
        let mut rng = Rng::seeded(7);
        let plain = roll(&mut rng, 60_000, None, false);
        assert_eq!(plain.dice.len(), 60_000);
        for face in 1..=6 {
            let n = plain.dice.iter().filter(|d| **d == face).count();
            assert!((9_600..10_400).contains(&n), "{face} came up {n} times");
        }
        let pushed = roll(&mut rng, 600, Some(1), true);
        let sixes = pushed.dice.iter().filter(|d| **d == 6).count();
        assert_eq!(pushed.dice.len(), 600 + sixes);
        assert_eq!(pushed.hits(), pushed.raw_hits);
    }

    #[test]
    fn second_chance_keeps_hits_and_glitches() {
        let first = Roll::read(vec![6, 1, 1, 1], 4, Some(3));
        let again = reroll_failures(&mut Rng::seeded(1), &first);
        assert_eq!((again.dice[0], again.dice.len()), (6, 4));
        assert_eq!((again.glitch, again.limit), (Glitch::Glitch, Some(3)));
    }
}
