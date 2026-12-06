//! Deterministic randomness and noise for procedural motion and shading. The same
//! inputs always give the same outputs, so animations replay exactly.

/// Mix bits (splitmix64 finaliser).
pub fn hash(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A number in 0..1 determined by the three keys.
pub fn rand01(seed: u64, a: u64, b: u64) -> f64 {
    let h = hash(seed ^ hash(a ^ hash(b.wrapping_add(0x5851_F42D_4C95_7F2D))));
    (h >> 11) as f64 / (1u64 << 53) as f64
}

fn lattice(seed: u64, x: i64, y: i64) -> f64 {
    rand01(seed, x as u64, y as u64)
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Smooth 1D value noise in 0..1, varying about once per unit of `x`.
pub fn noise1(x: f64, seed: u64) -> f64 {
    noise2(x, 0.5, seed)
}

/// Smooth 2D value noise in 0..1, varying about once per unit.
pub fn noise2(x: f64, y: f64, seed: u64) -> f64 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (fade(x - xi), fade(y - yi));
    let (xi, yi) = (xi as i64, yi as i64);
    let a = lattice(seed, xi, yi);
    let b = lattice(seed, xi + 1, yi);
    let c = lattice(seed, xi, yi + 1);
    let d = lattice(seed, xi + 1, yi + 1);
    let top = a + (b - a) * fx;
    let bot = c + (d - c) * fx;
    top + (bot - top) * fy
}

/// Hermite smoothstep of `x` between edges `a` and `b`, 0..1.
pub fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    if a == b {
        return if x < a { 0.0 } else { 1.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_smooth_bounded_and_repeatable() {
        let mut prev = noise2(0.0, 0.0, 7);
        for i in 1..1000 {
            let v = noise2(i as f64 * 0.01, 0.3, 7);
            assert!((0.0..=1.0).contains(&v));
            assert!((v - prev).abs() < 0.05, "jump at {i}");
            prev = v;
        }
        assert_eq!(noise1(3.7, 1), noise1(3.7, 1));
        assert_ne!(rand01(1, 2, 3), rand01(1, 2, 4));
    }
}
