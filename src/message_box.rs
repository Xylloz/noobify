//! The message boxes noobify shows when it has no window to say something in: the one
//! place that calls Windows' own (the `raw-message-box` rule of
//! scripts/check-invariants.mjs keeps it so).
//!
//! A run started with `--offscreen` or `--bench` never shows one: nobody is there to
//! close it, and the run would wait for ever. What it would have said goes to stderr,
//! and a question is answered "no". That holds in a public build too. It acts on no
//! other test switch (see `args`), so the switch is read here as it was typed.

use std::ffi::OsString;
use std::sync::OnceLock;

/// Whether this run was started to be looked at by nobody.
pub fn quiet() -> bool {
    static QUIET: OnceLock<bool> = OnceLock::new();
    *QUIET.get_or_init(|| cfg!(test) || asks_quiet(std::env::args_os()))
}

/// Whether the command line `args` (the program's path first) asks for no message boxes.
/// (As the system gives it: a word in it that is no text would stop `std::env::args`,
/// and this is asked while a crash is being told of.)
fn asks_quiet(args: impl Iterator<Item = OsString>) -> bool {
    args.skip(1).any(|a| a == "--offscreen" || a == "--bench")
}

/// Says `text` in a box with one button.
pub fn alert(text: &str) {
    said(quiet(), text, false);
}

/// A yes-or-no question, for before there is a window.
pub fn ask(text: &str) -> bool {
    said(quiet(), text, true)
}

/// Says `text`, which is no error, in a box with one button.
pub fn tell(text: &str) {
    if quiet() {
        eprintln!("noobify: {text}");
    } else {
        told(text);
    }
}

/// What was said to a crash report. (Off Windows nothing is asked.)
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Send,
    /// Not this one, and not to be asked about it again.
    Never,
    /// Nothing: the box closed, or there was none to ask in.
    Later,
}

/// Says that noobify crashed and asks whether to send `report`, all of which can be read
/// and copied there. Windows alone has a box to ask in: elsewhere it goes to stderr, and
/// the next start asks.
pub fn crash(report: &str) -> Answer {
    if quiet() {
        eprintln!("noobify crashed and has to close.\n{report}");
        return Answer::Later;
    }
    asked_of_crash(report)
}

/// Shows `text`, or with `quiet` writes it to stderr. True only when Yes was clicked.
fn said(quiet: bool, text: &str, question: bool) -> bool {
    if quiet {
        eprintln!("noobify: {text}");
        return false;
    }
    shown(text, question)
}

#[cfg(windows)]
fn shown(text: &str, question: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_YESNO};
    message(text, if question { MB_YESNO | MB_ICONWARNING } else { MB_OK | MB_ICONERROR }) == IDYES
}

#[cfg(windows)]
fn told(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK};
    message(text, MB_OK | MB_ICONINFORMATION);
}

/// Text as Windows takes it, ending in a zero.
#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(windows)]
fn message(text: &str, kind: u32) -> i32 {
    let (text, title) = (wide(text), wide("noobify"));
    // SAFETY: both strings end in a zero and outlive the call.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), kind) }
}

/// The crash's box, on a thread of its own: on the crashed one, showing it would let the
/// broken window's messages in. With no such box (its part of Windows not found), a plain
/// one asks the same, with the whole report in it.
#[cfg(windows)]
fn asked_of_crash(report: &str) -> Answer {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_DEFBUTTON2, MB_ICONERROR, MB_YESNO};
    let report = report.to_owned();
    let asked = std::thread::Builder::new().name("crash-box".into()).spawn(move || {
        crash_box::ask(&report).unwrap_or_else(|| {
            let text = format!("noobify crashed and has to close.\n\nSend this anonymous crash report to noobify's developer?\n\n{report}");
            // (No is what Enter says.)
            plain_answer(message(&text, MB_YESNO | MB_ICONERROR | MB_DEFBUTTON2))
        })
    });
    asked.ok().and_then(|t| t.join().ok()).unwrap_or(Answer::Later)
}

/// What the plain box's answer means: Yes, No, or (0) that it could not be shown, which
/// is nobody's "no": the next start asks.
#[cfg(any(windows, test))]
fn plain_answer(pressed: i32) -> Answer {
    // (IDYES and IDNO, as numbers so that every system's tests can ask this.)
    match pressed {
        6 => Answer::Send,
        7 => Answer::Never,
        _ => Answer::Later,
    }
}

/// Windows' own task dialog: buttons with words of ours, and details that fold out.
///
/// It is only in version 6 of the common controls, which a program gets by asking for it.
/// Linked to as usual, noobify would not even start where that isn't answered; so it is
/// looked up when needed, under the request Windows' own shell32.dll carries.
#[cfg(windows)]
mod crash_box {
    use super::{Answer, wide};
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{GlobalFree, HWND, INVALID_HANDLE_VALUE, LPARAM, S_FALSE, S_OK, WPARAM};
    use windows_sys::Win32::System::ApplicationInstallationAndServicing::{ACTCTXW, ActivateActCtx, CreateActCtxW, DeactivateActCtx, ReleaseActCtx};
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows_sys::Win32::UI::Controls::{TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_ERROR_ICON, TDE_FOOTER, TDF_ALLOW_DIALOG_CANCELLATION, TDF_SIZE_TO_CONTENT, TDM_SET_ELEMENT_TEXT, TDN_BUTTON_CLICKED};
    use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
    use windows_sys::core::{BOOL, HRESULT};

    const SEND: i32 = 1001;
    const COPY: i32 = 1002;
    const NEVER: i32 = 1003;
    type Indirect = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;

    /// The common controls' version 6 asked for on this thread, until dropped.
    struct Six {
        context: windows_sys::Win32::Foundation::HANDLE,
        cookie: usize,
    }

    impl Six {
        fn new() -> Option<Six> {
            const RESOURCE_NAME_VALID: u32 = 0x8;
            const ASSEMBLY_DIRECTORY_VALID: u32 = 0x4;
            let mut folder = vec![0u16; 1024];
            // SAFETY: a buffer of the length said.
            let len = unsafe { GetSystemDirectoryW(folder.as_mut_ptr(), folder.len() as u32) } as usize;
            if len == 0 || len >= folder.len() {
                return None;
            }
            folder.truncate(len);
            let shell: Vec<u16> = folder.iter().copied().chain(wide("\\shell32.dll")).collect();
            folder.push(0);
            let asks = ACTCTXW {
                cbSize: size_of::<ACTCTXW>() as u32,
                dwFlags: RESOURCE_NAME_VALID | ASSEMBLY_DIRECTORY_VALID,
                lpSource: shell.as_ptr(),
                lpAssemblyDirectory: folder.as_ptr(),
                // (Its manifest's number there.)
                lpResourceName: 124 as *const u16,
                ..Default::default()
            };
            // SAFETY: the strings end in a zero and outlive the call.
            let context = unsafe { CreateActCtxW(&asks) };
            if context == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut cookie = 0;
            // SAFETY: a context just made, given back if it can't be used.
            unsafe {
                if ActivateActCtx(context, &mut cookie) == 0 {
                    ReleaseActCtx(context);
                    return None;
                }
            }
            Some(Six { context, cookie })
        }
    }

    impl Drop for Six {
        fn drop(&mut self) {
            // SAFETY: what `new` made and activated, on the same thread.
            unsafe {
                DeactivateActCtx(0, self.cookie);
                ReleaseActCtx(self.context);
            }
        }
    }

    /// Asks. `None` when this box can't be shown.
    pub fn ask(report: &str) -> Option<Answer> {
        let _six = Six::new()?;
        // SAFETY: a name ending in a zero; the library stays loaded.
        let show = unsafe {
            let library = LoadLibraryW(wide("comctl32.dll").as_ptr());
            if library.is_null() {
                return None;
            }
            let found = GetProcAddress(library, c"TaskDialogIndirect".as_ptr().cast())?;
            // SAFETY: that function's own shape (commctrl.h).
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Indirect>(found)
        };
        let report = wide(&report.replace('\n', "\r\n"));
        let words = [
            "noobify",
            "noobify crashed and has to close",
            "You can send an anonymous report of it to noobify's developer. No songs, searches, playlists, files or accounts are in it.",
            "View details",
            "Hide details",
            "Nothing is sent unless you click Send.",
            "Send anonymous crash report",
            "Copy details",
            "Don't send",
        ]
        .map(wide);
        let buttons = [(SEND, 6), (COPY, 7), (NEVER, 8)].map(|(id, at)| TASKDIALOG_BUTTON { nButtonID: id, pszButtonText: words[at].as_ptr() });
        let asks = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT,
            pszWindowTitle: words[0].as_ptr(),
            Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: TD_ERROR_ICON },
            pszMainInstruction: words[1].as_ptr(),
            pszContent: words[2].as_ptr(),
            cButtons: buttons.len() as u32,
            pButtons: buttons.as_ptr(),
            // (A key pressed without looking sends nothing.)
            nDefaultButton: NEVER,
            pszExpandedInformation: report.as_ptr(),
            pszCollapsedControlText: words[3].as_ptr(),
            pszExpandedControlText: words[4].as_ptr(),
            pszFooter: words[5].as_ptr(),
            pfCallback: Some(clicked),
            lpCallbackData: (&raw const report) as isize,
            ..Default::default()
        };
        let mut pressed = 0;
        // SAFETY: everything `asks` points at outlives the call, which ends with the box.
        if unsafe { show(&asks, &mut pressed, null_mut(), null_mut()) } != S_OK {
            return None;
        }
        Some(match pressed {
            SEND => Answer::Send,
            NEVER => Answer::Never,
            _ => Answer::Later,
        })
    }

    /// A button was pressed: Copy details copies, says so, and leaves the box open.
    unsafe extern "system" fn clicked(hwnd: HWND, what: u32, button: WPARAM, _: LPARAM, report: isize) -> HRESULT {
        if what != TDN_BUTTON_CLICKED as u32 || button != COPY as usize {
            return S_OK;
        }
        // SAFETY: `lpCallbackData`, the report `ask` holds while the box is open.
        let copied = copy(hwnd, unsafe { &*(report as *const Vec<u16>) });
        let said = wide(if copied { "Copied." } else { "Couldn't copy: something else is using the clipboard." });
        // SAFETY: the box is open, and copies the words before this returns.
        unsafe { SendMessageW(hwnd, TDM_SET_ELEMENT_TEXT as u32, TDE_FOOTER as usize, said.as_ptr() as isize) };
        S_FALSE
    }

    /// Puts `text` (ending in a zero) on the clipboard.
    fn copy(hwnd: HWND, text: &[u16]) -> bool {
        const UNICODE_TEXT: u32 = 13;
        // SAFETY: a block as large as what is copied into it, freed unless Windows took it.
        unsafe {
            if OpenClipboard(hwnd) == 0 {
                return false;
            }
            let block = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text));
            let room = if block.is_null() { null_mut() } else { GlobalLock(block) };
            let mut taken = false;
            if !room.is_null() {
                std::ptr::copy_nonoverlapping(text.as_ptr(), room.cast(), text.len());
                GlobalUnlock(block);
                EmptyClipboard();
                taken = !SetClipboardData(UNICODE_TEXT, block).is_null();
            }
            if !taken && !block.is_null() {
                GlobalFree(block);
            }
            CloseClipboard();
            taken
        }
    }
}

/// macOS, Linux: on stderr only (a terminal, a log). A box there would mean starting
/// another program (osascript, zenity, kdialog), and every program noobify starts is
/// held to the no-popup check (scripts/check-no-popup.mjs), which is given no exception
/// for it. A question is taken as "no".
#[cfg(not(windows))]
fn shown(text: &str, _question: bool) -> bool {
    eprintln!("noobify: {text}");
    false
}

#[cfg(not(windows))]
fn told(text: &str) {
    eprintln!("noobify: {text}");
}

#[cfg(not(windows))]
fn asked_of_crash(report: &str) -> Answer {
    eprintln!("noobify crashed and has to close.\n{report}");
    Answer::Later
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(args: &[&str]) -> impl Iterator<Item = OsString> {
        args.iter().map(OsString::from).collect::<Vec<_>>().into_iter()
    }

    #[test]
    fn a_run_nobody_watches_shows_no_message_box() {
        assert!(asks_quiet(line(&["noobify.exe", "--offscreen"])));
        assert!(asks_quiet(line(&["noobify.exe", "--demo", "--bench"])));
        assert!(!asks_quiet(line(&["noobify.exe"])));
        assert!(!asks_quiet(line(&["noobify.exe", "--open", "noobify://along?d=offscreen"])));
        // (The program's own path is no switch.)
        assert!(!asks_quiet(line(&["--offscreen"])));
        // A word that is no text stops nothing.
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let odd = OsString::from_vec(vec![0xff, 0xfe]);
            assert!(asks_quiet(["noobify".into(), odd, "--bench".into()].into_iter()));
        }
        // A question nobody can answer is a "no", so nothing is closed over it.
        assert!(!said(true, "Close it and start noobify again?", true));
        assert!(!said(true, "noobify could not open its window", false));
        // Nor is a crash report sent, or put away, by nobody.
        assert_eq!(crash("report"), Answer::Later);
    }

    /// Only a click on No puts a crash away: a box that could not be shown does not.
    #[test]
    fn a_box_that_was_not_shown_answers_nothing() {
        assert_eq!([6, 7, 0, 2].map(plain_answer), [Answer::Send, Answer::Never, Answer::Later, Answer::Later]);
        #[cfg(windows)]
        assert_eq!((windows_sys::Win32::UI::WindowsAndMessaging::IDYES, windows_sys::Win32::UI::WindowsAndMessaging::IDNO), (6, 7));
    }

    /// The switch is read as typed, not through `args::all`, which a public build
    /// empties of it; and nothing else in the app shows a box.
    #[test]
    fn a_public_build_is_quiet_too_and_no_box_goes_round_this() {
        let here = include_str!("message_box.rs");
        assert!(here.contains("asks_quiet(std::env::args_os())"));
        let main = include_str!("main.rs");
        assert!(!main.contains(concat!("MessageBox", "W")), "main.rs shows a box of its own");
        assert!(include_str!("views/parcel.rs").contains("message_box::quiet()"), "the replace question is shown to nobody");
    }
}
