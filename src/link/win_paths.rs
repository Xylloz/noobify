//! Windows-only checks of playlist paths on other computers, mapped drives, and device names.
use super::*;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_PIPE_LISTENING, GetLastError, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_NOWAIT};

const ELSEWHERE: &[&str] = &[
    r"\\localhost\none\x.noobify", r"\\?\UNC\localhost\none\x.noobify", r"\\?\unc\localhost\none\x.noobify", r"//?/UNC/localhost/none/x.noobify",
    r"\\127.0.0.1\c$\x.noobify", r"\\[::1]\none\x.noobify", r"\\localhost@8123\DavWWWRoot\x.noobify", r"\\.\UNC\localhost\none\x.noobify",
    r"\\.\C:\x.noobify", r"\\.\NUL.noobify", r"\\.\pipe\x.noobify", r"\\?\GLOBALROOT\Device\Mup\localhost\none\x.noobify", r"\/localhost/none/x.noobify", r"/\localhost\none\x.noobify", r"\\\localhost\none\x.noobify",
    r"/\localhost/x.NOOBIFY", r"\\localhost\x.noobify", r"//localhost/x.noobify", r"\\?\UNC\localhost\x.noobify",
];
// Neither elsewhere by the letters nor a whole path: not a playlist file at all.
const NO_PATH: &[&str] = &[r"\??\UNC\localhost\none\x.noobify", r"C:x.noobify", r"\x.noobify", r" \\localhost\none\x.noobify", "\"\\\\localhost\\none\\x.noobify\"", "file:\\\\localhost\\none\\x.noobify", "file://localhost/none/x.noobify", "UNC\\localhost\\none\\x.noobify"];

#[test]
fn a_places_letters_tell_where_it_is() {
    for said in ELSEWHERE { assert!(elsewhere(said) && names_bundle(said) && bundle(said).is_none(), "{said}"); }
    for said in NO_PATH { assert!(bundle(said).is_none(), "{said}"); }
}

#[test]
fn local_drives_are_here_and_none_is_mapped() {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    for l in b'A'..=b'Z' {
        let d = l as char;
        let root: Vec<u16> = format!("{d}:\\").encode_utf16().chain([0]).collect();
        let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
        for said in [format!("{d}:\\a\\x.noobify"), format!("{}:/a/x.noobify", d.to_ascii_lowercase())] {
            assert_eq!(elsewhere(&said), kind == 4, "{said}");
            assert_eq!(bundle(&said).is_some(), kind != 4, "{said}");
        }
    }
    for odd in ["", ":", "C", "C:", "\u{e9}:\\x.noobify", "\u{1f3b5}:\\x.noobify"] { assert!(!elsewhere(odd), "{odd}"); }
}

#[test]
fn device_names_on_this_pc() {
    let dir = std::env::temp_dir().join(format!("noobify-win-dev-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let look = crate::bundle::look("Test", &[Track { uri: "youtube:dQw4w9WgXcQ".into(), name: "A".into(), artists: "B".into(), ..Default::default() }], |_| None, |_| true).unwrap();
    for name in ["CON.noobify", "NUL.noobify", "COM1.noobify", "x.noobify:s.noobify"] {
        let path = dir.join(name);
        assert!(!crate::bundle::is_one(&path), "{name}");
        let opened = crate::bundle::open_file(&path).unwrap_err();
        assert!(opened.said().contains("invalid file name"), "{name}: {}", opened.said());
        let saved = crate::bundle::save(&look, &path, None, |_| true).unwrap_err();
        assert!(saved.said().contains("invalid file name"), "{name}: {}", saved.said());
    }
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(left.is_empty(), "saving a reserved name or stream left files behind: {left:?}");
}

/// A pipe of this test's own, that knows whether anyone came to it.
struct Pipe(windows_sys::Win32::Foundation::HANDLE);
impl Pipe {
    fn new(name: &str) -> Pipe {
        let wide: Vec<u16> = std::ffi::OsStr::new(&format!(r"\\.\pipe\{name}")).encode_wide().chain([0]).collect();
        let h = unsafe { CreateNamedPipeW(wide.as_ptr(), PIPE_ACCESS_DUPLEX, PIPE_NOWAIT, 1, 64, 64, 0, std::ptr::null()) };
        assert!(h != INVALID_HANDLE_VALUE);
        unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) };
        Pipe(h)
    }
    fn touched(&self) -> bool {
        let r = unsafe { ConnectNamedPipe(self.0, std::ptr::null_mut()) };
        r == 0 && unsafe { GetLastError() } != ERROR_PIPE_LISTENING
    }
}
impl Drop for Pipe { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }

#[test]
fn nothing_is_asked_of_the_other_computer() {
    let _turn = BUNDLES_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let name = format!("noobify-path-test-{}.noobify", std::process::id());
    for at in [r"\\localhost\pipe\", r"\\?\UNC\localhost\pipe\", r"\\.\pipe\", "//localhost/pipe/"] {
        let said = format!("{at}{name}");
        let pipe = Pipe::new(&name);
        assert_eq!(bundle(&said), None);
        take_bundles();
        open(&said);
        let took = take_bundles();
        assert_eq!(took, vec![Err(COPY_FIRST)], "{said}");
        let [parcels, refused, other] = bundles_among(vec![std::path::PathBuf::from(&said)]);
        assert!(parcels.is_empty() && refused.len() == 1 && other.is_empty(), "{said}");
        assert!(!pipe.touched(), "{said} was asked after");
        // Verify the pipe itself detects a real open so the assertion above is meaningful.
        let opened = std::fs::File::open(&said);
        assert!(pipe.touched(), "the pipe does not notice: {said} {opened:?}");
    }
}
