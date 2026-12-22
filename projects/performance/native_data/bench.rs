use std::arch::x86_64::*;
unsafe extern "C" {
    fn perf_case() -> u64;
    fn perf_n() -> u64;
    fn perf_rounds() -> u64;
    fn perf_now() -> u64;
    fn perf_opaque(p: *mut std::ffi::c_void);
    fn native_audit(actual: f32, expected: f32) -> u64;
}
#[repr(C, align(16))]
struct Padded {
    lane: [f32; 4],
}
#[repr(C)]
struct Packed {
    lane: [f32; 3],
}
fn value(i: usize, j: usize) -> f32 {
    ((i * 5 + j * 3) % 97) as f32 * 0.125
}
unsafe fn factory(a: __m128, b: __m128) -> __m128 {
    unsafe { _mm_add_ps(_mm_mul_ps(a, _mm_set1_ps(0.5)), b) }
}
unsafe fn axpy4(a: *const f32, b: *const f32, out: *mut f32) {
    unsafe { _mm_storeu_ps(out, factory(_mm_loadu_ps(a), _mm_loadu_ps(b))) }
}
unsafe fn transform(m: &[f32; 16], a: *const f32, out: *mut f32) {
    unsafe {
        let mut x = _mm_mul_ps(_mm_loadu_ps(m.as_ptr()), _mm_set1_ps(*a));
        for k in 1..4 {
            x = _mm_add_ps(
                x,
                _mm_mul_ps(_mm_loadu_ps(m.as_ptr().add(4 * k)), _mm_set1_ps(*a.add(k))),
            );
        }
        _mm_storeu_ps(out, x);
    }
}
fn main() {
    unsafe {
        assert_eq!(size_of::<Padded>(), 16);
        assert_eq!(align_of::<Padded>(), 16);
        assert_eq!(size_of::<Packed>(), 12);
        let kind = perf_case() as usize;
        let n = perf_n() as usize;
        let rounds = perf_rounds() as usize;
        assert!((1..=11).contains(&kind) && n <= 1048576 && (1..=4096).contains(&rounds));
        let scalar = (5..=7).contains(&kind);
        let stride = if scalar {
            1
        } else if kind == 8 {
            3
        } else {
            4
        };
        let mut a = vec![0f32; n * stride];
        let mut b = vec![0f32; n * stride];
        let mut out = vec![0f32; n * stride];
        for i in 0..n {
            for j in 0..stride {
                a[i * stride + j] = value(i, j);
                b[i * stride + j] = value(i, j + 4);
            }
        }
        let mut m = [
            1., 0.5, 0.25, 0., 0.5, 1., 0., 0.25, 0.25, 0., 1., 0.5, 0., 0.25, 0.5, 1.,
        ];
        let start = perf_now();
        for _ in 0..rounds {
            perf_opaque(a.as_mut_ptr().cast());
            perf_opaque(b.as_mut_ptr().cast());
            perf_opaque(out.as_mut_ptr().cast());
            if kind == 4 || kind == 9 {
                perf_opaque(m.as_mut_ptr().cast());
            }
            if scalar {
                let mut i = 0;
                if kind == 5 {
                    while i < n - n % 4 {
                        axpy4(
                            a.as_ptr().add(i),
                            b.as_ptr().add(i),
                            out.as_mut_ptr().add(i),
                        );
                        i += 4;
                    }
                }
                if kind == 6 {
                    while i < n - n % 8 {
                        #[cfg(target_feature = "avx")]
                        {
                            _mm256_storeu_ps(
                                out.as_mut_ptr().add(i),
                                _mm256_add_ps(
                                    _mm256_mul_ps(
                                        _mm256_loadu_ps(a.as_ptr().add(i)),
                                        _mm256_set1_ps(0.5),
                                    ),
                                    _mm256_loadu_ps(b.as_ptr().add(i)),
                                ),
                            );
                        }
                        #[cfg(not(target_feature = "avx"))]
                        {
                            axpy4(
                                a.as_ptr().add(i),
                                b.as_ptr().add(i),
                                out.as_mut_ptr().add(i),
                            );
                            axpy4(
                                a.as_ptr().add(i + 4),
                                b.as_ptr().add(i + 4),
                                out.as_mut_ptr().add(i + 4),
                            );
                        }
                        i += 8;
                    }
                }
                while i < n {
                    out[i] = a[i] * 0.5 + b[i];
                    i += 1;
                }
            } else {
                for i in 0..n {
                    if kind == 3 {
                        let mut p = [0f32; 4];
                        _mm_storeu_ps(
                            p.as_mut_ptr(),
                            _mm_mul_ps(
                                _mm_loadu_ps(a.as_ptr().add(4 * i)),
                                _mm_loadu_ps(b.as_ptr().add(4 * i)),
                            ),
                        );
                        out[4 * i] = ((p[0] + p[1]) + p[2]) + p[3];
                        out[4 * i + 1..4 * i + 4].fill(0.);
                    } else if kind == 4 || kind == 9 {
                        transform(&m, a.as_ptr().add(4 * i), out.as_mut_ptr().add(4 * i));
                    } else if kind == 8 {
                        for j in 0..3 {
                            out[3 * i + j] = a[3 * i + j] * 0.5 + b[3 * i + j];
                        }
                    } else {
                        axpy4(
                            a.as_ptr().add(4 * i),
                            b.as_ptr().add(4 * i),
                            out.as_mut_ptr().add(4 * i),
                        );
                    }
                }
            }
        }
        let elapsed = perf_now() - start;
        let mut sum = 0u64;
        for i in 0..n {
            for j in 0..if kind == 2 { 3 } else { stride } {
                let mut expected = value(i, j) * 0.5 + value(i, j + 4);
                if kind == 3 {
                    expected = if j == 0 {
                        ((value(i, 0) * value(i, 4) + value(i, 1) * value(i, 5))
                            + value(i, 2) * value(i, 6))
                            + value(i, 3) * value(i, 7)
                    } else {
                        0.
                    };
                }
                if kind == 4 || kind == 9 {
                    expected = value(i, 0) * m[j];
                    for k in 1..4 {
                        expected += value(i, k) * m[4 * k + j];
                    }
                }
                sum += native_audit(out[i * stride + j], expected);
            }
        }
        println!("checksum={sum} ns={elapsed} allocs=0 frees=0");
    }
}
