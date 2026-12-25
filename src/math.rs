//! The few float functions the model needs, written out so the crate needs neither std nor libm and gives the
//! same numbers on every target. Computed in f64, used in f32.

const LN2_HI: f64 = 0.693_147_180_369_123_8; // ln 2, high bits
const LN2_LO: f64 = 1.908_214_929_270_587_7e-10; // ln 2 - LN2_HI
const LOG2E: f64 = core::f64::consts::LOG2_E;

/// Nearest integer, halves away from zero (enough for range reduction).
fn round_i64(x: f64) -> i64 {
    let t = x as i64; // toward zero
    let f = x - t as f64;
    if f >= 0.5 {
        t + 1
    } else if f <= -0.5 {
        t - 1
    } else {
        t
    }
}

pub fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 709.0 {
        return f64::INFINITY;
    }
    if x < -708.0 {
        return 0.0;
    }
    let n = round_i64(x * LOG2E);
    let r = (x - n as f64 * LN2_HI) - n as f64 * LN2_LO; // |r| <= ln2 / 2
    // Taylor to r^14: error below 1e-17 for |r| <= 0.35
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..=14 {
        term *= r / k as f64;
        sum += term;
    }
    sum * f64::from_bits(((n + 1023) as u64) << 52)
}

pub fn sqrt(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x == f64::INFINITY {
        return x;
    }
    // halve the exponent for a first guess, then Newton (quadratic; 6 steps are plenty from within 2x)
    let mut y = f64::from_bits((x.to_bits() >> 1) + (1023u64 << 51));
    for _ in 0..6 {
        y = 0.5 * (y + x / y);
    }
    y
}

/// erf by its Taylor series; |x| >= 4.5 is +-1 to f32 precision.
pub fn erf(x: f64) -> f64 {
    let a = if x < 0.0 { -x } else { x };
    if a >= 4.5 {
        return if x < 0.0 { -1.0 } else { 1.0 };
    }
    let x2 = a * a;
    let mut term = a; // (-1)^n x^(2n+1) / n!
    let mut sum = a;
    let mut n = 0u32;
    loop {
        n += 1;
        term *= -x2 / n as f64;
        let t = term / (2 * n + 1) as f64;
        sum += t;
        if (if t < 0.0 { -t } else { t }) < 1e-17 * (if sum < 0.0 { -sum } else { sum }) || n > 200 {
            break;
        }
    }
    let v = sum * core::f64::consts::FRAC_2_SQRT_PI;
    let v = if v > 1.0 { 1.0 } else { v };
    if x < 0.0 { -v } else { v }
}

/// Exact GELU: x/2 * (1 + erf(x / sqrt 2)).
pub fn gelu(x: f32) -> f32 {
    let x = x as f64;
    (0.5 * x * (1.0 + erf(x * core::f64::consts::FRAC_1_SQRT_2))) as f32
}

/// Round to 2 decimals, halves to even.
pub fn round2(v: f64) -> f64 {
    let s = v * 100.0;
    if s.is_nan() || !(-9e15..=9e15).contains(&s) {
        return v; // no cents that far
    }
    let t = s as i64;
    let f = s - t as f64;
    let n = if f > 0.5 || (f == 0.5 && t % 2 != 0) {
        t + 1
    } else if f < -0.5 || (f == -0.5 && t % 2 != 0) {
        t - 1
    } else {
        t
    };
    n as f64 / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn against_std() {
        for i in -2000..2000 {
            let x = i as f64 * 0.01;
            assert!((exp(x) - x.exp()).abs() <= 1e-14 * x.exp(), "exp {x}");
            if x.abs() <= 4.0 {
                assert!((erf(x) - series_erf(x)).abs() < 1e-10, "erf {x}");
            } else {
                assert!((erf(x).abs() - 1.0).abs() < 2e-8, "erf {x}");
            }
            let y = (i as f64).abs() * 0.37 + 1e-9;
            assert!((sqrt(y) - y.sqrt()).abs() <= 1e-15 * y.sqrt(), "sqrt {y}");
        }
        assert_eq!(round2(2.675000001), 2.68);
        assert_eq!(round2(85.0), 85.0);
        assert_eq!(round2(0.125), 0.12);
        assert_eq!(round2(1e300), 1e300);
    }

    /// Reference for |x| <= 4: the same series written independently, with a fixed number of terms.
    fn series_erf(x: f64) -> f64 {
        let mut sum = 0.0;
        let mut term = x;
        for n in 0..400 {
            sum += term / (2 * n + 1) as f64;
            term *= -x * x / (n + 1) as f64;
        }
        (sum * 2.0 / core::f64::consts::PI.sqrt()).clamp(-1.0, 1.0)
    }
}
