//! What a page needs besides the C API (include/spendparse.h): memory it can write its bytes and strings to.
use std::alloc::{Layout, alloc, dealloc};

pub use spendparse;

fn layout(size: usize) -> Layout {
    Layout::from_size_align(size.max(1), 1).expect("size")
}

/// Room for `size` bytes, NULL if there is none left.
#[unsafe(no_mangle)]
pub extern "C" fn spendparse_alloc(size: usize) -> *mut u8 {
    // SAFETY: the size is never 0.
    unsafe { alloc(layout(size)) }
}

/// # Safety
/// `p` came from `spendparse_alloc(size)` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spendparse_dealloc(p: *mut u8, size: usize) {
    unsafe { dealloc(p, layout(size)) }
}
