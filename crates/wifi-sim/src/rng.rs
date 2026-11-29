//! A small seeded pseudorandom generator (SplitMix64). Not for anything secret.

use wifi_phy::Cf32;

#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in `0.0..1.0`.
    pub fn uniform(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn bytes(&mut self, count: usize) -> Vec<u8> {
        (0..count).map(|_| (self.next_u64() >> 56) as u8).collect()
    }

    /// Circular complex Gaussian noise of mean power `variance` (Box-Muller).
    pub fn complex_gaussian(&mut self, variance: f32) -> Cf32 {
        let u = 1.0 - self.uniform();
        let radius = (-variance * u.ln()).sqrt();
        Cf32::cis(std::f32::consts::TAU * self.uniform()).scale(radius)
    }
}
