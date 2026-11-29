//! A single-precision complex number.

use std::ops::{Add, AddAssign, Div, Mul, MulAssign, Neg, Sub, SubAssign};

/// A complex sample or constellation point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cf32 {
    pub re: f32,
    pub im: f32,
}

impl Cf32 {
    pub const ZERO: Cf32 = Cf32::new(0.0, 0.0);
    pub const ONE: Cf32 = Cf32::new(1.0, 0.0);

    pub const fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }

    /// `e^(j phase)`.
    pub fn cis(phase: f32) -> Self {
        let (sin, cos) = phase.sin_cos();
        Self::new(cos, sin)
    }

    pub fn conj(self) -> Self {
        Self::new(self.re, -self.im)
    }

    pub fn norm_sqr(self) -> f32 {
        self.re * self.re + self.im * self.im
    }

    pub fn abs(self) -> f32 {
        self.norm_sqr().sqrt()
    }

    /// The angle in radians, in `-pi..=pi`.
    pub fn arg(self) -> f32 {
        self.im.atan2(self.re)
    }

    pub fn scale(self, k: f32) -> Self {
        Self::new(self.re * k, self.im * k)
    }
}

impl Add for Cf32 {
    type Output = Cf32;
    fn add(self, o: Cf32) -> Cf32 {
        Cf32::new(self.re + o.re, self.im + o.im)
    }
}

impl Sub for Cf32 {
    type Output = Cf32;
    fn sub(self, o: Cf32) -> Cf32 {
        Cf32::new(self.re - o.re, self.im - o.im)
    }
}

impl Mul for Cf32 {
    type Output = Cf32;
    fn mul(self, o: Cf32) -> Cf32 {
        Cf32::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
}

impl Div for Cf32 {
    type Output = Cf32;
    fn div(self, o: Cf32) -> Cf32 {
        (self * o.conj()).scale(1.0 / o.norm_sqr())
    }
}

impl Neg for Cf32 {
    type Output = Cf32;
    fn neg(self) -> Cf32 {
        Cf32::new(-self.re, -self.im)
    }
}

impl AddAssign for Cf32 {
    fn add_assign(&mut self, o: Cf32) {
        *self = *self + o;
    }
}

impl SubAssign for Cf32 {
    fn sub_assign(&mut self, o: Cf32) {
        *self = *self - o;
    }
}

impl MulAssign for Cf32 {
    fn mul_assign(&mut self, o: Cf32) {
        *self = *self * o;
    }
}
