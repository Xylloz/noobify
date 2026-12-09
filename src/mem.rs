//! Where memory goes. With `--trace`, every few seconds a line in trace.log: the
//! process's memory in RAM (as Task Manager shows it) and its private memory, the heap (when built with the `memprobe` feature, which
//! counts every allocation), the textures (font atlas, pictures) and what egui's
//! loaders hold (picture files, decoded pixels), and how many threads `pool` keeps.

use std::time::Duration;

#[cfg(feature = "memprobe")]
mod counting {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicUsize, Ordering};
    pub static HEAP: AtomicUsize = AtomicUsize::new(0);
    pub struct Counting;
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            HEAP.fetch_add(l.size(), Ordering::Relaxed);
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            HEAP.fetch_sub(l.size(), Ordering::Relaxed);
            unsafe { System.dealloc(p, l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
            HEAP.fetch_add(new, Ordering::Relaxed);
            HEAP.fetch_sub(l.size(), Ordering::Relaxed);
            unsafe { System.realloc(p, l, new) }
        }
    }
    #[global_allocator]
    static A: Counting = Counting;
}

pub(crate) fn private_bytes() -> usize {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut _, c.cb) != 0 {
            return c.PrivateUsage;
        }
    }
    #[cfg(not(windows))]
    return unix::memory().1;
    #[allow(unreachable_code)]
    0
}

/// The memory noobify has in RAM that is its own: its private working set, the figure
/// Task Manager shows in its Memory column. (Not `private_bytes`, which also counts
/// what is committed but sits in no RAM at all, the graphics driver's reserves most of
/// all, and comes out several times higher.) 0 where Windows can't say (before
/// Windows 10 1809).
pub(crate) fn in_ram_bytes() -> usize {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut c: PROCESS_MEMORY_COUNTERS_EX2 = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut _, c.cb) != 0 {
            return c.PrivateWorkingSetSize;
        }
    }
    #[cfg(not(windows))]
    return unix::memory().0;
    #[allow(unreachable_code)]
    0
}

/// The same two numbers on macOS and Linux, as (in RAM, private).
#[cfg(not(windows))]
mod unix {
    /// Linux: from `/proc/self/status`. In RAM is `RssAnon`, the process's own pages
    /// that are in RAM (not the files it has mapped, which other programs share, as
    /// Windows' private working set leaves them out); private is its own memory whether
    /// in RAM or not, `VmData` and `VmStk` (its data and its stacks).
    #[cfg(not(target_os = "macos"))]
    pub fn memory() -> (usize, usize) {
        std::fs::read_to_string("/proc/self/status").map(|status| of_status(&status)).unwrap_or_default()
    }

    /// What a `/proc/<pid>/status` says, as (in RAM, private), in bytes.
    #[cfg(any(not(target_os = "macos"), test))]
    pub fn of_status(status: &str) -> (usize, usize) {
        let kb = |name: &str| status.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':')?.trim().strip_suffix("kB")?.trim().parse::<usize>().ok()).unwrap_or(0) * 1024;
        (kb("RssAnon"), kb("VmData") + kb("VmStk"))
    }

    /// macOS: the process's footprint, the number Activity Monitor shows as its Memory
    /// (its own pages, in RAM or compressed). macOS keeps no second count like Windows'
    /// committed memory, so both are this.
    #[cfg(target_os = "macos")]
    pub fn memory() -> (usize, usize) {
        // SAFETY: the buffer is a `rusage_info_v2`, the kind asked for.
        let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
        let got = unsafe { libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V2, (&mut info as *mut libc::rusage_info_v2).cast()) };
        if got != 0 {
            return (0, 0);
        }
        (info.ri_phys_footprint as usize, info.ri_phys_footprint as usize)
    }
}

/// What Windows' heaps hold committed, all of them: Rust's allocations and those of
/// the C libraries noobify loads. Private memory beyond this is the graphics driver's,
/// thread stacks, and mapped files.
fn heaps_committed() -> usize {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Memory::{GetProcessHeaps, HEAP_SUMMARY, HeapSummary};
        let mut heaps = [std::ptr::null_mut(); 64];
        let n = (GetProcessHeaps(heaps.len() as u32, heaps.as_mut_ptr()) as usize).min(heaps.len());
        return heaps[..n]
            .iter()
            .map(|&h| {
                let mut s: HEAP_SUMMARY = std::mem::zeroed();
                s.cb = std::mem::size_of::<HEAP_SUMMARY>() as u32;
                if HeapSummary(h, 0, &mut s) != 0 { s.cbCommitted } else { 0 }
            })
            .sum();
    }
    #[allow(unreachable_code)]
    0
}

/// While tracing, writes a line every five seconds, from a thread of its own (a window
/// in the background draws seldom, and the lines must keep coming).
static CAUSES: std::sync::Mutex<std::collections::BTreeMap<String, u32>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
/// Frames drawn, for the frame rate in the lines.
static FRAMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn report(ctx: &eframe::egui::Context) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    if !crate::args::all().any(|a| a == "--trace") {
        return;
    }
    FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // What asked for this frame, counted (shown in the next line).
    for cause in ctx.repaint_causes() {
        let file = cause.file.rsplit(['/', '\\']).next().unwrap_or(cause.file);
        *CAUSES.lock().unwrap().entry(format!("{file}:{}", cause.line)).or_default() += 1;
    }
    let ctx = ctx.clone();
    STARTED.call_once(move || {
        crate::pool::spawn(move || {
            loop {
                line(&ctx);
                std::thread::sleep(Duration::from_secs(5));
            }
        });
    });
}

fn line(ctx: &eframe::egui::Context) {
    let mb = |b: usize| b as f64 / 1048576.0;
    #[cfg(feature = "memprobe")]
    let heap = counting::HEAP.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "memprobe"))]
    let heap = 0;
    let (mut font, mut pictures, mut count, mut biggest) = (0usize, 0usize, 0usize, Vec::new());
    // Textures made since the start, live or not: ids are handed out in order.
    let mut made = 0u64;
    for (id, meta) in ctx.tex_manager().read().allocated() {
        if let eframe::egui::TextureId::Managed(n) = id {
            made = made.max(*n);
        }
        if meta.name.contains("font") {
            font += meta.bytes_used();
        } else {
            pictures += meta.bytes_used();
            count += 1;
            let name = meta.name.rsplit('/').next().unwrap_or(&meta.name);
            biggest.push((meta.bytes_used(), format!("{name} {}x{}", meta.size[0], meta.size[1])));
        }
    }
    biggest.sort_by(|a, b| b.0.cmp(&a.0));
    let loaders = ctx.loaders();
    let bytes: usize = loaders.bytes.lock().iter().map(|l| l.byte_size()).sum();
    let images: usize = loaders.image.lock().iter().map(|l| l.byte_size()).sum();
    let big: Vec<String> = biggest.iter().take(4).map(|(b, s)| format!("{s}={:.1}", mb(*b))).collect();
    // Frames since the last line (they come every 5 seconds).
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let frames = FRAMES.load(std::sync::atomic::Ordering::Relaxed);
    let fps = (frames - LAST.swap(frames, std::sync::atomic::Ordering::Relaxed)) as f64 / 5.0;
    let mut causes: Vec<(u32, String)> = std::mem::take(&mut *CAUSES.lock().unwrap()).into_iter().map(|(k, n)| (n, k)).collect();
    causes.sort_by(|a, b| b.cmp(a));
    let causes: Vec<String> = causes.iter().take(3).map(|(n, k)| format!("{k}x{n}")).collect();
    crate::trace(&format!("repaints by {}", causes.join(" ")));
    crate::trace(&format!(
        "mem fps {:.0} in RAM {:.0} private {:.0} heaps {:.0} heap {:.0} | textures: font {:.1}, {count} pictures {:.1} ({made} made; largest {}) | loaders: files {:.1}, decoded {:.1} | {} kept threads",
        fps,
        mb(in_ram_bytes()),
        mb(private_bytes()),
        mb(heaps_committed()),
        mb(heap),
        mb(font),
        mb(pictures),
        big.join(" "),
        mb(bytes),
        mb(images),
        crate::pool::made()
    ));
    crate::trace(&crate::art::waits());
    crate::trace(&crate::youtube::asks_said());
}

#[cfg(test)]
mod tests {
    /// What Settings shows is the memory in RAM, which is there to be read and never
    /// more than all that is committed (what it showed before, several times higher).
    #[test]
    fn the_memory_shown_is_what_is_in_ram() {
        let in_ram = super::in_ram_bytes();
        assert!(in_ram > 0, "the system says how much is in RAM");
        assert!(in_ram <= super::private_bytes(), "{in_ram} in RAM, more than the {} committed", super::private_bytes());
    }

    /// Linux's own account of a process, read as (in RAM, private).
    #[cfg(not(windows))]
    #[test]
    fn a_linux_status_is_read() {
        let status = "Name:\tnoobify\nVmRSS:\t  300000 kB\nRssAnon:\t  120000 kB\nRssFile:\t  180000 kB\nVmData:\t  500000 kB\nVmStk:\t     132 kB\n";
        assert_eq!(super::unix::of_status(status), (120000 * 1024, 500132 * 1024));
        assert_eq!(super::unix::of_status("nothing of the kind"), (0, 0));
    }
}
