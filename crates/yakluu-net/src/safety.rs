//! Safety numbers: a short code two people compare to confirm they paired with each other.

use sha2::{Digest, Sha256};

/// Returns four groups of five digits, identical for (a, b) and (b, a).
pub fn safety_number(a: &[u8; 32], b: &[u8; 32]) -> String {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let mut h = Sha256::new();
    h.update(b"yakluu-safety-v1");
    h.update(lo);
    h.update(hi);
    let h = h.finalize();
    (0..4)
        .map(|i| {
            let n = h[i * 5..i * 5 + 5]
                .iter()
                .fold(0u64, |acc, byte| (acc << 8) | u64::from(*byte));
            format!("{:05}", n % 100_000)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symmetric() {
        assert_eq!(
            safety_number(&[1; 32], &[2; 32]),
            safety_number(&[2; 32], &[1; 32])
        );
    }

    #[test]
    fn format() {
        let s = safety_number(&[1; 32], &[2; 32]);
        let groups: Vec<_> = s.split(' ').collect();
        assert_eq!(groups.len(), 4);
        assert!(groups
            .iter()
            .all(|g| g.len() == 5 && g.chars().all(|c| c.is_ascii_digit())));
    }

    #[test]
    fn differs_for_different_pairs() {
        assert_ne!(
            safety_number(&[1; 32], &[2; 32]),
            safety_number(&[1; 32], &[3; 32])
        );
    }
}
