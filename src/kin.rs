//! Which artist accounts are one artist: a Spotify artist, the catalogue's (Deezer's)
//! or Discogs' entry, a YouTube channel (its Topic channel, an official one, or any
//! other) and a SoundCloud profile, each found on its own, put together as one artist
//! only on hard evidence. A wrong merge is worse than a duplicate: a name, a picture or
//! a genre never puts two accounts together, and whatever is unclear stays apart.
//!
//! Nothing here asks anyone anything: what is known about the accounts (`Account`,
//! `Evidence`) is gathered elsewhere and handed in, and `matched` says which are one
//! artist (`Group`), each link with its reason (`Why`), and why the rest weren't put
//! together (`Left`). The listener's own "Not the same artist" (`Splits`) outweighs
//! any evidence.
//!
//! The rules, strongest first:
//! - `Why::Platform`: a service's own statement that two accounts are one artist
//!   (YouTube's Topic channel of the artist its official channel is). Merges alone.
//! - `Why::Isrc`: the same recordings, by ISRC, each one's own (solo) song on both,
//!   at least `HARD_ISRCS` of them and a fair share (`SHARE`) of what was seen of each.
//! - `Why::MusicBrainz`: one MusicBrainz artist whose links name both accounts. An
//!   account two MusicBrainz artists name, or one whose MusicBrainz artist is
//!   contradicted by the songs, has none.
//! - `Why::Songs`: the same songs (matched as `youtube::same_song` does: title, lead
//!   artist, length), each one's own solo song, not an "Intro" or the like, at least
//!   `HARD_SONGS` of them and a fair share of each side.
//! - `Why::Together`: shared songs too few or too thin to merge alone, or any shared
//!   songs at all with a plain channel (which may be a fan's reupload), together with the
//!   account's own page linking the other. Neither alone is enough.
//!
//! What is needed on top of that, as a group grows (it is one artist all through, so
//! A with B and B with C does put A with C, but only when no rule below is broken):
//! - two accounts of one kind on one service (two Spotify profiles, two Topic channels)
//!   are only together when evidence links them to each other directly: a catalogue
//!   that filed two namesakes as one never joins them;
//! - a plain channel (one that isn't a Topic or an official channel) never bridges two
//!   groups that each have a profile, Topic or official channel: it is more likely a
//!   label's, a fan's or a DJ's than the one artist both are;
//! - a group never holds two MusicBrainz artists, nor two accounts the listener split;
//! - an account whose best evidence is as strong towards two that can't be together
//!   joins neither.
//!
//! A plain channel's songs count as evidence only when they are its own: nearly all its
//! uploads (`OWN_SHARE`) credit one artist, and that artist is the channel itself. A
//! label's or a DJ's channel (many artists) and a fan's reupload channel (another's
//! name) never merge by songs. A placeholder ("Various Artists", "Unknown") merges with
//! nothing. Songs with more than one main artist ("A & B", "A feat. B") are not evidence.

use std::collections::{BTreeMap, BTreeSet};

/// Where an account is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum Platform {
    Spotify,
    /// The open catalogue (Deezer).
    Catalogue,
    Discogs,
    YouTube,
    SoundCloud,
}

/// What an account is, as its service says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    /// An artist's entry on a service that files releases by artist: Spotify's, the
    /// catalogue's, Discogs'. About one artist, as far as that service can tell.
    Profile,
    /// YouTube's own channel of an artist's releases ("Name - Topic"), made by YouTube
    /// from what labels deliver.
    Topic,
    /// A channel YouTube has marked as an artist's own.
    Official,
    /// Any other YouTube channel, or a SoundCloud profile: the artist's, or a fan's, a
    /// label's, a DJ's.
    Channel,
}

/// One account of an artist's, as found.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Account {
    /// Its id, unique across services: "spotify:artist:…", "deezer:…", "discogs:artist:…",
    /// a channel's or profile's link by its id (never by its handle or name, which change).
    pub id: String,
    pub platform: Platform,
    pub kind: Kind,
    pub name: String,
    /// How many of its songs were looked at to find the evidence (its top songs, its
    /// releases, a channel's uploads): what shared songs are a share of. 0 when unknown.
    pub seen: u32,
    /// For a plain channel: who its uploads credit as lead artist (`lyrics::wanted`,
    /// boiled down by `lyrics::norm`), with how many uploads credit each.
    pub leads: Vec<(String, u32)>,
}

/// Something known about two accounts, or more.
#[derive(Clone, Debug)]
pub enum Evidence {
    /// The service says they are one artist (`what` says how, for the reason shown).
    Platform { a: String, b: String, what: String },
    /// One song listed as each one's own. `isrc` when both said it, the same on both;
    /// else matched as `youtube::same_song` matches. `solo` when both credit it to one
    /// main artist only.
    Shared { a: String, b: String, isrc: Option<String>, title: String, solo: bool },
    /// The links of MusicBrainz's artist `mbid` name each of `accounts`.
    MusicBrainz { mbid: String, accounts: Vec<String> },
    /// `from`'s own page (a channel's links, a SoundCloud profile's) links `to`.
    SelfLink { from: String, to: String },
    /// They are called the same. Never counts.
    Name { a: String, b: String },
    /// They have the same picture. Never counts.
    Photo { a: String, b: String },
    /// They are filed under the same genre. Never counts.
    Genre { a: String, b: String },
}

/// Recordings shared by ISRC that merge alone (each one's own, solo).
pub const HARD_ISRCS: usize = 2;
/// Songs shared by title, artist and length that merge alone.
pub const HARD_SONGS: usize = 3;
/// The least share of what was seen of each side that shared songs must be, so that a
/// release a service filed under a namesake doesn't join the namesake.
pub const SHARE: f32 = 0.25;
/// The share of a plain channel's credited uploads that must credit the channel itself
/// for its songs to count.
pub const OWN_SHARE: f32 = 0.9;

/// Names that stand for no one artist, boiled down.
const PLACEHOLDERS: [&str; 14] = ["", "variousartists", "various", "va", "unknownartist", "unknown", "anonymous", "traditional", "artistesdivers", "verschiedeneinterpreten", "variosartistas", "variartisti", "soundtrack", "noartist"];
/// Ids that stand for no one artist: Spotify's and the catalogue's "Various Artists".
const PLACEHOLDER_IDS: [&str; 2] = ["spotify:artist:0LyfQWJT6nXafLPZqxe9Of", "deezer:5080"];
/// MusicBrainz's "Various Artists" and "[unknown]".
const PLACEHOLDER_MBIDS: [&str; 2] = ["89ad4ac3-39f7-470e-963a-56509c546377", "125ec42a-7229-4250-afc5-e057484327fe"];
/// Song titles too common to tell two artists by.
const GENERIC: [&str; 12] = ["intro", "outro", "interlude", "untitled", "skit", "prelude", "reprise", "bonustrack", "hiddentrack", "track", "demo", "theme"];

/// Why two accounts are one artist.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    Platform(String),
    /// The recordings shared.
    Isrc(Vec<String>),
    MusicBrainz(String),
    /// The songs shared.
    Songs(Vec<String>),
    /// How many songs are shared, with the account's page linking the other.
    Together(usize),
}

impl Why {
    /// How strong it is: the stronger is weighed first.
    fn rank(&self) -> u8 {
        match self {
            Why::Platform(_) => 4,
            Why::Isrc(_) => 3,
            Why::MusicBrainz(_) => 2,
            Why::Songs(_) => 1,
            Why::Together(_) => 0,
        }
    }

    fn weight(&self) -> usize {
        match self {
            Why::Isrc(n) | Why::Songs(n) => n.len(),
            Why::Together(n) => *n,
            Why::Platform(_) | Why::MusicBrainz(_) => 0,
        }
    }

    /// What the page's "why together" says.
    pub fn said(&self) -> String {
        match self {
            Why::Platform(what) => what.clone(),
            Why::Isrc(n) => format!("{} of the same recordings", n.len()),
            Why::MusicBrainz(_) => "Linked on MusicBrainz".into(),
            Why::Songs(n) => format!("{} of the same songs", n.len()),
            Why::Together(n) => format!("Links to it, and {n} of the same songs"),
        }
    }
}

/// Why two accounts with something in common were left apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyNot {
    /// Only a name, a picture or a genre in common.
    OnlyAlike,
    /// Some evidence, not enough alone (a few songs, or only a link from its page).
    NotEnough,
    /// One of them is "Various Artists" or the like.
    Placeholder,
    /// The songs shared have more than one main artist.
    NotSolo,
    /// The shared songs are a channel's that aren't its own: a fan's reuploads, a
    /// label's or a DJ's uploads of many artists.
    NotOwnSongs,
    /// The listener said they aren't the same artist.
    Split,
    /// It would put two MusicBrainz artists together, or its MusicBrainz artist is
    /// contradicted by the songs, or two MusicBrainz artists name it.
    MusicBrainz,
    /// It would put two accounts of one kind on one service together with nothing
    /// linking them.
    SameService,
    /// A plain channel between two artists.
    ChannelBetween,
    /// As strong towards two that can't be together.
    Unclear,
}

/// Two accounts linked, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub a: String,
    pub b: String,
    pub why: Why,
}

/// One artist: the accounts, in the order they were handed in, and the links that put
/// them together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub accounts: Vec<String>,
    pub links: Vec<Link>,
}

/// Two accounts with something in common that were left apart, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    pub a: String,
    pub b: String,
    pub why: WhyNot,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Matched {
    /// Every account is in one, alone or not, in the order they were handed in.
    pub groups: Vec<Group>,
    pub left: Vec<Left>,
}

impl Matched {
    /// The group `id` is in.
    pub fn group_of(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.accounts.iter().any(|a| a == id))
    }

    /// Whether `a` and `b` were put together.
    pub fn together(&self, a: &str, b: &str) -> bool {
        self.group_of(a).is_some_and(|g| g.accounts.iter().any(|x| x == b))
    }

    /// Why `a` and `b` were left apart, when they had something in common.
    pub fn why_not(&self, a: &str, b: &str) -> Option<WhyNot> {
        let (a, b) = pair(a, b);
        self.left.iter().find(|l| l.a == a && l.b == b).map(|l| l.why)
    }
}

/// "Not the same artist", as the listener said it on this computer: `off` taken out of
/// the group it was in, apart from each of `from` (who it was with then) from now on.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Split {
    pub off: String,
    pub from: Vec<String>,
    /// When, in unix seconds.
    pub at: u64,
}

/// Every split said here (kept in a file of its own, never sent anywhere).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Splits {
    pub said: Vec<Split>,
}

impl Splits {
    /// Takes `off` out of `group` (the accounts on the page, itself among them or not).
    pub fn split(&mut self, off: &str, group: &[String], at: u64) {
        let from: Vec<String> = group.iter().filter(|g| *g != off).cloned().collect();
        if !from.is_empty() {
            self.said.push(Split { off: off.to_owned(), from, at });
        }
    }

    /// Undoes what was split between `off` and any of `with`; whether there was any.
    pub fn undo(&mut self, off: &str, with: &[String]) -> bool {
        let before = self.said.len();
        self.said.retain(|s| !((s.off == off && s.from.iter().any(|f| with.contains(f))) || (with.contains(&s.off) && s.from.iter().any(|f| f == off))));
        self.said.len() != before
    }

    /// Whether `a` and `b` are kept apart.
    pub fn apart(&self, a: &str, b: &str) -> bool {
        self.said.iter().any(|s| (s.off == a && s.from.iter().any(|f| f == b)) || (s.off == b && s.from.iter().any(|f| f == a)))
    }
}

/// The two ids in order, so a pair has one key.
fn pair<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if a <= b { (a, b) } else { (b, a) }
}

/// A name boiled down to its letters and digits, of any script, brackets and all.
fn fold(name: &str) -> String {
    name.trim().trim_end_matches(" - Topic").to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Whether this account stands for no one artist.
fn placeholder(a: &Account) -> bool {
    PLACEHOLDER_IDS.contains(&a.id.as_str()) || PLACEHOLDERS.contains(&fold(&crate::lyrics::unbracketed(&a.name)).as_str())
}

/// Whether a plain channel's songs are its own: nearly all its credited uploads credit
/// one artist, the channel itself. Every other kind's songs are its own.
fn own_songs(a: &Account) -> bool {
    if a.kind != Kind::Channel {
        return true;
    }
    let total: u32 = a.leads.iter().map(|l| l.1).sum();
    let Some((lead, most)) = a.leads.iter().max_by_key(|l| l.1) else { return false };
    total > 0 && *most as f32 >= OWN_SHARE * total as f32 && crate::catalog::same_artist(lead, &crate::lyrics::norm(&a.name))
}

/// Whether a song's title is too common to tell artists by.
fn generic(title: &str) -> bool {
    let t: String = crate::lyrics::norm(title).chars().filter(|c| !c.is_ascii_digit()).collect();
    t.is_empty() || GENERIC.contains(&t.as_str())
}

/// Everything known about one pair.
#[derive(Default)]
struct Known {
    platform: Option<String>,
    isrcs: BTreeSet<String>,
    songs: BTreeSet<String>,
    links: bool,
    alike: bool,
    not_solo: bool,
}

/// Which accounts are one artist (see the rules at the top).
pub fn matched(accounts: &[Account], evidence: &[Evidence], splits: &Splits) -> Matched {
    let at: BTreeMap<&str, usize> = accounts.iter().enumerate().map(|(i, a)| (a.id.as_str(), i)).collect();
    let n = accounts.len();
    let mut left: BTreeMap<(usize, usize), WhyNot> = BTreeMap::new();
    let key = |a: &str, b: &str| -> Option<(usize, usize)> {
        let (x, y) = (*at.get(a)?, *at.get(b)?);
        (x != y).then(|| (x.min(y), x.max(y)))
    };

    // What each account's MusicBrainz artist is, when only one names it.
    let mut named: Vec<BTreeSet<&str>> = vec![BTreeSet::new(); n];
    for e in evidence {
        if let Evidence::MusicBrainz { mbid, accounts: on } = e {
            if PLACEHOLDER_MBIDS.contains(&mbid.as_str()) {
                continue;
            }
            for id in on {
                if let Some(&i) = at.get(id.as_str()) {
                    named[i].insert(mbid.as_str());
                }
            }
        }
    }
    let mut mbid: Vec<Option<&str>> = named.iter().map(|m| if m.len() == 1 { m.first().copied() } else { None }).collect();
    let mut mb_pairs: BTreeMap<(usize, usize), &str> = BTreeMap::new();
    for e in evidence {
        if let Evidence::MusicBrainz { mbid: m, accounts: on } = e {
            let on: Vec<usize> = on.iter().filter_map(|id| at.get(id.as_str()).copied()).collect();
            for (i, &x) in on.iter().enumerate() {
                for &y in &on[i + 1..] {
                    if x == y {
                        continue;
                    }
                    let k = (x.min(y), x.max(y));
                    if mbid[x] == Some(m.as_str()) && mbid[y] == Some(m.as_str()) {
                        mb_pairs.insert(k, m.as_str());
                    } else if !PLACEHOLDER_MBIDS.contains(&m.as_str()) {
                        left.insert(k, WhyNot::MusicBrainz);
                    }
                }
            }
        }
    }

    let mut known: BTreeMap<(usize, usize), Known> = BTreeMap::new();
    for e in evidence {
        match e {
            Evidence::Platform { a, b, what } => {
                if let Some(k) = key(a, b) {
                    known.entry(k).or_default().platform.get_or_insert_with(|| what.clone());
                }
            }
            Evidence::Shared { a, b, isrc, title, solo } => {
                if let Some(k) = key(a, b) {
                    let it = known.entry(k).or_default();
                    match (solo, isrc) {
                        (false, _) => it.not_solo = true,
                        (true, Some(code)) => _ = it.isrcs.insert(code.clone()),
                        (true, None) if !generic(title) => _ = it.songs.insert(crate::lyrics::norm(title)),
                        (true, None) => {}
                    }
                }
            }
            Evidence::SelfLink { from, to } => {
                if let Some(k) = key(from, to) {
                    known.entry(k).or_default().links = true;
                }
            }
            Evidence::Name { a, b } | Evidence::Photo { a, b } | Evidence::Genre { a, b } => {
                if let Some(k) = key(a, b) {
                    known.entry(k).or_default().alike = true;
                }
            }
            Evidence::MusicBrainz { .. } => {}
        }
    }
    for k in mb_pairs.keys() {
        known.entry(*k).or_default();
    }

    // Each pair's best reason, or why it has none.
    let mut links: BTreeMap<(usize, usize), Why> = BTreeMap::new();
    for (&(x, y), it) in &known {
        let (a, b) = (&accounts[x], &accounts[y]);
        if placeholder(a) || placeholder(b) {
            left.insert((x, y), WhyNot::Placeholder);
            continue;
        }
        // A share of each side's songs seen (all of them, when how many isn't known).
        let fair = |shared: usize| [a, b].iter().all(|s| s.seen == 0 || shared as f32 >= SHARE * (s.seen as usize).max(shared) as f32);
        let own = own_songs(a) && own_songs(b);
        let plain = a.kind == Kind::Channel || b.kind == Kind::Channel;
        let shared = it.isrcs.len() + it.songs.len();
        let why = if let Some(what) = &it.platform {
            Some(Why::Platform(what.clone()))
        } else if own && !plain && it.isrcs.len() >= HARD_ISRCS && fair(it.isrcs.len()) {
            Some(Why::Isrc(it.isrcs.iter().cloned().collect()))
        } else if let Some(m) = mb_pairs.get(&(x, y)) {
            Some(Why::MusicBrainz((*m).to_owned()))
        } else if own && !plain && it.songs.len() >= HARD_SONGS && fair(it.songs.len()) {
            Some(Why::Songs(it.songs.iter().cloned().collect()))
        } else if own && shared > 0 && it.links {
            Some(Why::Together(shared))
        } else {
            None
        };
        match why {
            Some(why) => _ = links.insert((x, y), why),
            None => {
                let why_not = if shared > 0 && !own {
                    WhyNot::NotOwnSongs
                } else if shared > 0 || it.links {
                    WhyNot::NotEnough
                } else if it.not_solo {
                    WhyNot::NotSolo
                } else {
                    WhyNot::OnlyAlike
                };
                left.entry((x, y)).or_insert(why_not);
            }
        }
    }

    let linked: BTreeSet<(usize, usize)> = links.keys().copied().collect();
    let direct = |x: usize, y: usize| linked.contains(&(x.min(y), x.max(y)));
    // Whether these can never be one artist, whatever else is found.
    // (MusicBrainz's say is weighed only once the songs and the services have had
    // theirs: `mbid` is None before.)
    let never = |x: usize, y: usize, mbid: Option<&[Option<&str>]>| -> Option<WhyNot> {
        let (a, b) = (&accounts[x], &accounts[y]);
        if splits.apart(&a.id, &b.id) {
            Some(WhyNot::Split)
        } else if a.platform == b.platform && a.kind == b.kind && !direct(x, y) {
            Some(WhyNot::SameService)
        } else if mbid.is_some_and(|mbid| matches!((mbid[x], mbid[y]), (Some(m), Some(o)) if m != o)) {
            Some(WhyNot::MusicBrainz)
        } else {
            None
        }
    };

    // An account as strong towards two that can't be together joins neither.
    let mut unclear: BTreeSet<(usize, usize)> = BTreeSet::new();
    for x in 0..n {
        let mine: Vec<(usize, (u8, usize))> = links.iter().filter(|(k, _)| k.0 == x || k.1 == x).map(|(k, w)| (if k.0 == x { k.1 } else { k.0 }, (w.rank(), w.weight()))).collect();
        let Some(best) = mine.iter().map(|m| m.1).max() else { continue };
        let top: Vec<usize> = mine.iter().filter(|m| m.1 == best).map(|m| m.0).collect();
        for (i, &y) in top.iter().enumerate() {
            for &z in &top[i + 1..] {
                // (Not for a split: it says which side the account is off.)
                if !splits.apart(&accounts[y].id, &accounts[z].id) && never(y, z, None).is_some() {
                    unclear.insert((x.min(y), x.max(y)));
                    unclear.insert((x.min(z), x.max(z)));
                }
            }
        }
    }
    for k in &unclear {
        links.remove(k);
        left.insert(*k, WhyNot::Unclear);
    }

    // The links, strongest first; each joins two groups unless that breaks a rule.
    let mut order: Vec<((usize, usize), Why)> = links.into_iter().collect();
    order.sort_by(|(ka, a), (kb, b)| (b.rank(), b.weight()).cmp(&(a.rank(), a.weight())).then(ka.cmp(kb)));
    let mut of: Vec<usize> = (0..n).collect();
    let mut kept: Vec<Link> = Vec::new();
    let anchored = |members: &[usize]| members.iter().any(|&m| accounts[m].kind != Kind::Channel);
    let mut checked_mb = false;
    for ((x, y), why) in order {
        // Before MusicBrainz is weighed: a group the songs or a service put together
        // that MusicBrainz says is two artists has no MusicBrainz artist (it is wrong
        // about one of them), and nothing of MusicBrainz's joins it.
        if why.rank() <= 2 && !checked_mb {
            checked_mb = true;
            for g in 0..n {
                let members: Vec<usize> = (0..n).filter(|&m| of[m] == g).collect();
                let ids: BTreeSet<&str> = members.iter().filter_map(|&m| mbid[m]).collect();
                if ids.len() > 1 {
                    for m in members {
                        mbid[m] = None;
                    }
                }
            }
        }
        if why.rank() == 2 && (mbid[x].is_none() || mbid[y].is_none()) {
            left.insert((x, y), WhyNot::MusicBrainz);
            continue;
        }
        let (gx, gy) = (of[x], of[y]);
        if gx == gy {
            continue;
        }
        let (mx, my): (Vec<usize>, Vec<usize>) = ((0..n).filter(|&m| of[m] == gx).collect(), (0..n).filter(|&m| of[m] == gy).collect());
        let broken = if (accounts[x].kind == Kind::Channel || accounts[y].kind == Kind::Channel) && anchored(&mx) && anchored(&my) {
            Some(WhyNot::ChannelBetween)
        } else {
            mx.iter().flat_map(|&p| my.iter().map(move |&q| (p, q))).find_map(|(p, q)| never(p, q, checked_mb.then_some(&mbid[..])))
        };
        match broken {
            Some(why_not) => _ = left.insert((x, y), why_not),
            None => {
                let to = gx.min(gy);
                for m in mx.iter().chain(&my) {
                    of[*m] = to;
                }
                kept.push(Link { a: accounts[x].id.clone(), b: accounts[y].id.clone(), why });
            }
        }
    }

    let mut groups: Vec<Group> = Vec::new();
    let mut placed: BTreeMap<usize, usize> = BTreeMap::new();
    for (i, a) in accounts.iter().enumerate() {
        let g = *placed.entry(of[i]).or_insert_with(|| {
            groups.push(Group::default());
            groups.len() - 1
        });
        groups[g].accounts.push(a.id.clone());
    }
    for link in kept {
        let g = placed[&of[at[link.a.as_str()]]];
        groups[g].links.push(link);
    }
    let left = left
        .into_iter()
        .filter(|((x, y), _)| of[*x] != of[*y])
        .map(|((x, y), why)| {
            let (a, b) = pair(&accounts[x].id, &accounts[y].id);
            Left { a: a.to_owned(), b: b.to_owned(), why }
        })
        .collect();
    Matched { groups, left }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acc(id: &str, platform: Platform, kind: Kind, name: &str) -> Account {
        Account { id: id.into(), platform, kind, name: name.into(), seen: 10, leads: Vec::new() }
    }
    fn spotify(id: &str, name: &str) -> Account {
        acc(&format!("spotify:artist:{id}"), Platform::Spotify, Kind::Profile, name)
    }
    fn deezer(id: &str, name: &str) -> Account {
        acc(&format!("deezer:{id}"), Platform::Catalogue, Kind::Profile, name)
    }
    fn topic(id: &str, name: &str) -> Account {
        acc(&format!("https://www.youtube.com/channel/{id}"), Platform::YouTube, Kind::Topic, &format!("{name} - Topic"))
    }
    fn official(id: &str, name: &str) -> Account {
        acc(&format!("https://www.youtube.com/channel/{id}"), Platform::YouTube, Kind::Official, name)
    }
    /// A plain channel, with whom its uploads credit.
    fn channel(id: &str, name: &str, leads: &[(&str, u32)]) -> Account {
        Account { leads: leads.iter().map(|(l, n)| (crate::lyrics::norm(l), *n)).collect(), ..acc(&format!("https://www.youtube.com/channel/{id}"), Platform::YouTube, Kind::Channel, name) }
    }
    fn soundcloud(id: &str, name: &str, leads: &[(&str, u32)]) -> Account {
        Account { platform: Platform::SoundCloud, id: format!("https://soundcloud.com/{id}"), ..channel(id, name, leads) }
    }
    /// `count` solo recordings both have, by ISRC.
    fn isrcs(a: &Account, b: &Account, count: usize) -> Vec<Evidence> {
        (0..count).map(|i| Evidence::Shared { a: a.id.clone(), b: b.id.clone(), isrc: Some(format!("{}{}{i}", a.id.len(), b.name)), title: format!("Song {i}"), solo: true }).collect()
    }
    /// `count` solo songs both have, matched by title, artist and length.
    fn songs(a: &Account, b: &Account, count: usize) -> Vec<Evidence> {
        let titles = ["Midnight Drive", "Paper Moons", "Glass River", "Northbound", "Hollow Bells", "Static Hearts"];
        titles.iter().take(count).map(|t| Evidence::Shared { a: a.id.clone(), b: b.id.clone(), isrc: None, title: (*t).into(), solo: true }).collect()
    }
    fn mb(mbid: &str, on: &[&Account]) -> Evidence {
        Evidence::MusicBrainz { mbid: mbid.into(), accounts: on.iter().map(|a| a.id.clone()).collect() }
    }
    fn platform(a: &Account, b: &Account) -> Evidence {
        Evidence::Platform { a: a.id.clone(), b: b.id.clone(), what: "YouTube's own channel of this artist".into() }
    }
    fn alike(a: &Account, b: &Account) -> Vec<Evidence> {
        vec![Evidence::Name { a: a.id.clone(), b: b.id.clone() }, Evidence::Photo { a: a.id.clone(), b: b.id.clone() }, Evidence::Genre { a: a.id.clone(), b: b.id.clone() }]
    }
    fn run(accounts: &[&Account], evidence: Vec<Vec<Evidence>>) -> Matched {
        run_split(accounts, evidence, &Splits::default())
    }
    fn run_split(accounts: &[&Account], evidence: Vec<Vec<Evidence>>, splits: &Splits) -> Matched {
        let owned: Vec<Account> = accounts.iter().map(|a| (*a).clone()).collect();
        matched(&owned, &evidence.concat(), splits)
    }

    #[test]
    fn a_name_a_picture_or_a_genre_never_merges() {
        let (s, d) = (spotify("1", "Nirvana"), deezer("2", "Nirvana"));
        let m = run(&[&s, &d], vec![alike(&s, &d)]);
        assert!(!m.together(&s.id, &d.id));
        assert_eq!(m.why_not(&s.id, &d.id), Some(WhyNot::OnlyAlike));
        assert_eq!(m.groups.len(), 2);
    }

    #[test]
    fn namesakes_stay_apart_and_the_one_who_made_the_songs_is_found() {
        // Two bands called Nirvana: the 60s one on the catalogue, the 90s one on Spotify
        // twice over (one is the 60s band's, filed by Spotify). Only the songs tell.
        let (s90, s60, d90) = (spotify("90", "Nirvana"), spotify("60", "Nirvana"), deezer("9", "Nirvana"));
        let m = run(&[&s90, &s60, &d90], vec![alike(&s90, &d90), alike(&s60, &d90), isrcs(&s90, &d90, 4)]);
        assert!(m.together(&s90.id, &d90.id));
        assert!(!m.together(&s60.id, &d90.id));
        assert!(matches!(m.group_of(&s90.id).unwrap().links[0].why, Why::Isrc(ref n) if n.len() == 4));
    }

    #[test]
    fn a_release_filed_under_a_namesake_doesnt_join_them() {
        // Spotify put a small artist's EP (3 songs) on a big namesake's profile: the
        // catalogue's small artist shares those 3, all it has, but they are a sliver of
        // the big one's songs.
        let big = Account { seen: 50, ..spotify("big", "Aurora") };
        let small = Account { seen: 3, ..deezer("small", "Aurora") };
        let m = run(&[&big, &small], vec![isrcs(&big, &small, 3)]);
        assert!(!m.together(&big.id, &small.id));
        assert_eq!(m.why_not(&big.id, &small.id), Some(WhyNot::NotEnough));
    }

    #[test]
    fn various_artists_merges_with_nothing() {
        let va = spotify("0LyfQWJT6nXafLPZqxe9Of", "Various Artists");
        let (vd, vt) = (deezer("5080", "Various Artists"), topic("UCva", "Various Artists"));
        let unknown = deezer("77", "[unknown]");
        let m = run(&[&va, &vd, &vt, &unknown], vec![isrcs(&va, &vd, 8), vec![platform(&vd, &vt)], isrcs(&vt, &unknown, 5), vec![mb("89ad4ac3-39f7-470e-963a-56509c546377", &[&va, &vd, &vt])]]);
        assert_eq!(m.groups.len(), 4);
        assert_eq!(m.why_not(&va.id, &vd.id), Some(WhyNot::Placeholder));
        assert_eq!(m.why_not(&vt.id, &unknown.id), Some(WhyNot::Placeholder));
    }

    #[test]
    fn songs_with_two_main_artists_tell_nothing() {
        // "A & B" or "A feat. B" on both: on one the lead may be A, on the other B.
        let (a, b) = (spotify("a", "Calvin Harris"), deezer("b", "Dua Lipa"));
        let collab: Vec<Evidence> = (0..6).map(|i| Evidence::Shared { a: a.id.clone(), b: b.id.clone(), isrc: Some(format!("GB{i}")), title: format!("One Kiss {i}"), solo: false }).collect();
        let m = run(&[&a, &b], vec![collab]);
        assert!(!m.together(&a.id, &b.id));
        assert_eq!(m.why_not(&a.id, &b.id), Some(WhyNot::NotSolo));
        // A duo is one artist, though: "Simon & Garfunkel" on both, with their own songs.
        let (sg, dg) = (spotify("sg", "Simon & Garfunkel"), deezer("dg", "Simon & Garfunkel"));
        assert!(run(&[&sg, &dg], vec![isrcs(&sg, &dg, 5)]).together(&sg.id, &dg.id));
    }

    #[test]
    fn a_topic_channel_joins_by_its_recordings_and_its_official_channel_by_youtube() {
        let (s, t, o) = (spotify("s", "Phoebe Bridgers"), topic("UCt", "Phoebe Bridgers"), official("UCo", "Phoebe Bridgers"));
        let m = run(&[&s, &t, &o], vec![isrcs(&s, &t, 6), vec![platform(&t, &o)]]);
        let g = m.group_of(&s.id).unwrap();
        assert_eq!(g.accounts.len(), 3);
        assert!(g.links.iter().any(|l| matches!(l.why, Why::Platform(_))));
        // By its name alone, a Topic channel is no one's.
        let lone = topic("UCx", "Phoebe Bridgers");
        assert!(!run(&[&s, &lone], vec![alike(&s, &lone)]).together(&s.id, &lone.id));
    }

    #[test]
    fn a_fans_reupload_channel_is_never_the_artist() {
        let s = spotify("s", "Drake");
        // Uploads "Drake - Song": credited to Drake, not to the channel.
        let fan = channel("UCfan", "Drake Archive", &[("Drake", 40)]);
        let mut said = songs(&s, &fan, 6);
        said.push(Evidence::SelfLink { from: fan.id.clone(), to: s.id.clone() });
        let m = run(&[&s, &fan], vec![said]);
        assert!(!m.together(&s.id, &fan.id));
        assert_eq!(m.why_not(&s.id, &fan.id), Some(WhyNot::NotOwnSongs));
        // One called just "Drake", its uploads its own by name: songs alone still aren't
        // enough from a plain channel.
        let named = channel("UCnamed", "Drake", &[("Drake", 40)]);
        let m = run(&[&s, &named], vec![songs(&s, &named, 6), isrcs(&s, &named, 6)]);
        assert!(!m.together(&s.id, &named.id));
        assert_eq!(m.why_not(&s.id, &named.id), Some(WhyNot::NotEnough));
    }

    #[test]
    fn an_artists_own_plain_channel_joins_with_its_songs_and_its_link() {
        let s = spotify("s", "Mild Orange");
        let own = channel("UCown", "Mild Orange", &[("Mild Orange", 19), ("Someone Else", 1)]);
        let mut said = songs(&s, &own, 2);
        said.push(Evidence::SelfLink { from: own.id.clone(), to: s.id.clone() });
        let m = run(&[&s, &own], vec![said]);
        assert!(m.together(&s.id, &own.id));
        assert_eq!(m.group_of(&s.id).unwrap().links[0].why, Why::Together(2));
    }

    #[test]
    fn a_labels_channel_of_many_artists_joins_none_of_them() {
        let (a, b) = (spotify("a", "Fred again.."), spotify("b", "Four Tet"));
        let label = channel("UClabel", "Fred again..", &[("Fred again..", 10), ("Four Tet", 9), ("Skrillex", 8)]);
        let mut said = vec![songs(&a, &label, 6), songs(&b, &label, 6)];
        said.push(vec![Evidence::SelfLink { from: label.id.clone(), to: a.id.clone() }]);
        let m = run(&[&a, &b, &label], said);
        assert_eq!(m.groups.len(), 3);
        assert_eq!(m.why_not(&a.id, &label.id), Some(WhyNot::NotOwnSongs));
        // Even when MusicBrainz names it for each (it bridges none: a plain channel
        // between two artists).
        let m = run(&[&a, &b, &label], vec![vec![mb("m-a", &[&a, &label])], vec![mb("m-a", &[&b, &label])]]);
        assert!(!m.together(&a.id, &b.id));
    }

    #[test]
    fn an_artist_with_two_spotify_profiles_is_one_only_when_linked_directly() {
        let (s1, s2, d) = (spotify("1", "Ichiko Aoba"), spotify("2", "Ichiko Aoba"), deezer("d", "Ichiko Aoba"));
        // MusicBrainz lists both profiles: one artist.
        let m = run(&[&s1, &s2, &d], vec![vec![mb("m-ia", &[&s1, &s2, &d])]]);
        assert_eq!(m.group_of(&s1.id).unwrap().accounts.len(), 3);
        // Only the catalogue's entry shares songs with each: it may have filed two
        // namesakes as one, so it joins the one it shares the most with.
        let m = run(&[&s1, &s2, &d], vec![isrcs(&s1, &d, 6), isrcs(&s2, &d, 4)]);
        assert!(m.together(&s1.id, &d.id));
        assert!(!m.together(&s2.id, &d.id));
        assert_eq!(m.why_not(&s2.id, &d.id), Some(WhyNot::SameService));
        // As much with each: with neither.
        let m = run(&[&s1, &s2, &d], vec![isrcs(&s1, &d, 4), isrcs(&s2, &d, 4)]);
        assert_eq!(m.groups.len(), 3);
        assert_eq!(m.why_not(&s1.id, &d.id), Some(WhyNot::Unclear));
    }

    #[test]
    fn a_renamed_channel_is_still_who_it_was() {
        // The official channel kept its id; its name now isn't the artist's.
        let (s, o) = (spotify("s", "Kanye West"), official("UCye", "Ye"));
        let t = topic("UCkt", "Kanye West");
        let m = run(&[&s, &o, &t], vec![vec![mb("m-kw", &[&s, &o])], isrcs(&s, &t, 5)]);
        assert_eq!(m.group_of(&o.id).unwrap().accounts.len(), 3);
        // A plain channel renamed since its uploads were credited: its songs aren't taken
        // for its own, but MusicBrainz still links it.
        let renamed = channel("UCold", "New Name", &[("Old Name", 30)]);
        let s2 = spotify("s2", "Old Name");
        let mut said = songs(&s2, &renamed, 5);
        said.push(Evidence::SelfLink { from: renamed.id.clone(), to: s2.id.clone() });
        assert!(!run(&[&s2, &renamed], vec![said.clone()]).together(&s2.id, &renamed.id));
        said.push(mb("m-old", &[&s2, &renamed]));
        assert!(run(&[&s2, &renamed], vec![said]).together(&s2.id, &renamed.id));
    }

    #[test]
    fn names_in_other_scripts_neither_merge_nor_part() {
        // Spelled two ways, the same recordings: one artist.
        let (s, d) = (spotify("u", "宇多田ヒカル"), deezer("u", "Hikaru Utada"));
        assert!(run(&[&s, &d], vec![isrcs(&s, &d, 5)]).together(&s.id, &d.id));
        // Spelled the same in Cyrillic, nothing else: two.
        let (k1, k2, k3) = (spotify("k1", "Кино"), deezer("k2", "Кино"), deezer("k3", "Kino"));
        let m = run(&[&k1, &k2, &k3], vec![alike(&k1, &k2), alike(&k1, &k3)]);
        assert_eq!(m.groups.len(), 3);
        // Songs matched by title count in any script, as long as they're real titles.
        let (a, b) = (spotify("a", "Кино"), deezer("b", "Kino"));
        let titles = ["Группа крови", "Кукушка", "Звезда по имени Солнце"];
        let said: Vec<Evidence> = titles.iter().map(|t| Evidence::Shared { a: a.id.clone(), b: b.id.clone(), isrc: None, title: (*t).into(), solo: true }).collect();
        assert!(matches!(run(&[&a, &b], vec![said]).group_of(&a.id).unwrap().links[0].why, Why::Songs(_)));
    }

    #[test]
    fn a_dj_posting_others_mixes_is_none_of_them() {
        let s = spotify("s", "Peggy Gou");
        let dj = soundcloud("djfoo", "DJ Foo", &[("Peggy Gou", 6), ("Ben UFO", 5), ("DJ Foo", 2)]);
        let mut said = songs(&s, &dj, 4);
        said.push(Evidence::SelfLink { from: dj.id.clone(), to: s.id.clone() });
        let m = run(&[&s, &dj], vec![said, alike(&s, &dj)]);
        assert!(!m.together(&s.id, &dj.id));
        assert_eq!(m.why_not(&s.id, &dj.id), Some(WhyNot::NotOwnSongs));
        // A DJ's mixes credit no one: still not their songs.
        let mixes = soundcloud("djbar", "DJ Bar", &[]);
        assert!(!run(&[&s, &mixes], vec![songs(&s, &mixes, 4), vec![Evidence::SelfLink { from: mixes.id.clone(), to: s.id.clone() }]]).together(&s.id, &mixes.id));
    }

    #[test]
    fn not_the_same_artist_outweighs_every_evidence_and_can_be_undone() {
        let (s, d, t) = (spotify("s", "Low"), deezer("d", "Low"), topic("UCt", "Low"));
        let said = || vec![isrcs(&s, &d, 6), isrcs(&d, &t, 6), vec![mb("m-low", &[&s, &t])]];
        assert_eq!(run(&[&s, &d, &t], said()).groups.len(), 1);
        // The Topic channel taken out of the page's group.
        let mut splits = Splits::default();
        let group = vec![s.id.clone(), d.id.clone(), t.id.clone()];
        splits.split(&t.id, &group, 1);
        let m = run_split(&[&s, &d, &t], said(), &splits);
        assert!(m.together(&s.id, &d.id));
        assert!(!m.together(&t.id, &s.id) && !m.together(&t.id, &d.id));
        assert_eq!(m.why_not(&d.id, &t.id), Some(WhyNot::Split));
        // Undone (from either side's page): together again.
        assert!(splits.undo(&s.id, &[t.id.clone()]));
        assert_eq!(run_split(&[&s, &d, &t], said(), &splits).groups.len(), 1);
        assert!(!splits.undo(&s.id, &[t.id.clone()]));
        // Kept as said, across a restart.
        splits.split(&t.id, &group, 2);
        let back: Splits = serde_json::from_str(&serde_json::to_string(&splits).unwrap()).unwrap();
        assert!(back.apart(&s.id, &t.id) && back.apart(&t.id, &d.id) && !back.apart(&s.id, &d.id));
    }

    #[test]
    fn a_musicbrainz_entry_naming_the_wrong_channel_is_outweighed_by_the_songs() {
        // MusicBrainz's "Mitski" lists a Topic channel that is really another artist's,
        // whose own recordings it shares.
        let (s1, s2, t) = (spotify("mitski", "Mitski"), spotify("other", "Mitsuki"), topic("UCt", "Mitsuki"));
        let m = run(&[&s1, &s2, &t], vec![vec![mb("m-mitski", &[&s1, &t]), mb("m-mitsuki", &[&s2])], isrcs(&s2, &t, 5)]);
        assert!(m.together(&s2.id, &t.id));
        assert!(!m.together(&s1.id, &t.id));
        assert_eq!(m.why_not(&s1.id, &t.id), Some(WhyNot::MusicBrainz));
        // A channel two MusicBrainz artists name is linked by neither.
        let c = official("UCc", "Mitski");
        let m = run(&[&s1, &s2, &c], vec![vec![mb("m-mitski", &[&s1, &c]), mb("m-mitsuki", &[&s2, &c])]]);
        assert_eq!(m.groups.len(), 3);
        // Without the songs to say otherwise, a wrong entry is believed: what the
        // listener's "Not the same artist" is for.
        let m = run(&[&s1, &t], vec![vec![mb("m-mitski", &[&s1, &t])]]);
        assert!(m.together(&s1.id, &t.id));
    }

    #[test]
    fn a_chain_is_one_artist_across_services_but_never_through_a_plain_channel() {
        let (s, d, t, o) = (spotify("s", "Arca"), deezer("d", "Arca"), topic("UCt", "Arca"), official("UCo", "Arca"));
        let m = run(&[&s, &d, &t, &o], vec![isrcs(&s, &d, 5), isrcs(&d, &t, 5), vec![platform(&t, &o)]]);
        let g = m.group_of(&s.id).unwrap();
        assert_eq!(g.accounts, vec![s.id.clone(), d.id.clone(), t.id.clone(), o.id.clone()]);
        assert_eq!(g.links.len(), 3);
        // Two artists, each with a link to one plain channel: the channel joins the
        // first, never both together.
        let (a, b) = (spotify("a", "Arca"), deezer("b", "Arka"));
        let c = soundcloud("arca", "Arca", &[("Arca", 10)]);
        let m = run(&[&a, &b, &c], vec![vec![mb("m-1", &[&a, &c])], vec![Evidence::Platform { a: b.id.clone(), b: c.id.clone(), what: "test".into() }]]);
        assert!(!m.together(&a.id, &b.id));
        assert!(m.together(&b.id, &c.id));
        assert_eq!(m.why_not(&a.id, &c.id), Some(WhyNot::ChannelBetween));
        // Two channels on one service only through a third account aren't one.
        let (t1, t2) = (topic("UC1", "Arca"), topic("UC2", "Arca"));
        let m = run(&[&s, &t1, &t2], vec![isrcs(&s, &t1, 6), isrcs(&s, &t2, 5)]);
        assert!(m.together(&s.id, &t1.id) && !m.together(&s.id, &t2.id));
    }

    #[test]
    fn songs_too_few_or_too_common_dont_merge() {
        let (s, d) = (spotify("s", "Bloom"), deezer("d", "Bloom"));
        // Two songs by title: not enough.
        assert_eq!(run(&[&s, &d], vec![songs(&s, &d, 2)]).why_not(&s.id, &d.id), Some(WhyNot::NotEnough));
        // Titles every artist has don't count.
        let common: Vec<Evidence> = ["Intro", "Outro", "Interlude 2", "Untitled", "Track 7"].iter().map(|t| Evidence::Shared { a: s.id.clone(), b: d.id.clone(), isrc: None, title: (*t).into(), solo: true }).collect();
        assert!(!run(&[&s, &d], vec![common]).together(&s.id, &d.id));
        // One recording by ISRC: not enough either.
        assert!(!run(&[&s, &d], vec![isrcs(&s, &d, 1)]).together(&s.id, &d.id));
        // Three by title: one artist.
        assert!(run(&[&s, &d], vec![songs(&s, &d, 3)]).together(&s.id, &d.id));
    }

    #[test]
    fn every_account_is_in_one_group_in_the_order_given() {
        let (a, b, c) = (spotify("a", "A"), deezer("b", "B"), spotify("c", "C"));
        let m = run(&[&a, &b, &c], vec![isrcs(&c, &b, 3)]);
        assert_eq!(m.groups.iter().map(|g| g.accounts.clone()).collect::<Vec<_>>(), vec![vec![a.id.clone()], vec![b.id.clone(), c.id.clone()]]);
        // Evidence about accounts not handed in is ignored.
        let ghost = deezer("ghost", "Ghost");
        assert_eq!(run(&[&a], vec![isrcs(&a, &ghost, 5)]).groups.len(), 1);
    }
}
