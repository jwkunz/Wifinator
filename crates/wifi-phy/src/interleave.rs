//! The block interleaver, one block per OFDM symbol (17.3.5.7).

// ANCHOR: permutation
/// For each coded bit `k` of a symbol, its position after interleaving (equations 17-15 to 17-17).
pub fn permutation(n_cbps: usize) -> Vec<usize> {
    let s = (n_cbps / 48 / 2).max(1);
    (0..n_cbps)
        .map(|k| {
            let i = n_cbps / 16 * (k % 16) + k / 16;
            s * (i / s) + (i + n_cbps - 16 * i / n_cbps) % s
        })
        .collect()
}
// ANCHOR_END: permutation

/// Interleaves whole symbols.
///
/// # Panics
///
/// If the input is not a whole number of symbols.
pub fn interleave<T: Copy + Default>(bits: &[T], n_cbps: usize) -> Vec<T> {
    assert!(bits.len().is_multiple_of(n_cbps));
    let map = permutation(n_cbps);
    let mut out = vec![T::default(); bits.len()];
    for (block_in, block_out) in bits.chunks_exact(n_cbps).zip(out.chunks_exact_mut(n_cbps)) {
        for (k, &v) in block_in.iter().enumerate() {
            block_out[map[k]] = v;
        }
    }
    out
}

/// Undoes [`interleave`].
pub fn deinterleave<T: Copy + Default>(values: &[T], n_cbps: usize) -> Vec<T> {
    assert!(values.len().is_multiple_of(n_cbps));
    let map = permutation(n_cbps);
    let mut out = vec![T::default(); values.len()];
    for (block_in, block_out) in values.chunks_exact(n_cbps).zip(out.chunks_exact_mut(n_cbps)) {
        for (k, slot) in block_out.iter_mut().enumerate() {
            *slot = block_in[map[k]];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_a_permutation_with_an_inverse() {
        for n in [48, 96, 192, 288] {
            let mut seen = permutation(n);
            seen.sort_unstable();
            assert_eq!(seen, (0..n).collect::<Vec<_>>(), "{n}");
            let input: Vec<u16> = (0..2 * n as u16).collect();
            assert_eq!(deinterleave(&interleave(&input, n), n), input);
        }
    }
}
