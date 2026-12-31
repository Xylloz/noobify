//! noobify's helper programs (yt-dlp, ffmpeg, Deno) are part of noobify. They run in
//! a Windows job with it, so they close with it, even when it crashes or is ended
//! from Task Manager, instead of carrying on alone and counting as something else.
//! What is meant to outlive noobify (the browser, Explorer, an update's setup, the
//! noobify started after one) is started outside the job, with `outside`.
//!
//! macOS and Linux have no such job: there each helper is started as a group of its own
//! (`grouped`), and ending it ends its whole group. So that they close with noobify
//! there too, however it ends, a small second process is kept from the very start
//! (`watch`): it holds one end of a pipe whose other end only noobify holds, each helper
//! tells it its id as it starts, and when the pipe closes (noobify has ended: closed,
//! crashed, or killed) it ends every helper still running, and then itself.

use std::process::{Child, Command};

/// Puts noobify in a job that ends everything started inside it when noobify ends.
pub fn join() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::JobObjects::*;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        let set = SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const core::ffi::c_void, std::mem::size_of_val(&info) as u32);
        // The job's handle stays open for as long as noobify runs: Windows closes it
        // when noobify ends, and that ends the job.
        if set == 0 || AssignProcessToJobObject(job, GetCurrentProcess()) == 0 {
            crate::trace("procs: helpers could not be tied to noobify");
        }
    }
    #[cfg(unix)]
    match watch::begin() {
        Ok(told) => watch::TOLD.store(told, std::sync::atomic::Ordering::Relaxed),
        Err(e) => crate::trace(&format!("procs: helpers could not be tied to noobify ({e})")),
    }
}

/// The process that ends the helpers once noobify has ended (macOS, Linux).
#[cfg(unix)]
mod watch {
    use std::sync::atomic::AtomicI32;

    /// The pipe's end each helper tells its id through, or -1 when there is no watcher.
    /// Closed on its own when a helper becomes the program it runs, and when noobify
    /// ends: the watcher alone is left to see it close.
    pub static TOLD: AtomicI32 = AtomicI32::new(-1);

    /// Starts the watcher: a copy of this process that does nothing else. Only ever
    /// called as noobify starts, before it has a second thread. The end of the pipe to
    /// tell it through.
    pub fn begin() -> std::io::Result<i32> {
        let mut ends = [0 as libc::c_int; 2];
        // SAFETY: `ends` is the two numbers `pipe` fills in; each is this process's own
        // from here on.
        unsafe {
            if libc::pipe(ends.as_mut_ptr()) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            for end in ends {
                libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC);
            }
            match libc::fork() {
                -1 => {
                    let e = std::io::Error::last_os_error();
                    libc::close(ends[0]);
                    libc::close(ends[1]);
                    Err(e)
                }
                0 => keep(ends[0]),
                _ => {
                    libc::close(ends[0]);
                    Ok(ends[1])
                }
            }
        }
    }

    /// A helper the watcher was told of: its id, which is its group's as well, and when
    /// it started (`None`: gone before it could be looked at).
    pub(super) type Helper = (libc::pid_t, Option<u64>);

    /// Takes down the helper `pid`, started at `at`, in place of whatever was known
    /// under that id: each helper tells once, so the same id again is the id given to
    /// a new helper, and the one known is long gone. (It was passed over as known
    /// already, and the new one, with what it started, was never ended.)
    pub(super) fn told(helpers: &mut Vec<Helper>, pid: libc::pid_t, at: Option<u64>) {
        if pid <= 1 {
            return;
        }
        match helpers.iter_mut().find(|(known, _)| *known == pid) {
            Some(known) => known.1 = at,
            None => helpers.push((pid, at)),
        }
    }

    /// Whether anything is left of the group `pid`.
    pub(super) fn group_left(pid: libc::pid_t) -> bool {
        // SAFETY: signal 0 asks whether it could be signalled, and signals nothing.
        pid > 1 && unsafe { libc::kill(-pid, 0) } == 0
    }

    /// Whether the group of a helper started at `at` is still to be ended, given what
    /// holds its id `now`: the helper itself, or no one. The helper may well have ended
    /// before what it started (it was only while it ran that its group was ended, and
    /// what it left running was left for good); and while anything of its group is
    /// left, the system gives its id to no one else, so a group of that id whose id no
    /// process has is still its group. Not when the id is another process's by now:
    /// then the helper's group is gone, and a group of that id is the newcomer's.
    ///
    /// (What this can't tell: a newcomer given the id after the whole group ended,
    /// that made a group of its own, started something in it and ended, all since the
    /// watcher last forgot the groups that were gone, which it does each time it is
    /// told of a helper. That takes the system going once round all its ids in between.)
    pub(super) fn still_ours(at: Option<u64>, now: Option<u64>) -> bool {
        now.is_none() || now == at
    }

    /// Ends every helper's group that is still its own (`still_ours`).
    pub(super) fn end(helpers: &[Helper]) {
        for &(pid, at) in helpers {
            if pid > 1 && still_ours(at, started(pid)) {
                // SAFETY: a group's id above 1, that of a helper noobify started.
                unsafe { libc::kill(-pid, libc::SIGKILL) };
            }
        }
    }

    /// When the process `pid` started, as the system counts it: what tells it from a
    /// later process given the same id. `None` once it is gone.
    pub(super) fn started(pid: libc::pid_t) -> Option<u64> {
        #[cfg(target_os = "macos")]
        {
            // SAFETY: the buffer is a `proc_bsdinfo`, of the size said.
            let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
            let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
            let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size) };
            (got == size).then(|| info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
        }
        #[cfg(not(target_os = "macos"))]
        {
            // (`/proc/<pid>/stat`: after the name, which is in brackets and may hold
            // anything, the 20th number is when it started.)
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()
        }
    }

    /// The watcher itself: takes down each helper's id as it is told, and once the pipe
    /// closes ends the group of every one of them, whether or not the helper itself
    /// still runs (see `still_ours`). Never returns.
    pub(super) fn keep(pipe: libc::c_int) -> ! {
        // SAFETY: this process is a copy that has only this one thread; it lets go of
        // everything the original had open but the pipe, and hears none of the signals
        // meant for the original, so that it outlasts it.
        unsafe {
            for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT, libc::SIGPIPE] {
                libc::signal(signal, libc::SIG_IGN);
            }
            libc::setsid();
            let most = libc::sysconf(libc::_SC_OPEN_MAX).clamp(64, 4096) as libc::c_int;
            for fd in (0..most).filter(|fd| *fd != pipe) {
                libc::close(fd);
            }
            // (0, 1 and 2 again, leading nowhere.)
            for _ in 0..3 {
                libc::open(c"/dev/null".as_ptr(), libc::O_RDWR);
            }
            libc::chdir(c"/".as_ptr());
        }
        let mut helpers: Vec<Helper> = Vec::new();
        let (mut buf, mut have) = ([0u8; 256], 0usize);
        loop {
            // SAFETY: read into what is left of a buffer of that size.
            let n = unsafe { libc::read(pipe, buf[have..].as_mut_ptr().cast(), buf.len() - have) };
            if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            if n <= 0 {
                break;
            }
            have += n as usize;
            let whole = have / 4 * 4;
            for id in buf[..whole].chunks_exact(4) {
                let pid = libc::pid_t::from_ne_bytes([id[0], id[1], id[2], id[3]]);
                told(&mut helpers, pid, started(pid));
            }
            buf.copy_within(whole..have, 0);
            have -= whole;
            // (Those with nothing left of their group are forgotten each time: an id
            // is only ever kept while its group is there to keep it from anyone else.)
            if whole > 0 {
                helpers.retain(|(pid, _)| group_left(*pid));
            }
        }
        end(&helpers);
        // SAFETY: ends this copy at once, running none of what the original would on
        // its way out.
        unsafe { libc::_exit(0) }
    }

    /// Has the helper `cmd` starts tell the watcher its id through `told`, just before
    /// it becomes the program it runs.
    pub fn tell(cmd: &mut std::process::Command, told: libc::c_int) {
        use std::os::unix::process::CommandExt;
        // SAFETY: what runs between the fork and the program's start only asks for its
        // own id and writes four bytes to a pipe, which may be done there.
        unsafe {
            cmd.pre_exec(move || {
                let pid = libc::getpid().to_ne_bytes();
                libc::write(told, pid.as_ptr().cast(), pid.len());
                Ok(())
            });
        }
    }
}

/// Starts a program that is to keep running after noobify closes.
pub fn outside(cmd: &mut Command) -> std::io::Result<Child> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        cmd.creation_flags(CREATE_BREAKAWAY_FROM_JOB);
        match cmd.spawn() {
            // Started by something whose own job lets nothing leave it: then it
            // leaves with what started noobify, as before.
            Err(e) if e.raw_os_error() == Some(5) => {
                cmd.creation_flags(0);
                cmd.spawn()
            }
            started => started,
        }
    }
    #[cfg(not(windows))]
    cmd.spawn()
}

/// Has a helper start as a process group of its own (macOS, Linux), so that ending it
/// (`kill`) ends everything it started as well. Nothing to do on Windows, where what
/// it started is found by asking (`descendants`).
pub fn grouped(cmd: &mut Command) -> &mut Command {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
        // (And it is one of those that end with noobify, see `watch`.)
        let told = watch::TOLD.load(std::sync::atomic::Ordering::Relaxed);
        if told >= 0 {
            watch::tell(cmd, told);
        }
    }
    cmd
}

/// The program that opens a file, a folder or a link with whatever the system opens it
/// with (macOS: `open`; Linux: `xdg-open`).
#[cfg(not(windows))]
fn opener() -> Command {
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("open");
    #[cfg(not(target_os = "macos"))]
    let mut cmd = Command::new("xdg-open");
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    cmd
}

/// Has the desktop open links of the kind `mime` (`x-scheme-handler/<scheme>`) with the
/// desktop entry `entry` (Linux): `xdg-mime`, which every desktop there comes with. Where
/// it is missing, the entry itself still says which links it opens.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn xdg_mime(entry: &str, mime: &str) {
    let mut cmd = Command::new("xdg-mime");
    cmd.args(["default", entry, mime]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if hand_over(&mut cmd).is_err() {
        crate::trace("link: xdg-mime is not there to say which program opens these links");
    }
}

/// Starts `cmd`, which hands what it was given to another program and ends: waited for
/// off this thread, so it is not left behind as a process that ended unnoticed.
#[cfg(not(windows))]
fn hand_over(cmd: &mut Command) -> std::io::Result<()> {
    let mut child = cmd.spawn()?;
    crate::pool::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Opens a file, a folder or a link with whatever the system opens it with (macOS,
/// Linux): the browser, the file manager. Those keep running after noobify closes.
#[cfg(not(windows))]
pub fn open(what: impl AsRef<std::ffi::OsStr>) -> std::io::Result<()> {
    hand_over(opener().arg(no_option(what.as_ref())))
}

/// `what` as the opener is to be given it: a name that starts with "-" (a file in the
/// folder noobify runs in, named "-Z" or "--help") with "./" before it, which names the
/// same file and is never taken for one of the opener's own options. ("--" before it
/// would not do: `xdg-open` takes that for an option it doesn't know.)
#[cfg(not(windows))]
fn no_option(what: &std::ffi::OsStr) -> std::borrow::Cow<'_, std::ffi::OsStr> {
    if what.as_encoded_bytes().first() == Some(&b'-') { std::path::Path::new(".").join(what).into_os_string().into() } else { what.into() }
}

/// Shows `file` in the file manager (macOS, Linux): selected in Finder; on Linux, where
/// file managers differ in how they are asked, its folder is opened.
#[cfg(not(windows))]
pub fn reveal(file: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    return hand_over(opener().arg("-R").arg(no_option(file.as_os_str())));
    #[cfg(not(target_os = "macos"))]
    return open(folder_of(file));
}

/// The folder `file` is in, to open in the file manager (Linux): the one noobify runs
/// in for a bare name, which has no folder before it.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn folder_of(file: &std::path::Path) -> &std::path::Path {
    match file.parent() {
        Some(folder) if folder.as_os_str().is_empty() => std::path::Path::new("."),
        Some(folder) => folder,
        None => file,
    }
}

/// Explorer, by its full path in Windows' own folder. By its name alone it would be
/// looked for in noobify's folder first, where anything put beside noobify.exe under
/// that name would be run instead.
#[cfg(windows)]
fn explorer() -> std::path::PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let mut folder = [0u16; 260];
    let long = unsafe { windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW(folder.as_mut_ptr(), folder.len() as u32) } as usize;
    let folder = match folder.get(..long) {
        Some(folder) if long > 0 => std::ffi::OsString::from_wide(folder),
        _ => r"C:\Windows".into(),
    };
    std::path::Path::new(&folder).join("explorer.exe")
}

/// Opens a file or a folder with whatever Windows opens it with (Explorer, for a
/// folder), which keeps running after noobify closes. (Links go through
/// `remote::open_url`.)
#[cfg(windows)]
pub fn open(what: impl AsRef<std::ffi::OsStr>) -> std::io::Result<()> {
    outside(Command::new(explorer()).arg(what)).map(drop)
}

/// Shows `file` in Explorer, selected in its folder.
#[cfg(windows)]
pub fn reveal(file: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    outside(Command::new(explorer()).raw_arg(format!("/select,\"{}\"", file.display()))).map(drop)
}

/// Asks Wallpaper Engine for something by its own command line: `program` is its own, found
/// and checked where Steam has it, and nothing in between reads what it is given. It is a
/// window of the listener's, not a helper: it goes on after noobify closes. (Never in a test
/// run, which changes nobody's desktop: only said.)
pub fn ask_wallpaper_engine(program: &std::path::Path, args: &[std::ffi::OsString]) -> std::io::Result<()> {
    if cfg!(test) || crate::offscreen() {
        crate::trace("would ask Wallpaper Engine for a wallpaper");
        return Ok(());
    }
    outside(Command::new(program).args(args)).map(drop)
}

/// Ends a helper and everything it started. yt-dlp's program is a launcher that runs
/// the real yt-dlp as a second process: ending the launcher alone leaves that one
/// working, and holding open the pipe its output comes through, so whatever reads it
/// waits on, as if nothing had been ended.
pub fn kill(child: &mut Child) {
    // The helper first, so it starts nothing more; then what it had started, and what
    // those had, until none is left. (Ended the other way round, one it was starting
    // just then was missed, and held the pipe open for as long as it ran. Its own id is
    // not given to another process while `child` holds it, so what it started is still
    // known by it once it has ended. Ending is only begun by `kill`: it is waited for,
    // so nothing more is started after the look at what it started.)
    //
    // macOS, Linux: the helper is the head of a group of its own (`grouped`), ended
    // whole and at once: also when the helper itself has ended and what it started has
    // not (only a helper still running had its group ended, and one that ended first
    // left the rest running). Its id is its own, and its group's no one else's, until
    // it has been waited for; so it is looked at without waiting for it (`unwaited`),
    // and only then asked through `child`: still running, or ended and collected by
    // that very look (after which nothing of ours is left under the id). A `child`
    // collected some time ago is neither, and its id, which may be another helper's by
    // now, is left alone. (Between collecting it and ending its group the id is still
    // kept from everyone else by whatever is left of the group; with nothing left,
    // there is no group to end.)
    #[cfg(unix)]
    {
        // (Never 0 or 1, which as a group would be our own, or everyone.)
        let pid = child.id() as libc::pid_t;
        let its_own = pid > 1
            && unwaited(pid)
            && match child.try_wait() {
                Ok(None) => true,
                Ok(Some(_)) => !unwaited(pid),
                Err(_) => false,
            };
        if its_own {
            // SAFETY: a group's id above 1, that of a helper noobify started.
            unsafe { libc::kill(-pid, libc::SIGKILL) };
            // And again once the helper itself has ended: one it was starting just then
            // may not have been in the group yet (macOS), and was missed. By now it is,
            // and the helper starts nothing more. (Not waited for yet, so that the id,
            // and the group's, are still its own: with it collected above, there is
            // nothing to wait for.)
            if until_ended(pid) {
                // SAFETY: as above.
                unsafe { libc::kill(-pid, libc::SIGKILL) };
            }
        }
    }
    if child.kill().is_ok() {
        let _ = child.wait();
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess};
        // (`child` holds the helper open, so its id is no one else's while this runs.)
        let Some(begun) = begun(child.as_raw_handle() as _) else { return };
        let mut ended: Vec<(u32, u64)> = Vec::new();
        loop {
            let left: Vec<(u32, u64)> = descendants((child.id(), begun)).into_iter().filter(|one| !ended.contains(one)).collect();
            if left.is_empty() {
                break;
            }
            for (pid, at) in left {
                let process = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if !process.is_null() {
                    // (Still the one that was found, not a newcomer under its id.)
                    if self::begun(process) == Some(at) {
                        TerminateProcess(process, 1);
                    }
                    CloseHandle(process);
                }
                ended.push((pid, at));
            }
        }
    }
}

/// Waits for a process this one started to end, without collecting it: its id stays its
/// own. False if it is not ours to wait for (collected already).
#[cfg(unix)]
fn until_ended(pid: libc::pid_t) -> bool {
    loop {
        // SAFETY: `info` is the `siginfo_t` that `waitid` fills in, and nothing is read of it.
        let done = unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT) == 0
        };
        if done || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return done;
        }
    }
}

/// When a process began, in Windows' own count.
#[cfg(windows)]
fn begun(process: windows_sys::Win32::Foundation::HANDLE) -> Option<u64> {
    use windows_sys::Win32::Foundation::FILETIME;
    let none = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut at, mut ended, mut kernel, mut user) = (none, none, none, none);
    // SAFETY: four times to fill in, and nothing else is written.
    let told = unsafe { windows_sys::Win32::System::Threading::GetProcessTimes(process, &mut at, &mut ended, &mut kernel, &mut user) };
    (told != 0).then_some((at.dwHighDateTime as u64) << 32 | at.dwLowDateTime as u64)
}

/// Whether `pid` is a process this one started and has not waited for yet: running,
/// or ended and not collected. Asked without collecting it.
#[cfg(unix)]
fn unwaited(pid: libc::pid_t) -> bool {
    // SAFETY: `info` is the `siginfo_t` that `waitid` fills in, and nothing is read of it.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT) == 0
    }
}

/// Every process started by `root` (its id, and when it began), and by those, and so on.
#[cfg(windows)]
fn descendants(root: (u32, u64)) -> Vec<(u32, u64)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut all = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                all.push((entry.th32ProcessID, entry.th32ParentProcessID));
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
    }
    below(root, &all, |pid| unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let at = begun(process);
        CloseHandle(process);
        at
    })
}

/// Those of `all` (each an id, and the id of what started it) that come from `root`.
/// Windows gives an ended process's id to a new one, and what the ended one had started
/// still names it: a process older than its supposed parent is some other program's, and
/// is left alone, as is one whose beginning Windows won't tell.
#[cfg(any(windows, test))]
fn below(root: (u32, u64), all: &[(u32, u32)], begun: impl Fn(u32) -> Option<u64>) -> Vec<(u32, u64)> {
    let (mut found, mut parents) = (Vec::<(u32, u64)>::new(), vec![root]);
    while let Some((parent, since)) = parents.pop() {
        for &(pid, of) in all {
            if of != parent || pid == root.0 || found.iter().any(|one| one.0 == pid) {
                continue;
            }
            if let Some(at) = begun(pid).filter(|&at| at >= since) {
                found.push((pid, at));
                parents.push((pid, at));
            }
        }
    }
    found
}

/// The most a helper's answer is kept: a long playlist's listing is a few MB.
pub const MOST_SAID: u64 = 64 << 20;

/// What a helper says down `pipe` until it closes it, the first `most` bytes of it. The
/// rest is read and dropped: a helper whose pipe is full would wait for good.
pub fn read_most(mut pipe: impl std::io::Read, most: u64) -> Vec<u8> {
    use std::io::Read;
    let mut kept = Vec::new();
    let _ = pipe.by_ref().take(most).read_to_end(&mut kept);
    let _ = std::io::copy(&mut pipe, &mut std::io::sink());
    kept
}

/// Runs a helper to its end and gives what it said, as `Command::output` does, but
/// within `limit`: one that hangs (YouTube holding a request open without answering)
/// is ended, with everything it started, rather than waited on for good.
pub fn output_within(cmd: &mut Command, limit: std::time::Duration) -> std::io::Result<std::process::Output> {
    output_unless(cmd, limit, &|| false)
}

/// `output_within`, ended early too (with everything it started) once `stop` says so:
/// what it was asked for is no longer wanted, or may no longer be asked.
pub fn output_unless(cmd: &mut Command, limit: std::time::Duration, stop: &dyn Fn() -> bool) -> std::io::Result<std::process::Output> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::pool::spawn(move || {
            let _ = tx.send(pipe.map(|pipe| read_most(pipe, MOST_SAID)).unwrap_or_default());
        });
        rx
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let begun = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if begun.elapsed() > limit || stop() {
            kill(&mut child);
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    };
    // (Anything it started that is still about may hold its pipes: not waited on long.)
    let gather = |rx: std::sync::mpsc::Receiver<Vec<u8>>| rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or_default();
    let (stdout, stderr) = (gather(out), gather(err));
    match status {
        Some(status) => Ok(std::process::Output { status, stdout, stderr }),
        None => Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "took too long to answer")),
    }
}

/// A `cmd /C` line with no console window, standing in for a helper in tests. Without
/// this, Windows gives each one a window of its own when the tests have no console.
/// Passed through `raw_arg` under `/S /C` so double quotes inside `line` (such as a
/// quoted path) are not backslash-escaped by `Command::arg`, which `cmd` never unescapes.
#[cfg(all(test, windows))]
pub fn quiet_cmd(line: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new("cmd");
    cmd.args(["/S", "/C"]).raw_arg(format!("\"{line}\"")).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

/// A `sh -c` line, standing in for a helper in tests, started as a helper is (see
/// `grouped`).
#[cfg(all(test, not(windows)))]
pub fn quiet_cmd(line: &str) -> Command {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", line]);
    grouped(&mut cmd);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    // `cmd` starts `ping`, which holds the pipe as yt-dlp's real process does.
    #[cfg(windows)]
    fn holding() -> Command {
        quiet_cmd("ping -n 30 127.0.0.1")
    }

    // `sh` starts `sleep` (and stays, having more to do after it), which holds the pipe
    // as yt-dlp's real process does.
    #[cfg(not(windows))]
    fn holding() -> Command {
        quiet_cmd("sleep 30; true")
    }

    #[test]
    fn ending_a_helper_ends_what_it_started() {
        use std::io::Read;
        let mut child = holding().stdout(Stdio::piped()).spawn().unwrap();
        let mut pipe = child.stdout.take().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        kill(&mut child);
        let begun = Instant::now();
        let _ = pipe.read_to_end(&mut Vec::new());
        assert!(begun.elapsed() < Duration::from_secs(3), "the pipe stayed open {:?}", begun.elapsed());
    }

    /// A helper under an id that an ended program had: what that program started is not
    /// the helper's, nor is anything started by it in turn.
    #[test]
    fn what_an_earlier_program_under_the_same_id_started_is_not_the_helpers() {
        let began = |pid| match pid {
            10 => Some(100), // the helper
            11 => Some(101), // its own
            12 => Some(102), // and that one's
            20 => Some(50),  // left by an earlier 10
            21 => Some(150), // started by 20 since
            13 => Some(100), // the helper's, in the same tick
            _ => None,
        };
        let all = [(10, 1), (11, 10), (12, 11), (20, 10), (21, 20), (13, 10), (14, 10), (15, 14)];
        let mut found = below((10, 100), &all, began);
        found.sort();
        assert_eq!(found, [(11, 101), (12, 102), (13, 100)]);
    }

    /// Waited for without being collected: its id is still its own after, and once it has
    /// been collected there is nothing to wait for.
    #[cfg(unix)]
    #[test]
    fn a_helper_is_waited_for_without_its_id_being_let_go() {
        let mut child = quiet_cmd("exit 0").spawn().unwrap();
        let pid = child.id() as libc::pid_t;
        assert!(until_ended(pid) && unwaited(pid), "collected by the wait");
        assert!(until_ended(pid), "ended, and still there to be asked about");
        let _ = child.wait();
        assert!(!until_ended(pid) && !unwaited(pid));
    }

    /// Ended just as it starts what it runs (a moment later each time, to come upon
    /// that moment): what it was starting is ended too, never left holding the pipe.
    #[test]
    fn ending_a_helper_as_it_starts_ends_what_it_was_starting() {
        use std::io::Read;
        for wait in 0..40 {
            let mut child = holding().stdout(Stdio::piped()).spawn().unwrap();
            let mut pipe = child.stdout.take().unwrap();
            std::thread::sleep(Duration::from_millis(wait));
            kill(&mut child);
            let begun = Instant::now();
            let _ = pipe.read_to_end(&mut Vec::new());
            assert!(begun.elapsed() < Duration::from_secs(3), "the pipe stayed open {:?} (ended {wait} ms in)", begun.elapsed());
        }
    }

    // `sh` starts `sleep` and ends at once: `sleep` is left in its group, holding the pipe.
    #[cfg(unix)]
    fn leaving() -> Command {
        quiet_cmd("sleep 30 & exit 0")
    }

    /// A helper that has ended, but not what it started: ending it still ends the rest
    /// of its group. (It was only while the helper itself ran that its group was ended.)
    #[cfg(unix)]
    #[test]
    fn ending_a_helper_that_ended_first_ends_what_it_left_running() {
        use std::io::Read;
        let mut child = leaving().stdout(Stdio::piped()).spawn().unwrap();
        let pid = child.id() as libc::pid_t;
        let mut pipe = child.stdout.take().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(unwaited(pid) && watch::group_left(pid), "ended, not collected, and something of its group is left");
        kill(&mut child);
        let begun = Instant::now();
        let _ = pipe.read_to_end(&mut Vec::new());
        assert!(begun.elapsed() < Duration::from_secs(3), "what it left running held the pipe {:?}", begun.elapsed());
        // Collected by then: its id is no longer its own, and is not gone by again.
        assert!(!unwaited(pid));
        kill(&mut child);
        // One collected before it is ever ended: nothing is signalled under its id.
        let mut left = leaving().stdout(Stdio::piped()).spawn().unwrap();
        let mut held = left.stdout.take().unwrap();
        let _ = left.wait();
        assert!(!unwaited(left.id() as libc::pid_t));
        kill(&mut left);
        assert!(watch::group_left(left.id() as libc::pid_t), "a helper waited for long ago is not ended by its id");
        // (The watcher's way ends that one: see below.)
        watch::end(&[(left.id() as libc::pid_t, None)]);
        let _ = held.read_to_end(&mut Vec::new());
    }

    /// noobify gone, the watcher ends each helper's group though the helper itself has
    /// long ended (and been collected), as long as its id is no one else's by now; and
    /// an id told again is the new helper's, not passed over as known.
    #[cfg(unix)]
    #[test]
    fn the_watcher_ends_what_a_helper_that_ended_first_left_running() {
        use std::io::Read;
        let mut child = leaving().stdout(Stdio::piped()).spawn().unwrap();
        let pid = child.id() as libc::pid_t;
        let mut pipe = child.stdout.take().unwrap();
        let mut helpers = Vec::new();
        watch::told(&mut helpers, pid, watch::started(pid));
        let _ = child.wait();
        assert_eq!(watch::started(pid), None, "the helper itself is gone");
        assert!(watch::group_left(pid), "what it started is not");
        watch::end(&helpers);
        let begun = Instant::now();
        let _ = pipe.read_to_end(&mut Vec::new());
        assert!(begun.elapsed() < Duration::from_secs(3), "what it left running outlived noobify by {:?}", begun.elapsed());
        let gone = Instant::now();
        while watch::group_left(pid) && gone.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!watch::group_left(pid));

        // The helper itself, or no one, under its id: its group is ended. Another
        // process under it: that one's group is never ended in its place.
        assert!(watch::still_ours(Some(7), Some(7)) && watch::still_ours(Some(7), None) && watch::still_ours(None, None));
        assert!(!watch::still_ours(Some(7), Some(8)) && !watch::still_ours(None, Some(8)));
        // A helper still running stands in for the newcomer: known under its id as one
        // started at another time (or never looked at), it is left running.
        let mut other = holding().spawn().unwrap();
        let id = other.id() as libc::pid_t;
        let at = watch::started(id).expect("running");
        watch::end(&[(id, Some(at + 1)), (id, None)]);
        std::thread::sleep(Duration::from_millis(100));
        assert!(other.try_wait().unwrap().is_none() && watch::group_left(id), "another process's group was ended");
        // (As the helper it is, it is ended.)
        watch::end(&[(id, Some(at))]);
        let _ = other.wait();
        // An id told again takes the place of the one known under it, once.
        let mut helpers = vec![(100, Some(5)), (200, Some(6))];
        watch::told(&mut helpers, 100, Some(9));
        watch::told(&mut helpers, 100, Some(9));
        watch::told(&mut helpers, 300, None);
        watch::told(&mut helpers, 1, Some(1));
        watch::told(&mut helpers, 0, Some(1));
        assert_eq!(helpers, [(100, Some(9)), (200, Some(6)), (300, None)]);
    }

    /// The name the watcher's pipe goes by in a watcher started for a test (see below).
    #[cfg(unix)]
    const WATCHER: &str = "NOOBIFY_TEST_WATCHER";

    /// The watcher, in a process of its own for the test below, which starts this very
    /// test alone and says which pipe to watch. Run with the others it does nothing.
    #[cfg(unix)]
    #[test]
    fn the_watcher_runs_in_a_process_of_its_own() {
        if let Some(pipe) = std::env::var(WATCHER).ok().and_then(|pipe| pipe.parse().ok()) {
            watch::keep(pipe);
        }
    }

    /// noobify gone without a word (its end of the pipe closes, as when it crashes or
    /// is killed): the watcher ends the helper it was told of, and what that started.
    ///
    /// The watcher is a process started afresh (this test program, running the test
    /// above alone). noobify itself makes it as a copy of itself (`fork`) before it has
    /// a second thread; the tests run on many, and a copy made of them here went on to
    /// do what a copy of a program with many threads may not (it took memory, which
    /// another thread may have been holding the lock of as the copy was made, and
    /// would then wait for ever).
    #[cfg(unix)]
    #[test]
    fn helpers_end_once_noobify_is_gone() {
        use std::io::Read;
        use std::os::unix::process::CommandExt;
        let mut ends = [0 as libc::c_int; 2];
        assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0);
        for end in ends {
            unsafe { libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC) };
        }
        // The watcher, doing what `watch::begin` has its copy do: it keeps the end of
        // the pipe to read from, and noobify's end closes as it starts.
        let hears = ends[0];
        let mut watcher = Command::new(std::env::current_exe().unwrap());
        watcher.args(["--exact", "procs::tests::the_watcher_runs_in_a_process_of_its_own", "--test-threads=1", "--nocapture"]).env(WATCHER, hears.to_string());
        watcher.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // SAFETY: what runs between the fork and the program's start only changes a
        // flag of a pipe, which may be done there.
        unsafe {
            watcher.pre_exec(move || if libc::fcntl(hears, libc::F_SETFD, 0) == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) });
        }
        let mut watcher = watcher.spawn().unwrap();
        unsafe { libc::close(ends[0]) };
        let mut helper = holding();
        watch::tell(&mut helper, ends[1]);
        let mut child = helper.stdout(Stdio::piped()).spawn().unwrap();
        let mut pipe = child.stdout.take().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(child.try_wait().unwrap().is_none(), "the helper ended while noobify was still there");
        assert!(watcher.try_wait().unwrap().is_none(), "the watcher ended while noobify was still there");
        // noobify ends.
        unsafe { libc::close(ends[1]) };
        let begun = Instant::now();
        let _ = pipe.read_to_end(&mut Vec::new());
        assert!(begun.elapsed() < Duration::from_secs(5), "the helper outlived noobify by {:?}", begun.elapsed());
        let _ = child.wait();
        assert!(watcher.wait().unwrap().success(), "the watcher did not end as it does");
    }

    /// A file whose name starts with "-" is handed to the opener as a file, never as
    /// one of its options (macOS: `open -R -Z` ended with "invalid option -- Z"), and
    /// everything else goes as it is.
    #[cfg(not(windows))]
    #[test]
    fn a_name_starting_with_a_dash_is_no_option() {
        use std::ffi::OsStr;
        use std::path::Path;
        for (what, given) in [("-Z", "./-Z"), ("--help", "./--help"), ("-", "./-"), ("-songs/a.mp3", "./-songs/a.mp3")] {
            assert_eq!(no_option(OsStr::new(what)), OsStr::new(given), "{what}");
            // (The same file still.)
            assert_eq!(Path::new(given).components().next_back(), Path::new(what).components().next_back());
        }
        for same in ["/home/someone/-Z", "song.mp3", "./-Z", "Music/-Z", "https://noobify.xyz/", "https://example.com/-x", ""] {
            assert_eq!(no_option(OsStr::new(same)), OsStr::new(same), "{same}");
        }
        // What a file is shown in: its folder, which for a bare name is this one, and is
        // no option either.
        assert_eq!(folder_of(Path::new("-Z")), Path::new("."));
        assert_eq!(folder_of(Path::new("song.mp3")), Path::new("."));
        assert_eq!(folder_of(Path::new("/home/someone/Music/-Z")), Path::new("/home/someone/Music"));
        assert_eq!(no_option(folder_of(Path::new("-songs/a.mp3")).as_os_str()), OsStr::new("./-songs"));
        assert_eq!(folder_of(Path::new("/")), Path::new("/"));
    }

    #[test]
    fn a_helper_that_hangs_is_given_up_on() {
        let begun = Instant::now();
        let out = output_within(&mut holding(), Duration::from_secs(1));
        assert_eq!(out.map_err(|e| e.kind()).err(), Some(std::io::ErrorKind::TimedOut));
        assert!(begun.elapsed() < Duration::from_secs(4), "took {:?}", begun.elapsed());
        let said = output_within(&mut quiet_cmd("echo hi"), Duration::from_secs(10)).unwrap();
        assert!(said.status.success() && String::from_utf8_lossy(&said.stdout).contains("hi"));
    }

    /// A command line with a quoted path containing spaces runs as written on Windows
    /// too (`Command::arg` escapes quotes as `\"`, which `cmd` rejects as a bad path).
    #[test]
    fn quiet_cmd_keeps_quotes_in_a_command_line() {
        let dir = std::env::temp_dir().join(format!("nb procs space {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("note.txt");
        std::fs::write(&file, "quoted ok").unwrap();
        let line = format!("{} \"{}\"", if cfg!(windows) { "type" } else { "cat" }, file.display());
        let out = output_within(&mut quiet_cmd(&line), Duration::from_secs(10)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "quoted ok");
    }
}
