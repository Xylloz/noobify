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

    /// When the process `pid` started, as the system counts it: what tells it from a
    /// later process given the same id. `None` once it is gone.
    fn started(pid: libc::pid_t) -> Option<u64> {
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
    /// closes ends every one of them that is still the process it was, with its group.
    /// Never returns.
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
        let mut helpers: Vec<(libc::pid_t, u64)> = Vec::new();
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
                if pid > 1
                    && !helpers.iter().any(|(known, _)| *known == pid)
                    && let Some(at) = started(pid)
                {
                    helpers.push((pid, at));
                }
            }
            buf.copy_within(whole..have, 0);
            have -= whole;
            // (Those that have ended are forgotten now and then.)
            if helpers.len() > 64 {
                helpers.retain(|(pid, at)| started(*pid) == Some(*at));
            }
        }
        for (pid, at) in helpers {
            if started(pid) == Some(at) {
                // SAFETY: a group's id above 1, that of a helper noobify started.
                unsafe { libc::kill(-pid, libc::SIGKILL) };
            }
        }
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
    hand_over(opener().arg(what))
}

/// Shows `file` in the file manager (macOS, Linux): selected in Finder; on Linux, where
/// file managers differ in how they are asked, its folder is opened.
#[cfg(not(windows))]
pub fn reveal(file: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    return hand_over(opener().arg("-R").arg(file));
    #[cfg(not(target_os = "macos"))]
    return open(file.parent().unwrap_or(file));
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
    // whole and at once. (Only while the helper has not been waited for: until then its
    // id, and so its group's, can be no one else's.)
    #[cfg(unix)]
    if let Ok(None) = child.try_wait() {
        // (Never 0 or 1, which as a group would be our own, or everyone.)
        let pid = child.id() as libc::pid_t;
        if pid > 1 {
            unsafe { libc::kill(-pid, libc::SIGKILL) };
        }
    }
    if child.kill().is_ok() {
        let _ = child.wait();
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
        let mut ended: Vec<u32> = Vec::new();
        loop {
            let left: Vec<u32> = descendants(child.id()).into_iter().filter(|pid| !ended.contains(pid)).collect();
            if left.is_empty() {
                break;
            }
            for pid in left {
                let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
                if !process.is_null() {
                    TerminateProcess(process, 1);
                    CloseHandle(process);
                }
                ended.push(pid);
            }
        }
    }
}

/// Every process started by `root`, and by those, and so on.
#[cfg(windows)]
fn descendants(root: u32) -> Vec<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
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
    let (mut found, mut parents) = (Vec::new(), vec![root]);
    while let Some(parent) = parents.pop() {
        for &(pid, of) in &all {
            if of == parent && pid != root && !found.contains(&pid) {
                found.push(pid);
                parents.push(pid);
            }
        }
    }
    found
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
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            let _ = tx.send(bytes);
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
#[cfg(all(test, windows))]
pub fn quiet_cmd(line: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new("cmd");
    cmd.args(["/C", line]).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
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

    /// noobify gone without a word (its end of the pipe closes, as when it crashes or
    /// is killed): the watcher ends the helper it was told of, and what that started.
    #[cfg(unix)]
    #[test]
    fn helpers_end_once_noobify_is_gone() {
        use std::io::Read;
        let mut ends = [0 as libc::c_int; 2];
        assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0);
        for end in ends {
            unsafe { libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC) };
        }
        // The watcher, as `watch::begin` starts it.
        let watcher = unsafe { libc::fork() };
        assert!(watcher >= 0);
        if watcher == 0 {
            watch::keep(ends[0]);
        }
        unsafe { libc::close(ends[0]) };
        let mut helper = holding();
        watch::tell(&mut helper, ends[1]);
        let mut child = helper.stdout(Stdio::piped()).spawn().unwrap();
        let mut pipe = child.stdout.take().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(child.try_wait().unwrap().is_none(), "the helper ended while noobify was still there");
        // noobify ends.
        unsafe { libc::close(ends[1]) };
        let begun = Instant::now();
        let _ = pipe.read_to_end(&mut Vec::new());
        assert!(begun.elapsed() < Duration::from_secs(5), "the helper outlived noobify by {:?}", begun.elapsed());
        let _ = child.wait();
        let mut status = 0;
        unsafe { libc::waitpid(watcher, &mut status, 0) };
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
}
