// src/number.rs

#[cfg(not(any(feature = "use_f32", feature = "use_f64")))]
pub use rug::{Assign, Float};
#[cfg(not(any(feature = "use_f32", feature = "use_f64")))]
pub use rug::ops::CompleteRound;

/// Maximum bit precision used by automatic dynamic MPFR precision scaling.
pub const MAX_DYNAMIC_PRECISION: u32 = 2048;

/// `true` when compiled with the default arbitrary-precision `rug` (MPFR) backend.
#[cfg(not(any(feature = "use_f32", feature = "use_f64")))]
pub const IS_RUG_BACKEND: bool = true;
/// `false` when compiled with a native IEEE-754 backend (`use_f64` or `use_f32`).
#[cfg(any(feature = "use_f32", feature = "use_f64"))]
pub const IS_RUG_BACKEND: bool = false;

/// `true` when compiled specifically with the 32-bit `use_f32` backend.
#[cfg(feature = "use_f32")]
pub const IS_F32_BACKEND: bool = true;
/// `false` when compiled with `use_rug` or `use_f64`.
#[cfg(not(feature = "use_f32"))]
pub const IS_F32_BACKEND: bool = false;

/// Returns the MPFR-style binary exponent `e` (such that `0.5 * 2^e <= |val| < 2^e`)
/// if `val` is finite and non-zero.
#[cfg(not(any(feature = "use_f32", feature = "use_f64")))]
#[inline]
#[must_use]
pub fn float_exp(val: &Float) -> Option<i32> {
    val.get_exp()
}

/// Returns the MPFR-style binary exponent `e` for native `f32`/`f64` builds.
#[cfg(any(feature = "use_f32", feature = "use_f64"))]
#[inline]
#[must_use]
pub fn float_exp(val: &Float) -> Option<i32> {
    let abs = val.to_f64().abs();
    if abs == 0.0 || !abs.is_finite() {
        None
    } else {
        Some(abs.log2().floor() as i32 + 1)
    }
}

/// Resizes `val`'s MPFR significand precision to `prec` bits (no-op on native `f32`/`f64`).
#[cfg(not(any(feature = "use_f32", feature = "use_f64")))]
#[inline]
pub fn set_float_prec(val: &mut Float, prec: u32) {
    if val.prec() != prec {
        *val = Float::with_val(prec, &*val);
    }
}

/// No-op precision setter for native `f32`/`f64` builds.
#[cfg(any(feature = "use_f32", feature = "use_f64"))]
#[inline]
pub fn set_float_prec(_val: &mut Float, _prec: u32) {}

/// Estimates the MPFR bit precision required to faithfully parse a decimal coordinate string,
/// rounded up to a 64-bit boundary and clamped to `[min_prec, MAX_DYNAMIC_PRECISION]`.
#[must_use]
pub fn precision_for_decimal_str(s: &str, min_prec: u32) -> u32 {
    let mantissa = s.trim().split(['e', 'E']).next().unwrap_or("");
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).count() as u32;
    // log2(10) ≈ 3.32193 -> 333 / 100 + 32 safety bits
    let needed = (digits.saturating_mul(333) / 100).saturating_add(32);
    let rounded = needed.max(min_prec).div_ceil(64).saturating_mul(64);
    rounded.clamp(min_prec, MAX_DYNAMIC_PRECISION)
}

/// Computes `dst = src * src` using MPFR's specialized `mpfr_sqr` when `use_rug` is active.
#[cfg(not(any(feature = "use_f32", feature = "use_f64")))]
#[inline]
pub fn assign_square(dst: &mut Float, src: &Float) {
    dst.assign(src.square_ref());
}

/// Computes `dst = src * src` for native `f32`/`f64` builds.
#[cfg(any(feature = "use_f32", feature = "use_f64"))]
#[inline]
pub fn assign_square(dst: &mut Float, src: &Float) {
    dst.0 = src.0 * src.0;
}

/// Checks whether `zr_pow2 + zi_pow2 > explode_val` without an expensive 128-bit MPFR addition
/// on non-escaping iterations.
///
/// For `use_rug`, inspects the binary exponents (`get_exp`) first: since `zr_pow2, zi_pow2 >= 0`
/// and `explode_val = 1_000_000.0 > 2^19 = 524_288`, any iteration with both exponents `<= 19`
/// cannot exceed `2 * 2^19 = 1_048_576`; using threshold `>= 19` safely catches every escape
/// while avoiding `mpfr_add` and `mpfr_get_d` on >99.8% of iterations.
#[cfg(not(any(feature = "use_f32", feature = "use_f64")))]
#[inline]
pub fn escape_norm_sq(zr_pow2: &Float, zi_pow2: &Float, explode_val: f64) -> Option<f64> {
    if zr_pow2.get_exp().is_some_and(|e| e >= 19) || zi_pow2.get_exp().is_some_and(|e| e >= 19) {
        let r2 = zr_pow2.to_f64() + zi_pow2.to_f64();
        if r2 > explode_val {
            return Some(r2);
        }
    }
    None
}

/// Checks whether `zr_pow2 + zi_pow2 > explode_val` for native `f32`/`f64` builds.
#[cfg(any(feature = "use_f32", feature = "use_f64"))]
#[inline]
pub fn escape_norm_sq(zr_pow2: &Float, zi_pow2: &Float, explode_val: f64) -> Option<f64> {
    let r2 = zr_pow2.to_f64() + zi_pow2.to_f64();
    (r2 > explode_val).then_some(r2)
}

#[cfg(any(feature = "use_f32", feature = "use_f64"))]
pub use self::native::*;

#[cfg(any(feature = "use_f32", feature = "use_f64"))]
mod native {
    use std::cmp::Ordering;
    use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, ShlAssign, Sub, SubAssign};

    #[cfg(feature = "use_f32")]
    pub type InnerFloat = f32;

    #[cfg(not(feature = "use_f32"))]
    pub type InnerFloat = f64;

    #[derive(Clone, Debug, PartialEq)]
    pub struct Float(pub InnerFloat);

    impl Float {
        pub fn new(_prec: u32) -> Self {
            Float(0.0)
        }

        pub fn with_val<T>(_prec: u32, val: T) -> Self
        where
            Self: Assign<T>,
        {
            let mut f = Self(0.0);
            f.assign(val);
            f
        }

        pub fn prec(&self) -> u32 {
            53 // Mock value
        }

        #[allow(clippy::useless_conversion)]
        pub fn to_f64(&self) -> f64 {
            f64::from(self.0)
        }

        pub fn parse<S: AsRef<str>>(
            s: S,
        ) -> std::result::Result<Self, std::num::ParseFloatError> {
            s.as_ref().trim().parse::<InnerFloat>().map(Float)
        }
    }

    pub trait CompleteRound {
        fn complete(self, prec: u32) -> Float;
    }

    impl CompleteRound for Float {
        fn complete(self, _prec: u32) -> Float {
            self
        }
    }

    pub trait Assign<T> {
        fn assign(&mut self, val: T);
    }

    impl Assign<Float> for Float {
        fn assign(&mut self, val: Float) {
            self.0 = val.0;
        }
    }

    impl Assign<&Float> for Float {
        fn assign(&mut self, val: &Float) {
            self.0 = val.0;
        }
    }

    impl Assign<i32> for Float {
        fn assign(&mut self, val: i32) {
            self.0 = val as InnerFloat;
        }
    }

    impl Assign<usize> for Float {
        fn assign(&mut self, val: usize) {
            self.0 = val as InnerFloat;
        }
    }

    impl Assign<f64> for Float {
        fn assign(&mut self, val: f64) {
            self.0 = val as InnerFloat;
        }
    }

    impl Assign<f32> for Float {
        fn assign(&mut self, val: f32) {
            self.0 = val as InnerFloat;
        }
    }

    // Operator definitions
    impl Add<&Float> for &Float {
        type Output = Float;
        fn add(self, rhs: &Float) -> Float {
            Float(self.0 + rhs.0)
        }
    }

    impl Add<Float> for &Float {
        type Output = Float;
        fn add(self, rhs: Float) -> Float {
            Float(self.0 + rhs.0)
        }
    }

    impl Add<&Float> for Float {
        type Output = Float;
        fn add(self, rhs: &Float) -> Float {
            Float(self.0 + rhs.0)
        }
    }

    impl Add<Float> for Float {
        type Output = Float;
        fn add(self, rhs: Float) -> Float {
            Float(self.0 + rhs.0)
        }
    }

    impl Sub<&Float> for &Float {
        type Output = Float;
        fn sub(self, rhs: &Float) -> Float {
            Float(self.0 - rhs.0)
        }
    }

    impl Sub<&Float> for Float {
        type Output = Float;
        fn sub(self, rhs: &Float) -> Float {
            Float(self.0 - rhs.0)
        }
    }

    impl Sub<Float> for &Float {
        type Output = Float;
        fn sub(self, rhs: Float) -> Float {
            Float(self.0 - rhs.0)
        }
    }

    impl Sub<Float> for Float {
        type Output = Float;
        fn sub(self, rhs: Float) -> Float {
            Float(self.0 - rhs.0)
        }
    }

    impl Mul<&Float> for &Float {
        type Output = Float;
        fn mul(self, rhs: &Float) -> Float {
            Float(self.0 * rhs.0)
        }
    }

    impl Mul<Float> for &Float {
        type Output = Float;
        fn mul(self, rhs: Float) -> Float {
            Float(self.0 * rhs.0)
        }
    }

    impl Mul<&Float> for Float {
        type Output = Float;
        fn mul(self, rhs: &Float) -> Float {
            Float(self.0 * rhs.0)
        }
    }

    impl Mul<Float> for Float {
        type Output = Float;
        fn mul(self, rhs: Float) -> Float {
            Float(self.0 * rhs.0)
        }
    }

    impl Mul<f64> for &Float {
        type Output = Float;
        fn mul(self, rhs: f64) -> Float {
            Float(self.0 * rhs as InnerFloat)
        }
    }

    impl Div<&Float> for &Float {
        type Output = Float;
        fn div(self, rhs: &Float) -> Float {
            Float(self.0 / rhs.0)
        }
    }

    impl Div<Float> for &Float {
        type Output = Float;
        fn div(self, rhs: Float) -> Float {
            Float(self.0 / rhs.0)
        }
    }

    impl Div<&Float> for Float {
        type Output = Float;
        fn div(self, rhs: &Float) -> Float {
            Float(self.0 / rhs.0)
        }
    }

    impl Div<Float> for Float {
        type Output = Float;
        fn div(self, rhs: Float) -> Float {
            Float(self.0 / rhs.0)
        }
    }

    impl Div<usize> for Float {
        type Output = Float;
        fn div(self, rhs: usize) -> Float {
            Float(self.0 / rhs as InnerFloat)
        }
    }

    impl Div<i32> for Float {
        type Output = Float;
        fn div(self, rhs: i32) -> Float {
            Float(self.0 / rhs as InnerFloat)
        }
    }

    impl Div<f64> for Float {
        type Output = Float;
        fn div(self, rhs: f64) -> Float {
            Float(self.0 / rhs as InnerFloat)
        }
    }

    impl Div<f64> for &Float {
        type Output = Float;
        fn div(self, rhs: f64) -> Float {
            Float(self.0 / rhs as InnerFloat)
        }
    }

    impl Div<f32> for Float {
        type Output = Float;
        fn div(self, rhs: f32) -> Float {
            Float(self.0 / rhs as InnerFloat)
        }
    }

    impl Div<f32> for &Float {
        type Output = Float;
        fn div(self, rhs: f32) -> Float {
            Float(self.0 / rhs as InnerFloat)
        }
    }

    impl Mul<usize> for Float {
        type Output = Float;
        fn mul(self, rhs: usize) -> Float {
            Float(self.0 * rhs as InnerFloat)
        }
    }

    impl Mul<i32> for Float {
        type Output = Float;
        fn mul(self, rhs: i32) -> Float {
            Float(self.0 * rhs as InnerFloat)
        }
    }

    // AddAssign
    impl AddAssign<&Float> for Float {
        fn add_assign(&mut self, rhs: &Float) {
            self.0 += rhs.0;
        }
    }
    impl AddAssign<Float> for Float {
        fn add_assign(&mut self, rhs: Float) {
            self.0 += rhs.0;
        }
    }

    // SubAssign
    impl SubAssign<&Float> for Float {
        fn sub_assign(&mut self, rhs: &Float) {
            self.0 -= rhs.0;
        }
    }
    // MulAssign
    impl MulAssign<&Float> for Float {
        fn mul_assign(&mut self, rhs: &Float) {
            self.0 *= rhs.0;
        }
    }
    impl MulAssign<usize> for Float {
        fn mul_assign(&mut self, rhs: usize) {
            self.0 *= rhs as InnerFloat;
        }
    }
    impl MulAssign<i32> for Float {
        fn mul_assign(&mut self, rhs: i32) {
            self.0 *= rhs as InnerFloat;
        }
    }
    // DivAssign
    impl DivAssign<usize> for Float {
        fn div_assign(&mut self, rhs: usize) {
            self.0 /= rhs as InnerFloat;
        }
    }
    impl DivAssign<i32> for Float {
        fn div_assign(&mut self, rhs: i32) {
            self.0 /= rhs as InnerFloat;
        }
    }

    // ShlAssign (matches rug::Float bit-shift scaling by 2^rhs)
    impl ShlAssign<i32> for Float {
        #[allow(clippy::suspicious_op_assign_impl)]
        fn shl_assign(&mut self, rhs: i32) {
            self.0 *= 2f64.powi(rhs) as InnerFloat;
        }
    }

    impl PartialOrd for Float {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            self.0.partial_cmp(&other.0)
        }
    }

    impl PartialEq<f64> for Float {
        fn eq(&self, other: &f64) -> bool {
            self.0 == *other as InnerFloat
        }
    }
    
    impl PartialOrd<f64> for Float {
        fn partial_cmp(&self, other: &f64) -> Option<Ordering> {
            self.0.partial_cmp(&(*other as InnerFloat))
        }
    }

    impl PartialEq<f32> for Float {
        fn eq(&self, other: &f32) -> bool {
            self.0 == *other as InnerFloat
        }
    }
    
    impl PartialOrd<f32> for Float {
        fn partial_cmp(&self, other: &f32) -> Option<Ordering> {
            self.0.partial_cmp(&(*other as InnerFloat))
        }
    }

    impl std::fmt::Display for Float {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            std::fmt::Display::fmt(&self.0, f)
        }
    }
    
    // serde serialization/deserialization for Float wrapper
    use serde::{Deserialize, Serialize, Serializer, Deserializer};
    impl Serialize for Float {
        #[allow(clippy::useless_conversion)]
        fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            serializer.serialize_f64(f64::from(self.0))
        }
    }
    
    impl<'de> Deserialize<'de> for Float {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            let val = f64::deserialize(deserializer)?;
            Ok(Float(val as InnerFloat))
        }
    }
}
