//! noobify's helper programs (yt-dlp, ffmpeg, Deno) are part of noobify. They run in
//! a Windows job with it, so they close with it, even when it crashes or is ended
//! from Task Manager, instead of carrying on alone and counting as something else.
//! What is meant to outlive noobify (the browser, Explorer, an update's setup, the
//! noobify started after one) is started outside the job, with `outside`.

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
