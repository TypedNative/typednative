//! A fresh WebAssembly instance handles one file and its detached signature.
use minisign_verify::{PublicKey, Signature};
use std::cell::RefCell;

thread_local! {
    static DATA: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

// The page fills this bounded buffer before calling verify. No host pointers
// are dereferenced here. The bytes never leave the browser.
#[no_mangle]
pub extern "C" fn reserve(size: usize) -> *mut u8 {
    if size > 65 << 20 {
        return std::ptr::null_mut();
    }
    DATA.with_borrow_mut(|data| {
        data.resize(size, 0);
        data.as_mut_ptr()
    })
}

fn authentic(data: &[u8], size: usize, signature_size: usize) -> Option<bool> {
    let (file, tail) = data.split_at_checked(size)?;
    let (sig, name) = tail.split_at_checked(signature_size)?;
    let name = std::str::from_utf8(name).ok()?;
    let signature = Signature::decode(std::str::from_utf8(sig).ok()?).ok()?;
    let key = PublicKey::decode(include_str!("../../../../scripts/phase65/release.pub")).ok()?;
    key.verify(file, &signature, false).ok()?;
    // Only use the authenticated filename after both Minisign checks succeed.
    let mut fields = signature.trusted_comment().split('\t');
    let timestamp = fields.next()?.strip_prefix("timestamp:")?;
    timestamp.parse::<u64>().ok()?;
    Some(
        !name.is_empty()
            && fields.next()?.strip_prefix("file:")? == name
            && fields.next()? == "hashed"
            && fields.next().is_none(),
    )
}

#[no_mangle]
pub extern "C" fn verify(size: usize, signature_size: usize) -> bool {
    DATA.with_borrow(|data| authentic(data, size, signature_size).unwrap_or(false))
}
