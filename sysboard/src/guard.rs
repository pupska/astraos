//! The memory that programs share with us is theirs: one that makes its file shorter takes away pages we are
//! reading, and the kernel ends whoever reads there with SIGBUS. That must not be the desktop with everything on it.
//! Empty pages are laid where the others were, and the program is told goodbye (way.rs).
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

struct Slot { at: AtomicUsize, len: AtomicUsize }
const MOST: usize = 4096; const BUSY: usize = 1;
static SLOTS: [Slot; MOST] = [const { Slot { at: AtomicUsize::new(0), len: AtomicUsize::new(0) } }; MOST];
static LOST: AtomicBool = AtomicBool::new(false);
static mut BEFORE: Option<libc::sigaction> = None;

/// From now on this memory is known. (Without a free place it is not looked after; no program has so many.)
pub fn hold(at: usize, len: usize) -> Option<usize> { let i = SLOTS.iter().position(|s| s.at.compare_exchange(0, BUSY, SeqCst, SeqCst).is_ok())?; SLOTS[i].len.store(len, SeqCst); SLOTS[i].at.store(at, SeqCst); Some(i) }
pub fn free(i: Option<usize>) { if let Some(i) = i { SLOTS[i].at.store(0, SeqCst); } }
/// Was something not there since this was asked the last time?
pub fn lost() -> bool { LOST.swap(false, SeqCst) }

/// (only what may be done in here: numbers that are looked at, and mmap)
extern "C" fn bus(n: libc::c_int, info: *mut libc::siginfo_t, more: *mut libc::c_void) {
    let p = unsafe { (*info).si_addr() } as usize; for s in &SLOTS { let (at, len) = (s.at.load(SeqCst), s.len.load(SeqCst)); if at > BUSY && p >= at && p - at < len {
        let r = unsafe { libc::mmap(at as _, len, libc::PROT_READ, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED, -1, 0) }; if r != libc::MAP_FAILED { LOST.store(true, SeqCst); return; } } }
    // ours is it not: as it would have gone without us
    unsafe { let b = &*std::ptr::addr_of!(BEFORE); match b { Some(b) if b.sa_flags & libc::SA_SIGINFO != 0 && b.sa_sigaction > 1 => { let f: extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void) = std::mem::transmute(b.sa_sigaction); f(n, info, more); } _ => { libc::signal(n, libc::SIG_DFL); } } }
}
/// Once, at the start.
pub fn begin() { static ONCE: std::sync::Once = std::sync::Once::new(); ONCE.call_once(|| unsafe { let mut a: libc::sigaction = std::mem::zeroed(); let mut b: libc::sigaction = std::mem::zeroed(); a.sa_sigaction = bus as extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void) as usize; a.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK; libc::sigemptyset(&mut a.sa_mask); if libc::sigaction(libc::SIGBUS, std::ptr::null(), &mut b) == 0 { BEFORE = Some(b); } libc::sigaction(libc::SIGBUS, &a, std::ptr::null_mut()); }); }

#[cfg(test)]
#[test] fn pages_that_go_away() {
    begin(); unsafe {
        let f = libc::memfd_create(c"x".as_ptr(), 0); let n = 1 << 16; assert_eq!(libc::ftruncate(f, n as _), 0); let p = libc::mmap(std::ptr::null_mut(), n, libc::PROT_READ, libc::MAP_SHARED, f, 0) as *const u8; assert!(p as isize != -1); let i = hold(p as usize, n); assert!(i.is_some());
        assert_eq!(p.add(5000).read_volatile(), 0); assert_eq!(libc::ftruncate(f, 0), 0); assert_eq!(p.add(5000).read_volatile(), 0, "nothing, but no end"); assert!(lost() && !lost()); assert_eq!(p.add(60000).read_volatile(), 0); assert!(!lost(), "all of it is replaced at once"); free(i); libc::munmap(p as _, n); libc::close(f);
    }
}
