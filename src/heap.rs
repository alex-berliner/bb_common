//! The global allocator. The game picks its size with [`init_heap!`](crate::init_heap).

use embedded_alloc::Heap;

#[global_allocator]
pub static HEAP: Heap = Heap::empty();

/// `battleboy_hal::init_heap!(384 * 1024);`: give the allocator that much RAM (512 KB is all
/// there is). Once, at the start of `main`, before anything allocates and before
/// [`start`](crate::start), whose USB buffers live on it.
#[macro_export]
macro_rules! init_heap {
    ($size:expr) => {{
        static mut HEAP_MEM: [u8; $size] = [0u8; $size];
        unsafe { $crate::heap::HEAP.init(core::ptr::addr_of!(HEAP_MEM) as usize, $size) }
    }};
}
