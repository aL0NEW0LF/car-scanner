use std::hash::{BuildHasher, RandomState};

/// Random numbers for the simulation (xorshift64*). The same seed gives the same ones.
///
/// Values and delays come from two sources, so that a change to one doesn't move the other.
#[derive(Debug)]
pub(super) struct Random {
    values: u64,
    delays: u64,
}

impl Random {
    pub fn new(seed: u64) -> Self {
        Self {
            // Any state but 0 will do.
            values: seed | 1 << 63,
            delays: !seed | 1 << 63,
        }
    }

    /// Different each time.
    pub fn from_entropy() -> Self {
        Self::new(RandomState::new().hash_one(0))
    }

    /// 0 up to, not including, 1.
    pub fn fraction(&mut self) -> f64 {
        // 32 of its bits, which an f64 holds exactly.
        let number = u32::try_from(next(&mut self.values) >> 32).expect("32 bits");
        f64::from(number) / (f64::from(u32::MAX) + 1.0)
    }

    /// Up to `amplitude` more or less than 0.
    pub fn noise(&mut self, amplitude: f64) -> f64 {
        (self.fraction() * 2.0 - 1.0) * amplitude
    }

    /// A delay in milliseconds, from `min` up to, not including, `max`.
    pub fn delay(&mut self, min: u64, max: u64) -> u64 {
        min + (next(&mut self.delays) >> 32) % (max - min)
    }
}

fn next(state: &mut u64) -> u64 {
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    state.wrapping_mul(0x2545_F491_4F6C_DD1D)
}
