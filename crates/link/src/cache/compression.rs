//! Transparent compression for intermediate LLVM files. Enable it on an
//! empty private directory before clang creates any objects. Hard links
//! into the cache retain compression without copying or unpacking payloads.
use std::path::{Path, PathBuf};

pub(crate) fn intermediates(build: &Path) -> PathBuf {
    // Keep the final executable, debug symbols and import libraries outside.
    let dir = build.join("ir");
    if std::fs::create_dir(&dir).is_err() {
        return build.to_owned();
    }
    if std::env::var("TN_INCR_COMPRESSION").as_deref() != Ok("0") {
        #[cfg(windows)]
        if let Err(e) = windows::enable(&dir) {
            if std::env::var_os("TN_INCR_LOG").is_some() {
                eprintln!("incr: compression unavailable: {e}");
            }
        }
    }
    dir
}

pub(super) fn stored_bytes(path: &Path, meta: &std::fs::Metadata) -> u64 {
    #[cfg(windows)]
    if let Some(bytes) = windows::compressed_size(path, meta) {
        return bytes;
    }
    let _ = path;
    meta.len()
}

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::fs::{File, Metadata};
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::ptr::null_mut;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(
            handle: *mut c_void,
            code: u32,
            input: *mut c_void,
            input_size: u32,
            output: *mut c_void,
            output_size: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn GetCompressedFileSizeW(path: *const u16, high: *mut u32) -> u32;
    }

    pub(super) fn enable(dir: &Path) -> io::Result<()> {
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x02000000;
        const FSCTL_SET_COMPRESSION: u32 = 0x0009c040;
        let handle = File::options()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(dir)?;
        let mut format = 1u16; // COMPRESSION_FORMAT_DEFAULT
        let mut returned = 0;
        // SAFETY: synchronous request on a live directory handle. The two
        // stack buffers have the sizes required by FSCTL_SET_COMPRESSION.
        let ok = unsafe {
            DeviceIoControl(
                handle.as_raw_handle(),
                FSCTL_SET_COMPRESSION,
                (&mut format as *mut u16).cast(),
                2,
                null_mut(),
                0,
                &mut returned,
                null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub(super) fn compressed_size(path: &Path, meta: &Metadata) -> Option<u64> {
        const FILE_ATTRIBUTE_COMPRESSED: u32 = 0x800;
        if meta.file_attributes() & FILE_ATTRIBUTE_COMPRESSED == 0 {
            return None;
        }
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut high = 0;
        // SAFETY: wide is a terminated path and high is writable for the call.
        let low = unsafe { GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
        (low != u32::MAX).then_some(((high as u64) << 32) | low as u64)
    }
}

#[cfg(all(windows, test))]
#[test]
fn compression_preserves_bytes_and_shared_objects() {
    use std::fs;
    use test_support::scratch::Scratch;
    let root = Scratch::new("tn_compression");
    let ir = root.join("ir");
    fs::create_dir(&ir).unwrap();
    let available = windows::enable(&ir).is_ok();
    let file = ir.join("unit.o");
    let data = b"repeated intermediate bytes\n".repeat(8192);
    fs::write(&file, &data).unwrap();
    // NTFS may defer allocation until dirty pages have been written.
    fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .sync_all()
        .unwrap();
    assert_eq!(fs::read(&file).unwrap(), data);
    let meta = fs::metadata(&file).unwrap();
    let stored = stored_bytes(&file, &meta);
    if available {
        assert!(
            stored < meta.len(),
            "compressed file measured {stored} of {}",
            meta.len()
        );
        let pinned = root.join("pin.o");
        fs::hard_link(&file, &pinned).unwrap();
        fs::remove_file(file).unwrap();
        assert_eq!(fs::read(&pinned).unwrap(), data);
        assert_eq!(
            stored_bytes(&pinned, &fs::metadata(&pinned).unwrap()),
            stored
        );
    } else {
        assert_eq!(stored, meta.len());
    }
}
