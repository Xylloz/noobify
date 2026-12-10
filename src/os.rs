//! What this computer and its system are called, to whoever is sitting at it: "this
//! PC" on Windows, "this Mac" on macOS, "this computer" on Linux. Every sentence that
//! names the machine takes the words from here, so a Mac is never called a PC and
//! Linux is never called Windows.
//!
//! The macros give the words as part of a string known when built (`concat!`, a
//! `const`, the text of a `format!`); `words` gives every system's, which the tests
//! hold the macros and the sentences to (this copy only ever says its own).

/// The systems noobify runs on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

/// The one this copy was built for.
pub const HERE: Os = if cfg!(windows) {
    Os::Windows
} else if cfg!(target_os = "macos") {
    Os::Mac
} else {
    Os::Linux
};

/// A system's words for itself and the machine it runs.
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Words {
    /// "this PC", in the middle of a sentence.
    pub this: &'static str,
    /// "This PC", at the start of one.
    pub this_cap: &'static str,
    /// "your PC".
    pub your: &'static str,
    /// The system by name, as in "left free for Windows": "Windows", "macOS", and
    /// "the system" on Linux, which goes by many names.
    pub system: &'static str,
    /// Whose something of the system's is, as in "Windows' sound settings".
    pub systems: &'static str,
}

#[cfg(test)]
pub const fn words(os: Os) -> Words {
    match os {
        Os::Windows => Words { this: "this PC", this_cap: "This PC", your: "your PC", system: "Windows", systems: "Windows'" },
        Os::Mac => Words { this: "this Mac", this_cap: "This Mac", your: "your Mac", system: "macOS", systems: "macOS's" },
        Os::Linux => Words { this: "this computer", this_cap: "This computer", your: "your computer", system: "the system", systems: "the system's" },
    }
}

/// "this PC" ("this Mac", "this computer"), in a string known when built.
#[cfg(windows)]
macro_rules! this_pc {
    () => {
        "this PC"
    };
}
#[cfg(target_os = "macos")]
macro_rules! this_pc {
    () => {
        "this Mac"
    };
}
#[cfg(not(any(windows, target_os = "macos")))]
macro_rules! this_pc {
    () => {
        "this computer"
    };
}
pub(crate) use this_pc;

/// "This PC" ("This Mac", "This computer"), at the start of a sentence.
#[cfg(windows)]
macro_rules! this_pc_cap {
    () => {
        "This PC"
    };
}
#[cfg(target_os = "macos")]
macro_rules! this_pc_cap {
    () => {
        "This Mac"
    };
}
#[cfg(not(any(windows, target_os = "macos")))]
macro_rules! this_pc_cap {
    () => {
        "This computer"
    };
}
pub(crate) use this_pc_cap;

/// "your PC" ("your Mac", "your computer").
#[cfg(windows)]
macro_rules! your_pc {
    () => {
        "your PC"
    };
}
#[cfg(target_os = "macos")]
macro_rules! your_pc {
    () => {
        "your Mac"
    };
}
#[cfg(not(any(windows, target_os = "macos")))]
macro_rules! your_pc {
    () => {
        "your computer"
    };
}
pub(crate) use your_pc;

/// "Windows" ("macOS", "the system").
#[cfg(windows)]
macro_rules! system {
    () => {
        "Windows"
    };
}
#[cfg(target_os = "macos")]
macro_rules! system {
    () => {
        "macOS"
    };
}
#[cfg(not(any(windows, target_os = "macos")))]
macro_rules! system {
    () => {
        "the system"
    };
}
pub(crate) use system;

/// "Windows'" ("macOS's", "the system's").
#[cfg(windows)]
macro_rules! systems {
    () => {
        "Windows'"
    };
}
#[cfg(target_os = "macos")]
macro_rules! systems {
    () => {
        "macOS's"
    };
}
#[cfg(not(any(windows, target_os = "macos")))]
macro_rules! systems {
    () => {
        "the system's"
    };
}
pub(crate) use systems;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_calls_the_machine_by_its_own_name() {
        let w = words(Os::Windows);
        assert_eq!((w.this, w.this_cap, w.your, w.system, w.systems), ("this PC", "This PC", "your PC", "Windows", "Windows'"));
        let m = words(Os::Mac);
        assert_eq!((m.this, m.this_cap, m.your, m.system, m.systems), ("this Mac", "This Mac", "your Mac", "macOS", "macOS's"));
        let l = words(Os::Linux);
        assert_eq!((l.this, l.this_cap, l.your, l.system, l.systems), ("this computer", "This computer", "your computer", "the system", "the system's"));
        // A Mac or Linux is never called a PC, nor by Windows' name.
        for os in [Os::Mac, Os::Linux] {
            let w = words(os);
            for said in [w.this, w.this_cap, w.your, w.system, w.systems] {
                assert!(!said.contains("PC") && !said.contains("Windows"), "{os:?}: {said}");
            }
        }
    }

    #[test]
    fn the_built_in_words_are_this_systems() {
        let w = words(HERE);
        assert_eq!((this_pc!(), this_pc_cap!(), your_pc!(), system!(), systems!()), (w.this, w.this_cap, w.your, w.system, w.systems));
        assert_eq!(HERE, if cfg!(windows) { Os::Windows } else if cfg!(target_os = "macos") { Os::Mac } else { Os::Linux });
        // In a sentence put together when built, as the views do.
        assert_eq!(concat!("On ", this_pc!()), format!("On {}", w.this));
    }

    /// The files whose words a listener reads name the machine through this module:
    /// none says "this PC" or "your PC" outright, which a Mac or Linux would then be
    /// told too. (Lines of comment aside, and what is said of someone else's machine.)
    #[test]
    fn no_sentence_names_the_machine_outright() {
        let files: [(&str, &str); 17] = [
            ("art.rs", include_str!("art.rs")),
            ("artists.rs", include_str!("artists.rs")),
            ("downloads.rs", include_str!("downloads.rs")),
            ("export.rs", include_str!("export.rs")),
            ("keys.rs", include_str!("keys.rs")),
            ("limits.rs", include_str!("limits.rs")),
            ("main.rs", include_str!("main.rs")),
            ("net.rs", include_str!("net.rs")),
            ("player.rs", include_str!("player.rs")),
            ("said.rs", include_str!("said.rs")),
            ("settings.rs", include_str!("settings.rs")),
            ("share.rs", include_str!("share.rs")),
            ("tour.rs", include_str!("tour.rs")),
            ("views.rs", include_str!("views.rs")),
            ("welcome.rs", include_str!("welcome.rs")),
            ("youtube.rs", include_str!("youtube.rs")),
            ("cards.rs", include_str!("cards.rs")),
        ];
        for (name, code) in files {
            // (A Windows checkout's lines end in CRLF.)
            let code = code.replace("\r\n", "\n");
            for (n, line) in code.lines().enumerate() {
                let said = line.trim_start();
                if said.starts_with("//") {
                    continue;
                }
                let said = said.split(" // ").next().unwrap_or(said);
                for outright in ["this PC", "This PC", "your PC"] {
                    assert!(!said.contains(outright), "{name}:{}: says \u{201c}{outright}\u{201d} outright: use os::this_pc!() and its kin\n{line}", n + 1);
                }
            }
        }
    }
}
