//! Arithmetic on sound: products, Fourier transforms, playing faster or slower, and work shared among the processor's cores.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Runs a function compiled for AVX2 and FMA if the processor has them, which is several times as fast.
macro_rules! quick {
    ($wide:ident, $plain:ident($($name:ident: $kind:ty),*) $(-> $out:ty)?) => {{
        #[cfg(target_arch = "x86_64")]
        {
            #[target_feature(enable = "avx2,fma")]
            fn $wide($($name: $kind),*) $(-> $out)? {
                $plain::<true>($($name),*)
            }
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                // SAFETY: the processor has just said that it has both.
                return unsafe { $wide($($name),*) };
            }
        }
        $plain::<false>($($name),*)
    }};
}

#[inline(always)]
fn sum<const FMA: bool>(a: f32, b: f32, c: f32) -> f32 {
    if FMA { a.mul_add(b, c) } else { a * b + c }
}

/// The dot product of what both have.
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    #[inline(always)]
    fn plain<const FMA: bool>(a: &[f32], b: &[f32]) -> f32 {
        let mut lanes = [0f32; 32];
        let (x, y) = (a.chunks_exact(32), b.chunks_exact(32));
        let rest: f32 = x.remainder().iter().zip(y.remainder()).map(|(a, b)| a * b).sum();
        for (a, b) in x.zip(y) {
            for i in 0..32 {
                lanes[i] = sum::<FMA>(a[i], b[i], lanes[i]);
            }
        }
        lanes.iter().sum::<f32>() + rest
    }
    let n = a.len().min(b.len());
    let (a, b) = (&a[..n], &b[..n]);
    quick!(wide, plain(a: &[f32], b: &[f32]) -> f32)
}

/// Adds `times` a wave to a sound, as far as both go.
pub fn add(to: &mut [f32], wave: &[f32], times: f32) {
    #[inline(always)]
    fn plain<const FMA: bool>(to: &mut [f32], wave: &[f32], times: f32) {
        for (t, w) in to.iter_mut().zip(wave) {
            *t = sum::<FMA>(*w, times, *t);
        }
    }
    quick!(wide, plain(to: &mut [f32], wave: &[f32], times: f32))
}

/// A Fourier transform of a power of two of samples.
pub struct Fft {
    turns: Vec<(Vec<f32>, Vec<f32>)>,
    order: Vec<u32>,
}

impl Fft {
    pub fn new(n: usize) -> Self {
        let bits = n.trailing_zeros();
        let turns = (0..bits)
            .map(|b| {
                let half = 1usize << b;
                (0..half).map(|k| (-std::f64::consts::PI * k as f64 / half as f64).sin_cos()).map(|(sin, cos)| (cos as f32, sin as f32)).unzip()
            })
            .collect();
        Self { turns, order: (0..n as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect() }
    }

    /// Transforms in place: real parts in `re`, imaginary ones in `im`.
    pub fn run(&self, re: &mut [f32], im: &mut [f32]) {
        #[inline(always)]
        fn plain<const FMA: bool>(fft: &Fft, re: &mut [f32], im: &mut [f32]) {
            for (i, &j) in fft.order.iter().enumerate() {
                if i < j as usize {
                    re.swap(i, j as usize);
                    im.swap(i, j as usize);
                }
            }
            for (cos, sin) in &fft.turns {
                let half = cos.len();
                for (re, im) in re.chunks_exact_mut(2 * half).zip(im.chunks_exact_mut(2 * half)) {
                    let ((ra, rb), (ia, ib)) = (re.split_at_mut(half), im.split_at_mut(half));
                    for k in 0..half {
                        let x = rb[k] * cos[k] - ib[k] * sin[k];
                        let y = rb[k] * sin[k] + ib[k] * cos[k];
                        rb[k] = ra[k] - x;
                        ib[k] = ia[k] - y;
                        ra[k] += x;
                        ia[k] += y;
                    }
                }
            }
        }
        let fft = self;
        quick!(wide, plain(fft: &Fft, re: &mut [f32], im: &mut [f32]))
    }
}

/// A sound played `speed` times as fast, and so higher.
pub fn faster(sound: &[f32], speed: f64) -> Vec<f32> {
    let at = |i: isize| if i < 0 { sound.first() } else { sound.get(i as usize) }.copied().unwrap_or(0.);
    (0..(sound.len() as f64 / speed) as usize)
        .map(|i| {
            let place = i as f64 * speed;
            let (k, f) = (place as isize, place.fract() as f32);
            // a cubic curve through the four samples around
            let (a, b, c, d) = (at(k - 1), at(k), at(k + 1), at(k + 2));
            b + 0.5 * f * (c - a + f * (2. * a - 5. * b + 4. * c - d + f * (3. * (b - c) + d - a)))
        })
        .collect()
}

/// `n` results of a function, worked out on all cores.
pub fn together<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let out: Vec<Mutex<Option<T>>> = (0..n).map(|_| Mutex::new(None)).collect();
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(n);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    *out[i].lock().unwrap() = Some(f(i));
                }
            });
        }
    });
    out.into_iter().map(|o| o.into_inner().unwrap().unwrap()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transform_finds_a_wave() {
        let n = 64;
        let mut re: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * 5. * i as f32 / n as f32).cos()).collect();
        let mut im = vec![0.; n];
        Fft::new(n).run(&mut re, &mut im);
        for (i, (re, im)) in re.iter().zip(&im).enumerate() {
            let want = if i == 5 || i == n - 5 { 32. } else { 0. };
            assert!((re - want).abs() < 1e-4 && im.abs() < 1e-4, "{i}: {re} {im}");
        }
    }

    #[test]
    fn products_and_work_are_complete() {
        let a: Vec<f32> = (0..71).map(|i| i as f32).collect();
        assert_eq!(dot(&a, &a[..70]), (0..70).map(|i| (i * i) as f32).sum());
        let mut b = vec![1.; 70];
        add(&mut b, &a, 2.);
        assert_eq!(b[69], 139.);
        assert_eq!(together(100, |i| i * i)[99], 9801);
        // twice as fast is half as long
        assert_eq!(faster(&a, 2.)[..3], [0., 2., 4.]);
    }
}
