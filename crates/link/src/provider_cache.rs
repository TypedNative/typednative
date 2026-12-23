//! One validated provider plan per compiler thread. Only ordinary local trees
//! are eligible. Prebuilt bundles always revalidate.
use crate::{
    tls_provider::{self, Plan},
    Target,
};
use std::sync::Arc;

pub fn prepare(target: &Target, opt: u8, shared: bool) -> Result<Arc<Plan>, String> {
    #[cfg(windows)]
    if std::env::var_os("TN_TLS_PREBUILT_DIR").is_none() && !crate::native_pack::enabled() {
        return watched::prepare(target, opt, shared);
    }
    tls_provider::prepare(target, opt, shared).map(Arc::new)
}

#[cfg(windows)]
mod watched {
    use super::*;
    use std::{
        cell::RefCell,
        ffi::c_void,
        os::windows::ffi::OsStrExt,
        path::{Path, PathBuf},
    };
    type Handle = *mut c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FindFirstChangeNotificationW(path: *const u16, subtree: i32, filter: u32) -> Handle;
        fn FindCloseChangeNotification(handle: Handle) -> i32;
        fn WaitForSingleObject(handle: Handle, timeout: u32) -> u32;
    }
    struct Watch(Handle);
    impl Watch {
        fn new(path: &Path, recursive: bool) -> Option<Self> {
            let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
            // Names, directory names, attributes, size, last write, creation and security.
            // SAFETY: wide is NUL-terminated and valid for this synchronous call.
            let h = unsafe { FindFirstChangeNotificationW(wide.as_ptr(), recursive.into(), 0x15f) };
            if h.is_null() || h as isize == -1 {
                None
            } else {
                Some(Self(h))
            }
        }
        fn unchanged(&self) -> bool {
            // SAFETY: this watch exclusively owns the handle. Only WAIT_TIMEOUT
            // is a hit. Signals and errors both force a fresh validation.
            unsafe { WaitForSingleObject(self.0, 0) == 258 }
        }
    }
    impl Drop for Watch {
        fn drop(&mut self) {
            // SAFETY: handle was acquired by new and is closed exactly once.
            unsafe {
                FindCloseChangeNotification(self.0);
            }
        }
    }
    fn ordinary_tree(path: &Path) -> std::io::Result<bool> {
        use std::os::windows::fs::MetadataExt;
        for file in std::fs::read_dir(path)? {
            let file = file?;
            let md = file.metadata()?;
            if md.file_attributes() & 0x400 != 0 || (md.is_dir() && !ordinary_tree(&file.path())?) {
                return Ok(false);
            }
        }
        Ok(true)
    }
    #[derive(PartialEq)]
    struct Key {
        root: PathBuf,
        args: Vec<String>,
        opt: u8,
        shared: bool,
        env: String,
        triple: String,
        cwd: PathBuf,
    }
    struct Entry {
        key: Key,
        watches: [Watch; 2],
        plan: Arc<Plan>,
    }
    thread_local! {static LAST:RefCell<Option<Entry>>=const{RefCell::new(None)};}
    pub(super) fn prepare(target: &Target, opt: u8, shared: bool) -> Result<Arc<Plan>, String> {
        if target
            .native
            .as_ref()
            .is_some_and(|n| n.kind != crate::toolchain::Toolchain::Clang)
        {
            return tls_provider::prepare(target, opt, shared).map(Arc::new);
        }
        let root = tls_provider::source_root()?;
        if root.to_string_lossy().starts_with(r"\\") {
            return tls_provider::prepare(target, opt, shared).map(Arc::new);
        }
        let mut env = Vec::new();
        for (k, v) in std::env::vars_os() {
            for s in [k, v] {
                env.extend_from_slice(s.as_encoded_bytes());
                env.push(0);
            }
        }
        env.extend_from_slice(target.native_identity().as_bytes());
        let key = Key {
            root,
            triple: target.triple.clone(),
            args: crate::target_args(target),
            opt,
            shared,
            env: span::hash::file_hash(&env),
            cwd: std::env::current_dir().map_err(|e| e.to_string())?,
        };
        LAST.with(|slot| {
            let mut slot = slot.borrow_mut();
            if let Some(entry) = slot
                .as_ref()
                .filter(|e| e.key == key && e.watches.iter().all(Watch::unchanged))
            {
                if std::env::var_os("TN_INCR_LOG").is_some() {
                    eprintln!("tls plan hit");
                }
                if std::env::var_os("TN_VERIFY_SEMANTIC_CACHE").is_some() {
                    let fresh = tls_provider::prepare(target, opt, shared)?;
                    assert_eq!(fresh.key(), entry.plan.key());
                }
                return Ok(entry.plan.clone());
            }
            *slot = None;
            // Watch before reading, including a rename of the root itself.
            let watches = key.root.parent().and_then(|parent| {
                Some([Watch::new(parent, false)?, Watch::new(&key.root, true)?])
            });
            let plan = Arc::new(tls_provider::prepare(target, opt, shared)?);
            if let Some(watches) = watches {
                if ordinary_tree(&key.root).unwrap_or(false) && watches.iter().all(Watch::unchanged)
                {
                    *slot = Some(Entry {
                        key,
                        watches,
                        plan: plan.clone(),
                    });
                }
            }
            Ok(plan)
        })
    }
    #[test]
    fn nested_changes_invalidate_watch() {
        let path = std::env::temp_dir().join(format!("tn-watch-{}", std::process::id()));
        let sub = path.join("src");
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("input");
        std::fs::write(&file, b"abc").unwrap();
        let watch = Watch::new(&path, true).unwrap();
        assert!(watch.unchanged());
        std::fs::write(&file, b"def").unwrap();
        for _ in 0..100 {
            if !watch.unchanged() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!watch.unchanged());
        drop(watch);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(sub).unwrap();
        std::fs::remove_dir(path).unwrap();
    }
}
