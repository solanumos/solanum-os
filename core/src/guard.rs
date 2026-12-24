use std::alloc::{GlobalAlloc, Layout, System};
use std::{io, ptr};

const NO_CORE: libc::rlimit = libc::rlimit {
    rlim_cur: 0,
    rlim_max: 0,
};

const MANY: libc::rlim_t = 65_536;

pub struct Wiping;

unsafe impl GlobalAlloc for Wiping {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        unsafe {
            libc::explicit_bzero(place.cast(), layout.size());
            System.dealloc(place, layout);
        }
    }
}

pub fn no_core() {
    unsafe { libc::setrlimit(libc::RLIMIT_CORE, &NO_CORE) };
}

pub fn open_many() {
    let mut files = NO_CORE;
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut files) == 0 && files.rlim_cur < MANY {
            files.rlim_cur = files.rlim_max.min(MANY);
            libc::setrlimit(libc::RLIMIT_NOFILE, &files);
        }
    }
}

pub fn own_mounts() -> io::Result<()> {
    let (none, all) = (ptr::null(), libc::MS_REC | libc::MS_SLAVE);
    let own = unsafe {
        libc::unshare(libc::CLONE_NEWNS) == 0
            && libc::mount(none, c"/".as_ptr(), none, all, ptr::null()) == 0
    };
    own.then_some(()).ok_or_else(io::Error::last_os_error)
}
