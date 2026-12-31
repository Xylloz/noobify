//! A playlist as one file, for a friend: made from Share, and opened by dropping it on
//! the window or by a double-click on it (see `bundle`). The dialog that says what goes
//! in and how large it is, and the strip with how far it is and its Cancel.

use super::*;
use crate::bundle::{self, Fault, Look};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// What both sides of a job see: how far it is, and whether it is to stop.
#[derive(Default)]
pub(crate) struct Going {
    done: AtomicU64,
    of: AtomicU64,
    stop: AtomicBool,
    /// noobify is closing: what Cancel no longer stops stops too.
    shut: AtomicBool,
    /// It has ended, and nothing of it is left but what is whole.
    over: AtomicBool,
}

impl Going {
    /// `done` so far; whether to go on.
    fn at(&self, done: u64) -> bool {
        self.done.store(done, Ordering::Relaxed);
        !self.stop.load(Ordering::Relaxed)
    }
}

/// The job that is writing now, for `closing`.
static WRITING: std::sync::Mutex<std::sync::Weak<Going>> = std::sync::Mutex::new(std::sync::Weak::new());

/// A job that writes, from its start until this is gone: however it ends.
struct Writing(Arc<Going>);

impl Writing {
    fn new(going: &Arc<Going>) -> Writing {
        *WRITING.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(going);
        Writing(going.clone())
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        self.0.over.store(true, Ordering::Relaxed);
    }
}

/// noobify is closing: a job that writes is told to stop, and has a moment to take away
/// what it had begun.
pub(crate) fn closing() {
    let Some(going) = WRITING.lock().unwrap_or_else(|e| e.into_inner()).upgrade() else { return };
    going.shut.store(true, Ordering::Relaxed);
    going.stop.store(true, Ordering::Relaxed);
    let asked = std::time::Instant::now();
    while !going.over.load(Ordering::Relaxed) && asked.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `at` with a playlist file's ending, and whether it had to be put there.
fn ended(at: PathBuf) -> (PathBuf, bool) {
    if at.extension().is_some_and(|x| x.eq_ignore_ascii_case(bundle::EXT)) {
        return (at, false);
    }
    // (Letters the system has and people don't write stay as they are.)
    let mut name = at.into_os_string();
    name.push(".");
    name.push(bundle::EXT);
    (name.into(), true)
}

/// The one job at a time: making a file, or opening some.
#[derive(Default)]
pub(crate) enum Parcel {
    #[default]
    None,
    /// Going through the list's files, for the dialog (done and of: songs).
    Looking(String, Arc<Going>),
    /// What would go in, asked about.
    Ask(Box<Look>, String),
    /// The save dialog is open.
    Picking,
    /// Being made, or opened (done and of: bytes). The words: what it is.
    Working(&'static str, String, Arc<Going>),
}

/// What a job sends back.
pub(crate) enum Parcelled {
    Looked(Arc<Going>, Result<Look, Fault>),
    /// The place was picked: it is being made there.
    Making(String, Arc<Going>),
    /// Made at this place, not made, or no place picked.
    Made(Result<PathBuf, Option<Fault>>),
    Opening(String, Arc<Going>),
    Opened(Vec<Result<crate::export::ImportedPlaylist, String>>),
}

const BUSY: &str = "A playlist file is being made or opened already. Finish or cancel it first.";

impl App {
    /// The page's list as one file: its files are looked at first.
    pub(super) fn parcel_ask(&mut self, ctx: &egui::Context) {
        if !matches!(self.parcel, Parcel::None) {
            self.toast = Some((std::time::Instant::now(), BUSY.into()));
            return;
        }
        let title = self.page.title.trim_matches('"').trim().to_owned();
        let tracks = self.page.tracks.clone();
        let going = Arc::new(Going::default());
        going.of.store(tracks.len() as u64, Ordering::Relaxed);
        self.parcel = Parcel::Looking(title.clone(), going.clone());
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let look = bundle::look(&title, &tracks, bundle::own, |n| going.at(n as u64));
            let _ = tx.send(crate::Msg::Parcel(Parcelled::Looked(going, look)));
            wake.request_repaint();
        });
    }

    /// Opens the playlist files at `paths`, one after another.
    pub(crate) fn parcel_open(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if !matches!(self.parcel, Parcel::None) {
            self.toast = Some((std::time::Instant::now(), BUSY.into()));
            return;
        }
        let going = Arc::new(Going::default());
        self.parcel = Parcel::Working("Opening", String::new(), going.clone());
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let _writing = Writing::new(&going);
            let tell = |m| {
                let _ = tx.send(crate::Msg::Parcel(m));
                wake.request_repaint();
            };
            let music = crate::export::default_export_dir();
            let mut out = Vec::new();
            for path in paths {
                // (The folder may not be there yet: the drive it would be on is asked. And
                // for each file anew: the one before has taken its part.)
                let free = music.ancestors().find(|d| d.exists()).and_then(crate::bank::free_in);
                let open = || bundle::open_file(&path).and_then(|f| {
                    let mut f = std::io::BufReader::with_capacity(256 * 1024, f);
                    let says = bundle::says(&mut f)?;
                    going.of.store(says.bytes, Ordering::Relaxed);
                    tell(Parcelled::Opening(says.title().to_owned(), going.clone()));
                    bundle::open(&mut f, &music, &bundle::Library, free, |done| going.at(done)).map(|o| o.keep(|| !going.shut.load(Ordering::Relaxed)))
                });
                // (Others' code reads its songs' tags too. Whatever fails in there, the job
                // ends, and says that it is the file.)
                let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(open)).unwrap_or(Err(Fault::Broken("failed")));
                out.push(opened.map_err(|e| e.said()));
                if going.stop.load(Ordering::Relaxed) {
                    break;
                }
            }
            tell(Parcelled::Opened(out));
        });
    }

    pub(crate) fn parcelled(&mut self, ctx: &egui::Context, said: Parcelled) {
        let mut toast = None;
        match said {
            // (Cancelled while it looked, or another asked for since: let go of.)
            Parcelled::Looked(going, look) => {
                if let Parcel::Looking(title, mine) = &self.parcel
                    && Arc::ptr_eq(mine, &going)
                {
                    self.parcel = match look {
                        Ok(look) => Parcel::Ask(Box::new(look), title.clone()),
                        Err(e) => {
                            toast = Some(e.said());
                            Parcel::None
                        }
                    };
                }
            }
            Parcelled::Making(title, going) => self.parcel = Parcel::Working("Making the file for", title, going),
            Parcelled::Made(made) => {
                self.parcel = Parcel::None;
                toast = match made {
                    Ok(at) => Some(format!("Saved {} to {}", at.file_name().unwrap_or_default().to_string_lossy(), at.parent().unwrap_or(&at).display())),
                    Err(e) => e.map(|e| e.said()),
                };
            }
            Parcelled::Opening(title, going) => self.parcel = Parcel::Working("Opening", title, going),
            Parcelled::Opened(lists) => {
                self.parcel = Parcel::None;
                self.imported_playlists(ctx, lists);
            }
        }
        if let Some(said) = toast {
            self.toast = Some((std::time::Instant::now(), said));
        }
    }

    /// Picks where the file goes, and makes it there, off this thread.
    fn parcel_make(&mut self, ctx: &egui::Context, look: Look, title: String) {
        self.parcel = Parcel::Picking;
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let tell = |m| {
                let _ = tx.send(crate::Msg::Parcel(m));
                wake.request_repaint();
            };
            let start = crate::export::default_export_dir();
            let dialog = || rfd::FileDialog::new().set_title(format!("Save \u{201c}{title}\u{201d} as one file")).add_filter("noobify playlist", &[bundle::EXT]).set_file_name(look.name()).set_directory(start.ancestors().find(|d| d.exists()).unwrap_or(std::path::Path::new("."))).save_file();
            // (A test run opens no dialog: the folder is the one its test said.)
            #[cfg(feature = "e2e")]
            let picked = crate::e2e::picks_folder().map_or_else(dialog, |dir| dir.map(|dir| dir.join(look.name())));
            #[cfg(not(feature = "e2e"))]
            let picked = dialog();
            let Some(at) = picked else { return tell(Parcelled::Made(Err(None))) };
            let (at, added) = ended(at);
            // (The dialog asked about the name as it was typed. A link that leads nowhere is
            // there too.)
            if added && std::fs::symlink_metadata(&at).is_ok() {
                let name = at.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if crate::message_box::quiet() {
                    return tell(Parcelled::Made(Err(None)));
                }
                let said = rfd::MessageDialog::new().set_title("Replace this file?").set_description(format!("There is a file called {name} there already. Replace it?")).set_buttons(rfd::MessageButtons::YesNo).show();
                if said != rfd::MessageDialogResult::Yes {
                    return tell(Parcelled::Made(Err(None)));
                }
            }
            let going = Arc::new(Going::default());
            let _writing = Writing::new(&going);
            going.of.store(look.bytes, Ordering::Relaxed);
            tell(Parcelled::Making(title.clone(), going.clone()));
            let free = at.parent().and_then(crate::bank::free_in);
            let made = bundle::save(&look, &at, free, |done| going.at(done));
            tell(Parcelled::Made(made.map(|()| at).map_err(Some)));
        });
    }

    /// The dialog before a file is made: what goes in, how large it is, and the one line
    /// about whose music it is to share.
    pub(super) fn parcel_ask_ui(&mut self, ctx: &egui::Context) {
        let (title, look) = match &self.parcel {
            Parcel::Looking(title, going) => (title, Err(going)),
            Parcel::Ask(look, title) => (title, Ok(look)),
            _ => return,
        };
        let p = pal();
        let width = modal_width(ctx.content_rect().width(), 32.0, 260.0, 400.0);
        let (mut go, mut cancel) = (false, false);
        let shown = centered_modal(ctx, "parcel-ask", |ui| {
            ui.set_width(width);
            ui.add(Label::new(RichText::new(format!("Send \u{201c}{title}\u{201d} as one file")).size(17.0).strong().family(theme::bold()).color(p.text)).wrap());
            ui.add_space(8.0);
            match look {
                Err(going) => {
                    ui.horizontal(|ui| {
                        ui.add(crate::spinner::Spinner::new().size(14.0).color(p.dim));
                        ui.label(RichText::new(format!("Looking at its songs: {} of {}", going.done.load(Ordering::Relaxed), going.of.load(Ordering::Relaxed))).size(13.0).color(p.dim));
                    });
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
                Ok(look) => {
                    ui.add(Label::new(RichText::new(if look.bytes > 0 { format!("{}, {}.", songs_said(look.songs()), size_said(look.bytes)) } else { format!("{}.", songs_said(look.songs())) }).size(14.0)).wrap());
                    ui.add_space(4.0);
                    for line in parcel_lines(look) {
                        ui.add(Label::new(RichText::new(line).size(12.5).color(p.dim)).wrap());
                    }
                    ui.add_space(8.0);
                    ui.add(Label::new(RichText::new("Only share music you have the right to share.").size(12.5).color(p.text)).wrap());
                }
            }
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                go = pill_enabled(ui, "Save file\u{2026}", true, look.is_ok(), "Pick where it goes. Your friend drops it on their noobify", "Once its songs have been looked at").clicked() && look.is_ok();
                cancel |= pill(ui, "Cancel", false, "Close\tEsc");
            });
        });
        cancel |= shown.should_close();
        if cancel {
            if let Parcel::Looking(_, going) = &self.parcel {
                going.stop.store(true, Ordering::Relaxed);
            }
            self.parcel = Parcel::None;
        } else if go && let Parcel::Ask(look, title) = std::mem::take(&mut self.parcel) {
            self.parcel_make(ctx, *look, title);
        }
    }

    /// The strip on the page while a file is made or opened.
    pub(super) fn parcel_progress_ui(&mut self, ui: &mut Ui) {
        let Parcel::Working(what, title, going) = &self.parcel else { return };
        let p = pal();
        let (done, of) = (going.done.load(Ordering::Relaxed), going.of.load(Ordering::Relaxed));
        let stopping = going.stop.load(Ordering::Relaxed);
        Frame::new().fill(p.hover.gamma_multiply(0.55)).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(crate::spinner::Spinner::new());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled_ui(!stopping, |ui| chip(ui, if stopping { "Cancelling\u{2026}" } else { "Cancel" }, false)).inner {
                        going.stop.store(true, Ordering::Relaxed);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let name = if title.is_empty() { "a playlist file".to_owned() } else { format!("\u{201c}{title}\u{201d}") };
                        let far = if of > 0 { format!(": {} of {}", size_said(done), size_said(of)) } else { "\u{2026}".to_owned() };
                        ui.add(Label::new(RichText::new(format!("{what} {name}{far}")).size(13.0).strong()).truncate());
                    });
                });
            });
            if of > 0 {
                ui.add_space(4.0);
                ui.add(egui::ProgressBar::new((done as f32 / of as f32).clamp(0.0, 1.0)).desired_height(4.0));
            }
        });
        ui.add_space(6.0);
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
}

/// What a file would hold, a line for each kind of song there is in it.
fn parcel_lines(look: &Look) -> Vec<String> {
    let mut lines = Vec::new();
    if look.files() > 0 {
        lines.push(format!("{} of your own files, copied in without their tags' comments and other notes.", look.files()));
    }
    if look.streamed > 0 {
        lines.push(format!("{} from the internet, as links: your friend's noobify plays them itself.", look.streamed));
    }
    if look.named > 0 {
        lines.push(format!("{} by name only: not an MP3, FLAC or M4A, missing, or locked by the store.", look.named));
    }
    lines
}

/// A size as people say it: "340 KB", "48 MB", "5.2 GB".
pub(super) fn size_said(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{} MB", (bytes + 500_000) / 1_000_000),
        _ => gb(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ending is put behind a name as the system has it, letters that are none too.
    #[test]
    fn a_name_without_the_ending_gets_it() {
        assert_eq!(ended("/a/b.Noobify".into()), ("/a/b.Noobify".into(), false));
        assert_eq!(ended("/a/My mix 2.0".into()), ("/a/My mix 2.0.noobify".into(), true));
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let odd = |b: &[u8]| PathBuf::from(std::ffi::OsStr::from_bytes(b));
            assert_eq!(ended(odd(b"/a/caf\xe9")).0, odd(b"/a/caf\xe9.noobify"));
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            let odd = |end: &str| PathBuf::from(std::ffi::OsString::from_wide(&[0x61, 0xD800].into_iter().chain(end.encode_utf16()).collect::<Vec<_>>()));
            assert_eq!(ended(odd("")).0, odd(".noobify"));
        }
    }

    /// noobify closing waits for the job that writes to end, and not for one that has.
    #[test]
    fn closing_stops_the_job_and_waits_for_it() {
        let going = Arc::new(Going::default());
        let (mine, (tx, rx)) = (Writing::new(&going), std::sync::mpsc::channel());
        let job = std::thread::spawn(move || {
            while mine.0.at(1) {
                std::thread::sleep(Duration::from_millis(1));
            }
            std::thread::sleep(Duration::from_millis(50));
            tx.send("taken away").unwrap();
            drop(mine);
        });
        closing();
        assert_eq!(rx.try_recv(), Ok("taken away"));
        job.join().unwrap();
        let asked = std::time::Instant::now();
        closing();
        assert!(asked.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn a_size_is_said_as_people_say_it() {
        assert_eq!([0, 1, 340_000, 48_300_000].map(size_said), ["0 KB", "1 KB", "340 KB", "48 MB"]);
        assert!(size_said(5_200_000_000).contains("GB"));
    }
}
