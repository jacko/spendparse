//! For a C host without Rust's std (feature c-api without std): memory from the C library, abort on panic.
#![allow(unsafe_code)]

use core::alloc::{GlobalAlloc, Layout};

unsafe extern "C" {
    fn malloc(size: usize) -> *mut u8;
    fn free(p: *mut u8);
    fn posix_memalign(out: *mut *mut u8, align: usize, size: usize) -> i32;
    fn abort() -> !;
}

struct CAlloc;

unsafe impl GlobalAlloc for CAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if l.align() <= 16 {
            return unsafe { malloc(l.size()) };
        }
        let mut p = core::ptr::null_mut();
        if unsafe { posix_memalign(&mut p, l.align(), l.size()) } == 0 { p } else { core::ptr::null_mut() }
    }
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
        unsafe { free(p) }
    }
}

#[global_allocator]
static ALLOC: CAlloc = CAlloc;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { abort() }
}
