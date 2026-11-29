//! Gray-coded constellations (17.3.5.8, tables 17-11 to 17-15) and their soft decisions.

use crate::complex::Cf32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modulation {
    Bpsk,
    Qpsk,
    Qam16,
    Qam64,
}

impl Modulation {
    /// Bits per constellation point.
    pub fn bits(self) -> usize {
        match self {
            Modulation::Bpsk => 1,
            Modulation::Qpsk => 2,
            Modulation::Qam16 => 4,
            Modulation::Qam64 => 6,
        }
    }

    /// The normalisation factor K_MOD, which gives every constellation unit average power.
    pub fn scale(self) -> f32 {
        match self {
            Modulation::Bpsk => 1.0,
            Modulation::Qpsk => std::f32::consts::FRAC_1_SQRT_2,
            Modulation::Qam16 => (1.0f32 / 10.0).sqrt(),
            Modulation::Qam64 => (1.0f32 / 42.0).sqrt(),
        }
    }

    /// Bits per axis, and the levels in the order of the bits read as a number with B0 most significant.
    fn axis(self) -> (usize, &'static [f32]) {
        match self {
            Modulation::Bpsk | Modulation::Qpsk => (1, &[-1.0, 1.0]),
            Modulation::Qam16 => (2, &[-3.0, -1.0, 3.0, 1.0]),
            Modulation::Qam64 => (3, &[-7.0, -5.0, -1.0, -3.0, 7.0, 5.0, 1.0, 3.0]),
        }
    }

    /// The point for `bits` (B0 first), already multiplied by K_MOD.
    pub fn map(self, bits: &[u8]) -> Cf32 {
        debug_assert_eq!(bits.len(), self.bits());
        let (n, levels) = self.axis();
        let level = |b: &[u8]| levels[b.iter().fold(0usize, |acc, &v| (acc << 1) | usize::from(v & 1))];
        let i = level(&bits[..n]);
        let q = if self == Modulation::Bpsk { 0.0 } else { level(&bits[n..]) };
        Cf32::new(i, q).scale(self.scale())
    }

    // ANCHOR: soft_demap
    /// Appends one soft value per bit for an equalised point (positive means one), each multiplied by `weight`.
    ///
    /// These are the usual piecewise-linear approximations for Gray mappings, in units of half the point spacing.
    pub fn soft_demap(self, point: Cf32, weight: f32, out: &mut Vec<f32>) {
        let (n, _) = self.axis();
        let unit = 1.0 / self.scale();
        let mut axis = |v: f32| {
            let v = v * unit;
            // In these unnormalised units the likelihood ratio grows with K_MOD squared, so that values from
            // different constellations and subcarriers compare correctly.
            let w = weight * self.scale() * self.scale();
            out.push(v * w);
            if n == 2 {
                out.push((2.0 - v.abs()) * w);
            } else if n == 3 {
                out.push((4.0 - v.abs()) * w);
                out.push((2.0 - (v.abs() - 4.0).abs()) * w);
            }
        };
        axis(point.re);
        if self != Modulation::Bpsk {
            axis(point.im);
        }
    }
    // ANCHOR_END: soft_demap
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Modulation; 4] = [Modulation::Bpsk, Modulation::Qpsk, Modulation::Qam16, Modulation::Qam64];

    fn bits_of(value: usize, n: usize) -> Vec<u8> {
        (0..n).map(|i| ((value >> (n - 1 - i)) & 1) as u8).collect()
    }

    #[test]
    fn unit_average_power() {
        for m in ALL {
            let n = 1 << m.bits();
            let power: f32 = (0..n).map(|v| m.map(&bits_of(v, m.bits())).norm_sqr()).sum::<f32>() / n as f32;
            assert!((power - 1.0).abs() < 1e-5, "{m:?}: {power}");
        }
    }

    #[test]
    fn neighbours_differ_in_one_bit() {
        for m in ALL {
            let n = 1usize << m.bits();
            let points: Vec<Cf32> = (0..n).map(|v| m.map(&bits_of(v, m.bits()))).collect();
            let spacing = 2.0 * m.scale();
            for a in 0..n {
                for b in 0..n {
                    if a != b && (points[a] - points[b]).abs() < spacing * 1.01 {
                        assert_eq!((a ^ b).count_ones(), 1, "{m:?} {a} {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn soft_signs_recover_every_point() {
        for m in ALL {
            for v in 0..1usize << m.bits() {
                let bits = bits_of(v, m.bits());
                let mut soft = Vec::new();
                m.soft_demap(m.map(&bits), 1.0, &mut soft);
                let hard: Vec<u8> = soft.iter().map(|&s| u8::from(s > 0.0)).collect();
                assert_eq!(hard, bits, "{m:?}");
            }
        }
    }
}
