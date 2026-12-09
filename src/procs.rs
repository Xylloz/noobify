//! noobify's helper programs (yt-dlp, ffmpeg, Deno) are part of noobify. They run in
//! a Windows job with it, so they close with it, even when it crashes or is ended
//! from Task Manager, instead of carrying on alone and counting as something else.
//! What is meant to outlive noobify (the browser, Explorer, an update's setup, the
//! noobify started after one) is started outside the job, with `outside`.
//!
//! macOS and Linux have no such job: there each helper is started as a group of its own
//! (`grouped`), and ending it ends its whole group.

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
