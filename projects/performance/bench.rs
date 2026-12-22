use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

unsafe extern "C" {
    fn perf_case() -> u64;
    fn perf_n() -> u64;
    fn perf_rounds() -> u64;
    fn perf_width() -> u64;
    fn perf_hint() -> u64;
    fn perf_now() -> u64;
    fn perf_peak() -> u64;
    fn perf_opaque(p: *mut c_void);
}

static ALLOCS: AtomicU64 = AtomicU64::new(0);
static FREES: AtomicU64 = AtomicU64::new(0);
struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if cfg!(perf_counters) && !p.is_null() {
            ALLOCS.fetch_add(1, Relaxed);
        }
        p
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if cfg!(perf_counters) && !p.is_null() {
            ALLOCS.fetch_add(1, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        if cfg!(perf_counters) {
            FREES.fetch_add(1, Relaxed);
        }
        unsafe { System.dealloc(p, layout) };
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let out = unsafe { System.realloc(p, layout, size) };
        if cfg!(perf_counters) && !out.is_null() {
            ALLOCS.fetch_add(1, Relaxed);
            FREES.fetch_add(1, Relaxed);
        }
        out
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn opaque<T>(p: *mut T) {
    unsafe { perf_opaque(p.cast()) }
}
fn expose<T>(values: &mut Vec<T>) {
    opaque(values.as_mut_ptr());
}
fn now() -> u64 {
    unsafe { perf_now() }
}
fn fail() -> ! {
    eprintln!("invalid benchmark input");
    std::process::abort()
}
fn size(value: u64) -> usize {
    usize::try_from(value).unwrap_or_else(|_| fail())
}
fn product(a: usize, b: usize) -> usize {
    a.checked_mul(b).unwrap_or_else(|| fail())
}

// Match Array.grow_to: minimum four slots, then double until need fits.
fn push<T>(v: &mut Vec<T>, value: T) {
    if v.len() == v.capacity() {
        let mut target = v.capacity().max(4);
        while target <= v.len() {
            target = target.checked_mul(2).unwrap_or_else(|| fail());
        }
        v.reserve_exact(target - v.len());
    }
    v.push(value);
}
struct Timer {
    a: u64,
    f: u64,
    start: u64,
}
struct Measurement {
    ns: u64,
    allocs: u64,
    frees: u64,
}
impl Timer {
    fn start() -> Self {
        Self {
            a: ALLOCS.load(Relaxed),
            f: FREES.load(Relaxed),
            start: now(),
        }
    }
    fn end(self) -> Measurement {
        Measurement {
            ns: now() - self.start,
            allocs: ALLOCS.load(Relaxed) - self.a,
            frees: FREES.load(Relaxed) - self.f,
        }
    }
}

#[derive(Clone, Copy)]
struct Record<const W: usize> {
    word: [u64; W],
}
fn read_direct<const W: usize>(p: &[Record<W>], i: usize) -> Record<W> {
    if i >= p.len() {
        fail();
    }
    p[i]
}
fn read_optional<const W: usize>(p: &[Record<W>], i: usize) -> Option<Record<W>> {
    p.get(i).copied()
}
fn read_result<const W: usize>(p: &[Record<W>], i: usize) -> Result<Record<W>, ()> {
    p.get(i).copied().ok_or(())
}
fn records<const W: usize>(n: usize, r: usize, case: u64) -> (u64, Measurement) {
    let mut data = Vec::with_capacity(n);
    for i in 0..n {
        let mut x = Record { word: [0; W] };
        for j in 0..W {
            x.word[j] = ((i + j) % 251) as u64;
        }
        data.push(x);
    }
    assert!(read_optional(&data, n).is_none());
    assert!(read_result(&data, n).is_err());
    let timer = Timer::start();
    for _ in 0..r {
        expose(&mut data);
        for i in 0..n {
            let mut x = match case {
                6 => read_direct(&data, i),
                7 => read_optional(&data, i).unwrap_or_else(|| fail()),
                _ => read_result(&data, i).unwrap_or_else(|_| fail()),
            };
            x.word[0] += 1;
            data[i] = x;
        }
    }
    expose(&mut data);
    let checksum = data.iter().flat_map(|x| x.word.iter()).copied().sum();
    let measured = timer.end();
    assert!(read_optional(&data, n).is_none());
    assert!(read_result(&data, n).is_err());
    for (i, x) in data.iter().enumerate() {
        for j in 0..W {
            assert_eq!(
                x.word[j],
                ((i + j) % 251) as u64 + if j == 0 { r as u64 } else { 0 }
            );
        }
    }
    (checksum, measured)
}
fn growing<const W: usize>(n: usize, r: usize, case: u64) -> (u64, Measurement) {
    let timer = Timer::start();
    let mut checksum = 0;
    for _ in 0..r {
        let mut data = Vec::with_capacity(match case {
            9 => 0,
            10 => n,
            _ => n / 8,
        });
        for i in 0..n {
            push(
                &mut data,
                Record {
                    word: [i as u64 % 251; W],
                },
            );
        }
        expose(&mut data);
        checksum += data
            .iter()
            .flat_map(|x| x.word.iter())
            .copied()
            .sum::<u64>();
        drop(data);
    }
    (checksum, timer.end())
}

#[derive(Clone, Copy)]
struct Component {
    x: u64,
    y: u64,
}
#[derive(Clone, Copy)]
struct Pair {
    p: usize,
    v: usize,
}
struct Set {
    sparse: Vec<usize>,
    entities: Vec<usize>,
    dense: Vec<Component>,
}
impl Set {
    fn new(n: usize, count: usize, reserve: bool) -> Self {
        Self {
            sparse: Vec::with_capacity(if reserve { n } else { 0 }),
            entities: Vec::with_capacity(if reserve { count } else { 0 }),
            dense: Vec::with_capacity(if reserve { count } else { 0 }),
        }
    }
    fn insert(&mut self, e: usize, value: Component, sentinel: usize) {
        while self.sparse.len() <= e {
            push(&mut self.sparse, sentinel);
        }
        self.sparse[e] = self.dense.len();
        push(&mut self.entities, e);
        push(&mut self.dense, value);
    }
}
struct World {
    position: Set,
    velocity: Set,
}
impl World {
    fn new(n: usize, reserve: bool) -> Self {
        let mut w = Self {
            position: Set::new(n, n, reserve),
            velocity: Set::new(n, n / 2 + n % 2, reserve),
        };
        for i in 0..n {
            w.position.insert(
                i,
                Component {
                    x: i as u64,
                    y: 2 * i as u64,
                },
                n,
            );
            if i % 2 == 0 {
                w.velocity.insert(i, Component { x: 3, y: 4 }, n);
            }
        }
        w
    }
    fn plan(&self, reserve: bool) -> Vec<Pair> {
        let mut q = Vec::with_capacity(if reserve {
            self.velocity.dense.len()
        } else {
            0
        });
        for (v, &e) in self.velocity.entities.iter().enumerate() {
            if let Some(&p) = self.position.sparse.get(e) {
                if p < self.position.dense.len() && self.position.entities[p] == e {
                    push(&mut q, Pair { p, v });
                }
            }
        }
        q
    }
    fn expose(&mut self, q: &mut Vec<Pair>) {
        expose(&mut self.position.dense);
        expose(&mut self.velocity.dense);
        expose(q);
    }
    fn position_sum(&self) -> u64 {
        self.position.dense.iter().map(|p| p.x + p.y).sum()
    }
    fn update(&mut self, q: &[Pair]) {
        for a in q {
            let v = self.velocity.dense[a.v];
            let p = &mut self.position.dense[a.p];
            p.x += v.x;
            p.y += v.y;
        }
    }
}
struct Owned {
    buffer: Vec<u64>,
    count: usize,
}
fn fill(x: &mut Owned, n: usize) {
    x.buffer = Vec::with_capacity(n);
    x.count = n;
    for i in 0..n {
        x.buffer.push(i as u64 % 251);
    }
}
fn factory(n: usize) -> Owned {
    let mut x = Owned {
        buffer: Vec::new(),
        count: 0,
    };
    fill(&mut x, n);
    x
}
struct Leaf {
    value: u64,
}
struct Root {
    payload: Vec<u64>,
    leaf: Box<Leaf>,
}

fn work(
    case: u64,
    n: usize,
    r: usize,
    width: usize,
    hint: u64,
    cycles: &mut [u64],
) -> (u64, Measurement) {
    let mut checksum = 0;
    match case {
        1..=5 => {
            let mut data = Vec::with_capacity(n);
            for i in 0..n {
                data.push(i as u64 % 251);
            }
            let timer = Timer::start();
            // Case 2/4 retain the buffer view across rounds. Opaque only receives
            // the pointer and never changes allocation, length or ownership.
            if case == 2 || case == 4 {
                let view = data.as_mut_slice();
                for _ in 0..r {
                    opaque(view.as_mut_ptr());
                    if case == 2 {
                        for &v in view.iter() {
                            checksum += v;
                        }
                    } else {
                        for v in view.iter_mut() {
                            *v += 1;
                        }
                    }
                }
            } else {
                for _ in 0..r {
                    expose(&mut data);
                    match case {
                        1 => {
                            for i in 0..n {
                                checksum += *data.get(i).unwrap_or_else(|| fail());
                            }
                        }
                        3 => {
                            let view = data.as_mut_slice();
                            for i in 0..n {
                                view[i] += 1;
                            }
                        }
                        _ => {
                            let mut out = Vec::with_capacity(n);
                            for &v in &data {
                                if v % 2 == 0 {
                                    out.push(v);
                                }
                            }
                            expose(&mut out);
                            checksum += out.iter().copied().sum::<u64>();
                            drop(out);
                        }
                    }
                }
            }
            if case == 3 || case == 4 {
                expose(&mut data);
                checksum = data.iter().copied().sum();
            }
            let measured = timer.end();
            if case == 3 || case == 4 {
                for (i, &v) in data.iter().enumerate() {
                    assert_eq!(v, (i % 251) as u64 + r as u64);
                }
            }
            (checksum, measured)
        }
        6..=8 => match width {
            2 => records::<2>(n, r, case),
            8 => records::<8>(n, r, case),
            32 => records::<32>(n, r, case),
            128 => records::<128>(n, r, case),
            _ => fail(),
        },
        9..=11 => match width {
            1 => growing::<1>(n, r, case),
            8 => growing::<8>(n, r, case),
            _ => fail(),
        },
        12 => {
            let timer = Timer::start();
            for _ in 0..r {
                let mut owners = Vec::with_capacity(n);
                for i in 0..n {
                    let mut p = Vec::with_capacity(width);
                    for _ in 0..width {
                        p.push(i as u64 % 251);
                    }
                    owners.push(p);
                }
                expose(&mut owners);
                for p in &mut owners {
                    checksum += p.iter().copied().sum::<u64>();
                }
                drop(owners);
            }
            (checksum, timer.end())
        }
        13 | 14 => {
            let mut input = Vec::with_capacity(product(n, 12));
            for _ in 0..n {
                input.extend_from_slice(b"123,456,789\n");
            }
            if hint == 1 && !input.is_empty() {
                input[0] = b'x';
            }
            let timer = Timer::start();
            for _ in 0..r {
                expose(&mut input);
                let mut out = Vec::with_capacity(if case == 14 { product(n, 3) } else { 0 });
                let mut value = 0u64;
                let mut digit = false;
                let mut parsed = 0usize;
                for &ch in &input {
                    if ch.is_ascii_digit() {
                        value = value
                            .checked_mul(10)
                            .and_then(|v| v.checked_add((ch - b'0') as u64))
                            .unwrap_or_else(|| fail());
                        digit = true;
                    } else if (ch == b',' || ch == b'\n') && digit {
                        assert_eq!(value, [123, 456, 789][parsed % 3]);
                        assert_eq!(ch, if parsed % 3 == 2 { b'\n' } else { b',' });
                        parsed += 1;
                        if case == 14 {
                            out.push(value);
                        } else {
                            checksum += value;
                        }
                        value = 0;
                        digit = false;
                    } else {
                        fail();
                    }
                }
                if digit || parsed != product(n, 3) {
                    fail();
                }
                if case == 14 {
                    expose(&mut out);
                    checksum += out.iter().copied().sum::<u64>();
                }
                drop(out);
            }
            (checksum, timer.end())
        }
        15 | 16 => {
            let timer = Timer::start();
            for _ in 0..r {
                let mut x = if case == 15 {
                    factory(n)
                } else {
                    let mut x = Owned {
                        buffer: Vec::new(),
                        count: 0,
                    };
                    fill(&mut x, n);
                    x
                };
                expose(&mut x.buffer);
                checksum += x.buffer[..x.count].iter().copied().sum::<u64>();
                drop(x);
            }
            (checksum, timer.end())
        }
        17 => {
            let timer = Timer::start();
            for sample in cycles.iter_mut().take(r) {
                let start = now();
                let mut roots = Vec::with_capacity(n);
                for i in 0..n {
                    let mut payload = Vec::with_capacity(width);
                    for _ in 0..width {
                        payload.push(i as u64 % 251);
                    }
                    let mut x = Box::new(Root {
                        payload,
                        leaf: Box::new(Leaf {
                            value: i as u64 % 251,
                        }),
                    });
                    opaque(&mut x);
                    if ((i % 100) as u64) < hint {
                        push(&mut roots, x);
                    } else {
                        drop(x);
                    }
                }
                expose(&mut roots);
                for x in &mut roots {
                    checksum += x.payload.iter().copied().sum::<u64>() + x.leaf.value;
                }
                drop(roots);
                *sample = now() - start;
            }
            (checksum, timer.end())
        }
        18..=21 => {
            if case == 19 || case == 20 {
                let mut w = World::new(n, hint == 1);
                let mut q = w.plan(hint == 1);
                let timer = Timer::start();
                for _ in 0..r {
                    w.expose(&mut q);
                    if case == 20 {
                        w.update(&q);
                    } else {
                        for a in &q {
                            let p = w.position.dense[a.p];
                            let v = w.velocity.dense[a.v];
                            checksum += p.x + p.y + v.x + v.y;
                        }
                    }
                }
                if case == 20 {
                    w.expose(&mut q);
                    checksum = w.position_sum();
                }
                let measured = timer.end();
                if case == 20 {
                    for (i, p) in w.position.dense.iter().enumerate() {
                        let rounds = if i % 2 == 0 { r as u64 } else { 0 };
                        assert_eq!(p.x, i as u64 + 3 * rounds);
                        assert_eq!(p.y, 2 * i as u64 + 4 * rounds);
                    }
                }
                (checksum, measured)
            } else {
                let timer = Timer::start();
                for _ in 0..r {
                    let mut w = World::new(n, hint == 1);
                    if case == 21 {
                        let mut q = w.plan(hint == 1);
                        w.expose(&mut q);
                        w.update(&q);
                        w.expose(&mut q);
                        checksum += w.position_sum();
                        drop(q);
                    } else {
                        expose(&mut w.position.dense);
                        expose(&mut w.velocity.dense);
                        checksum += w.position_sum();
                    }
                    drop(w);
                }
                (checksum, timer.end())
            }
        }
        _ => fail(),
    }
}
fn main() {
    let (case, n, r, w, h) = unsafe {
        (
            perf_case(),
            size(perf_n()),
            size(perf_rounds()),
            size(perf_width()),
            perf_hint(),
        )
    };
    let mut cycles = vec![0u64; if case == 17 { r } else { 0 }];
    let (checksum, m) = work(case, n, r, w, h, &mut cycles);
    let rss = unsafe { perf_peak() };
    for sample in cycles {
        println!("cycle_ns={sample}");
    }
    println!(
        "checksum={checksum} ns={} allocs={} frees={} rss={rss}",
        m.ns, m.allocs, m.frees
    );
}
