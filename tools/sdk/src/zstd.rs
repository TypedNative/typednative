//! Decode a single signed frame with bounded history. Never materialize a second TAR.
use std::ffi::c_void;
use std::io::{self, BufRead, Read};
use std::ptr::NonNull;

#[repr(C)]
struct Buffer {
    data: *mut u8,
    size: usize,
    pos: usize,
}

extern "C" {
    fn ZSTD_createDStream() -> *mut c_void;
    fn ZSTD_freeDStream(ctx: *mut c_void) -> usize;
    fn ZSTD_initDStream(ctx: *mut c_void) -> usize;
    fn ZSTD_DCtx_setMaxWindowSize(ctx: *mut c_void, bytes: usize) -> usize;
    fn ZSTD_decompressStream(ctx: *mut c_void, dst: *mut Buffer, src: *mut Buffer) -> usize;
    fn ZSTD_isError(code: usize) -> u32;
}

fn check(code: usize) -> io::Result<usize> {
    // SAFETY: the status code is a value, never a pointer.
    if unsafe { ZSTD_isError(code) } != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid SDK zstd frame",
        ));
    }
    Ok(code)
}

pub struct Decoder<R> {
    source: R,
    ctx: NonNull<c_void>,
    done: bool,
}

impl<R> Drop for Decoder<R> {
    fn drop(&mut self) {
        // SAFETY: Decoder owns the only handle, including on initialization failure.
        unsafe {
            ZSTD_freeDStream(self.ctx.as_ptr());
        }
    }
}

impl<R: BufRead> Decoder<R> {
    pub fn new(source: R) -> io::Result<Self> {
        // SAFETY: allocation takes no arguments. Check the pointer before use.
        let ctx = NonNull::new(unsafe { ZSTD_createDStream() })
            .ok_or_else(|| io::Error::other("cannot allocate zstd decoder"))?;
        let decoder = Self {
            source,
            ctx,
            done: false,
        };
        // SAFETY: a fresh, uniquely owned stream with no active frame.
        unsafe {
            check(ZSTD_initDStream(ctx.as_ptr()))?;
            check(ZSTD_DCtx_setMaxWindowSize(ctx.as_ptr(), 32 << 20))?;
        }
        Ok(decoder)
    }
}

impl<R: BufRead> Read for Decoder<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() || self.done {
            return Ok(0);
        }
        loop {
            let bytes = self.source.fill_buf()?;
            let mut input = Buffer {
                data: bytes.as_ptr().cast_mut(),
                size: bytes.len(),
                pos: 0,
            };
            let mut output = Buffer {
                data: out.as_mut_ptr(),
                size: out.len(),
                pos: 0,
            };
            // SAFETY: both repr(C) buffers match zstd's pointer/size/position ABI.
            // zstd reads the const source and writes the disjoint output only during this call.
            let result = check(unsafe {
                ZSTD_decompressStream(self.ctx.as_ptr(), &mut output, &mut input)
            })?;
            self.source.consume(input.pos);
            if result == 0 {
                self.done = true;
                if !self.source.fill_buf()?.is_empty() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "trailing SDK frame data",
                    ));
                }
                return Ok(output.pos);
            }
            if output.pos > 0 {
                return Ok(output.pos);
            }
            if input.pos == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "truncated SDK frame",
                ));
            }
        }
    }
}

#[test]
fn single_frame_only() {
    // Single-segment frame with one raw block.
    let frame = b"\x28\xb5\x2f\xfd\x20\x03\x19\x00\x00abc";
    let mut output = Vec::new();
    Decoder::new(io::BufReader::with_capacity(1, &frame[..]))
        .unwrap()
        .read_to_end(&mut output)
        .unwrap();
    assert_eq!(output, b"abc");
    for bytes in [&frame[..11], &frame[1..], &frame.repeat(2)[..]] {
        assert!(Decoder::new(bytes)
            .unwrap()
            .read_to_end(&mut Vec::new())
            .is_err());
    }
}
