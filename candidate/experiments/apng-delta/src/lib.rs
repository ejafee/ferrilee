//! Exact APNG frame delta, using the existing Filee RGBA canvas representation.
#![deny(unsafe_op_in_unsafe_fn)]

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(C)]
pub struct Delta {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// 1 if at least one RGBA byte differs, 0 otherwise.
    pub changed: u32,
}

const IDENTICAL: Delta = Delta {
    x: 0,
    y: 0,
    width: 1,
    height: 1,
    changed: 0,
};

pub fn changed_region(before: &[u8], after: &[u8], width: u32, height: u32) -> Option<Delta> {
    let stride = frame_stride(width, height, before.len())?;
    if after.len() != before.len() {
        return None;
    }
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: Runtime check above ensures that AVX2 instructions are legal.
        return Some(unsafe { x86::measure(before, after, stride) });
    }
    Some(region(before, after, stride, portable_first, portable_last))
}

fn frame_stride(width: u32, height: u32, actual: usize) -> Option<usize> {
    let stride = (width as usize).checked_mul(4)?;
    let expected = stride.checked_mul(height as usize)?;
    if width == 0 || height == 0 || expected > isize::MAX as usize || expected != actual {
        return None;
    }
    Some(stride)
}

#[inline]
fn region(
    before: &[u8],
    after: &[u8],
    stride: usize,
    first: impl Fn(&[u8], &[u8]) -> Option<usize>,
    last: impl Fn(&[u8], &[u8]) -> Option<usize>,
) -> Delta {
    let Some(first_index) = first(before, after) else {
        return IDENTICAL;
    };
    let last_index = first_index + last(&before[first_index..], &after[first_index..]).unwrap_or(0);
    let top = first_index / stride;
    let bottom = last_index / stride;
    let top_x = first_index % stride / 4;
    let bottom_x = last_index % stride / 4;
    let mut left = top_x.min(bottom_x);
    let mut right = top_x.max(bottom_x);

    let max_x = stride / 4 - 1;
    // The first/last changed bytes establish Y. Each touched row can only grow
    // the rectangle in X. Search outside its known bounds, including the opposite
    // end of the first/last row. Unchanged rows have no effect.
    for y in top..=bottom {
        if left == 0 && right == max_x {
            break;
        }
        let at = y * stride;
        if y != top && left != 0 {
            let end = at + left * 4;
            if let Some(offset) = first(&before[at..end], &after[at..end]) {
                left = offset / 4;
            }
        }
        if y != bottom && right != max_x {
            let start = at + (right + 1) * 4;
            let end = at + stride;
            if let Some(offset) = last(&before[start..end], &after[start..end]) {
                right += 1 + offset / 4;
            }
        }
    }

    Delta {
        x: left as u32,
        y: top as u32,
        width: (right - left + 1) as u32,
        height: (bottom - top + 1) as u32,
        changed: 1,
    }
}

fn portable_first(a: &[u8], b: &[u8]) -> Option<usize> {
    let (ar, tail_a) = a.as_chunks::<8>();
    let (br, tail_b) = b.as_chunks::<8>();
    for (i, (a, b)) in ar.iter().zip(br).enumerate() {
        let difference = u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b);
        if difference != 0 {
            return Some(i * 8 + difference.trailing_zeros() as usize / 8);
        }
    }
    tail_a
        .iter()
        .zip(tail_b)
        .position(|(a, b)| a != b)
        .map(|i| ar.len() * 8 + i)
}

fn portable_last(a: &[u8], b: &[u8]) -> Option<usize> {
    let (tail_a, ar) = a.as_rchunks::<8>();
    let (tail_b, br) = b.as_rchunks::<8>();
    for (i, (a, b)) in ar.iter().zip(br).enumerate().rev() {
        let difference = u64::from_le_bytes(*a) ^ u64::from_le_bytes(*b);
        if difference != 0 {
            return Some(tail_a.len() + i * 8 + 7 - difference.leading_zeros() as usize / 8);
        }
    }
    tail_a.iter().zip(tail_b).rposition(|(a, b)| a != b)
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod x86 {
    use super::{Delta, portable_first, portable_last, region};
    #[cfg(target_arch = "x86")]
    use std::arch::x86 as simd;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64 as simd;

    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn measure(a: &[u8], b: &[u8], stride: usize) -> Delta {
        // Rust generates specialized, inlinable closures in this dispatch.
        region(
            a,
            b,
            stride,
            |a, b| unsafe { first(a, b) },
            |a, b| unsafe { last(a, b) },
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn different(a: &[u8; 32], b: &[u8; 32]) -> u32 {
        // SAFETY: Both arrays name at least 32 bytes, with no alignment assumption.
        let a = unsafe { simd::_mm256_loadu_si256(a.as_ptr().cast()) };
        let b = unsafe { simd::_mm256_loadu_si256(b.as_ptr().cast()) };
        !(simd::_mm256_movemask_epi8(simd::_mm256_cmpeq_epi8(a, b)) as u32)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn first(a: &[u8], b: &[u8]) -> Option<usize> {
        let (ar, tail_a) = a.as_chunks::<32>();
        let (br, tail_b) = b.as_chunks::<32>();
        for (i, (a, b)) in ar.iter().zip(br).enumerate() {
            // SAFETY: Caller has enabled AVX2; the arrays are valid.
            let mask = unsafe { different(a, b) };
            if mask != 0 {
                return Some(i * 32 + mask.trailing_zeros() as usize);
            }
        }
        portable_first(tail_a, tail_b).map(|i| ar.len() * 32 + i)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn last(a: &[u8], b: &[u8]) -> Option<usize> {
        let (tail_a, ar) = a.as_rchunks::<32>();
        let (tail_b, br) = b.as_rchunks::<32>();
        for (i, (a, b)) in ar.iter().zip(br).enumerate().rev() {
            // SAFETY: Caller has enabled AVX2; the arrays are valid.
            let mask = unsafe { different(a, b) };
            if mask != 0 {
                return Some(tail_a.len() + i * 32 + 31 - mask.leading_zeros() as usize);
            }
        }
        portable_last(tail_a, tail_b)
    }
}

/// Fill a caller-owned rectangle and change flag. Returns 0 on success, 1 if
/// arguments are invalid. On error, callers must use the original managed path.
/// Inputs may point to the same RGBA canvas. The function never writes them.
///
/// # Safety
///
/// Each input pointer must be valid for the declared length and not mutate for
/// the call. The output must be valid for one Delta; it must not overlap either
/// input. The caller must have pinned or otherwise kept all storage alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ferrilee_apng_delta_v1(
    before: *const u8,
    after: *const u8,
    len: usize,
    width: u32,
    height: u32,
    output: *mut Delta,
) -> i32 {
    if before.is_null()
        || after.is_null()
        || output.is_null()
        || frame_stride(width, height, len).is_none()
    {
        return 1;
    }
    // SAFETY: Length and shape were checked above. Pointer validity and non-overlap
    // with output are required of the caller.
    let before = unsafe { std::slice::from_raw_parts(before, len) };
    let after = unsafe { std::slice::from_raw_parts(after, len) };
    if let Some(delta) = changed_region(before, after, width, height) {
        // SAFETY: Caller provides storage for one Delta; tolerate unaligned output.
        unsafe { output.write_unaligned(delta) };
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oracle(a: &[u8], b: &[u8], width: u32, height: u32) -> Delta {
        let mut lo_x = width;
        let mut lo_y = height;
        let mut hi_x = 0;
        let mut hi_y = 0;
        for (i, (a, b)) in a
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .enumerate()
        {
            if a == b {
                continue;
            }
            let (x, y) = (i as u32 % width, i as u32 / width);
            lo_x = lo_x.min(x);
            lo_y = lo_y.min(y);
            hi_x = hi_x.max(x);
            hi_y = hi_y.max(y);
        }
        if lo_x == width {
            IDENTICAL
        } else {
            Delta {
                x: lo_x,
                y: lo_y,
                width: hi_x - lo_x + 1,
                height: hi_y - lo_y + 1,
                changed: 1,
            }
        }
    }

    #[test]
    fn seam_and_tail_byte_positions_match_scalar_oracle() {
        for width in [1, 2, 3, 7, 8, 9, 15, 16, 17, 31, 32, 33] {
            for height in [1, 2, 3, 11] {
                let stride = width as usize * 4;
                let base = vec![0; stride * height as usize];
                let mut after = base.clone();
                for i in 0..base.len() {
                    for j in [i, base.len() / 2, base.len() - 1] {
                        after[i] = 31;
                        after[j] ^= 11;
                        let expected = oracle(&base, &after, width, height);
                        assert_eq!(
                            changed_region(&base, &after, width, height),
                            Some(expected),
                            "{width}×{height} bytes {i}/{j}"
                        );
                        assert_eq!(
                            region(&base, &after, stride, portable_first, portable_last),
                            expected
                        );
                        after[j] = 0;
                        after[i] = 0;
                    }
                }
                assert_eq!(
                    changed_region(&base, &after, width, height),
                    Some(IDENTICAL)
                );
            }
        }
    }

    #[test]
    fn rejects_mismatched_lengths_and_bad_dimensions_before_dereference() {
        assert_eq!(changed_region(&[1; 3], &[0; 4], 1, 1), None);
        assert_eq!(changed_region(&[0; 4], &[0; 3], 1, 1), None);
        assert_eq!(changed_region(&[], &[], 0, 0), None);
        assert_eq!(changed_region(&[0; 4], &[0; 4], u32::MAX, u32::MAX), None);
        let mut out = IDENTICAL;
        // SAFETY: Null pointers are explicitly supported invalid-input cases.
        assert_eq!(
            unsafe {
                ferrilee_apng_delta_v1(std::ptr::null(), std::ptr::null(), 4, 1, 1, &mut out)
            },
            1
        );
        assert_eq!(out, IDENTICAL);
    }

    #[test]
    fn ffi_accepts_aliased_read_inputs_and_unaligned_pixels() {
        let source = [3u8; 33];
        let mut out = Delta {
            changed: 9,
            ..IDENTICAL
        };
        let ptr = source[1..].as_ptr();
        // SAFETY: Both pointers to the same read-only allocation are valid for 32 bytes.
        assert_eq!(
            unsafe { ferrilee_apng_delta_v1(ptr, ptr, 32, 4, 2, &mut out) },
            0
        );
        assert_eq!(out, IDENTICAL);
    }
}
