//! Crate digging. A crate is a scene: a kind of music from one place and time. Every
//! day a different handful is put forward, each from another part of the world. Inside
//! a crate, less-played songs are nudged forward a little; nowhere else do plays count.

use crate::api::{Card, Track};

pub struct Crate {
    pub name: &'static str,
    /// Where (and roughly when) the music is from.
    pub place: &'static str,
    /// Part of the world, so one day's crates can each come from another.
    pub region: u8,
    /// Broad family of sound, so one day's crates do not all sound alike.
    pub family: u8,
    /// When it is from: bit `e` for `ERAS[e]` (`E60`..`NOW`), every decade it spans.
    /// Said outright for each crate rather than read from its place, which for forty of
    /// them named no time at all.
    pub eras: u8,
    /// What to search YouTube for.
    pub query: &'static str,
    /// A scene that is happening now, rather than a crate of old records.
    pub now: bool,
}

// Regions: 0 West/Central Africa, 1 East/South Africa, 2 North Africa & Middle East,
// 3 South Asia, 4 East & South-East Asia, 5 Europe, 6 Latin America, 7 Caribbean,
// 8 North America, 9 Oceania.
// Families: 0 funk/soul, 1 jazz, 2 rock/psych, 3 electronic, 4 hip-hop, 5 folk/roots, 6 pop.
// Eras, as `ERAS`: before 1970, the 1970s, 80s, 90s, 2000s, the 2010s on, and right now.
pub const E60: u8 = 1;
pub const E70: u8 = 1 << 1;
pub const E80: u8 = 1 << 2;
pub const E90: u8 = 1 << 3;
pub const E00: u8 = 1 << 4;
pub const E10: u8 = 1 << 5;
pub const NOW: u8 = 1 << 6;

const fn c(name: &'static str, place: &'static str, region: u8, family: u8, eras: u8, query: &'static str) -> Crate {
    Crate { name, place, region, family, eras, query, now: false }
}

/// A scene of today.
const fn n(name: &'static str, place: &'static str, region: u8, family: u8, query: &'static str) -> Crate {
    Crate { name, place, region, family, eras: NOW, query, now: true }
}

pub const CRATES: &[Crate] = &[
    c("Afrobeat", "Nigeria, 1970s", 0, 0, E70, "nigerian afrobeat 1970s"),
    c("Highlife", "Ghana, 1960s–70s", 0, 5, E60 | E70, "ghana highlife 1970s"),
    c("Afro-funk", "Benin & Togo, 1970s", 0, 0, E70, "benin afro funk orchestre 1970s"),
    c("Soukous & rumba", "Congo, 1970s", 0, 6, E70, "congolese rumba soukous 1970s"),
    c("Mande guitar", "Mali & Guinea", 0, 5, E70 | E80, "mali guinea orchestre 1970s guitar"),
    c("Makossa", "Cameroon, 1970s–80s", 0, 0, E70 | E80, "cameroon makossa 1980s"),
    c("Coladeira & funaná", "Cape Verde", 0, 5, E70 | E80, "cape verde funana coladeira"),
    c("Ethio-jazz", "Ethiopia, 1970s", 1, 1, E70, "ethio jazz ethiopia 1970s"),
    c("Zamrock", "Zambia, 1970s", 1, 2, E70, "zamrock zambia 1970s"),
    c("Benga", "Kenya, 1970s", 1, 5, E70, "kenya benga 1970s"),
    c("Township jazz", "South Africa", 1, 1, E60 | E70, "south african jazz 1970s township"),
    c("Bubblegum & kwaito", "South Africa, 1980s–90s", 1, 3, E80 | E90, "south african bubblegum kwaito 1980s"),
    c("Taarab", "Zanzibar & the Swahili coast", 1, 5, E60 | E70, "taarab zanzibar"),
    c("Semba & kizomba", "Angola, 1970s", 1, 5, E70, "angola semba 1970s"),
    c("Raï", "Algeria, 1980s", 2, 6, E80, "algerian rai 1980s cassette"),
    c("Gnawa", "Morocco", 2, 5, E70 | E80 | E90, "gnawa morocco guembri"),
    c("Anatolian rock", "Turkey, 1970s", 2, 2, E70, "anadolu rock 1970s turkish psych"),
    c("Cairo pop & shaabi", "Egypt, 1970s–80s", 2, 6, E70 | E80, "egyptian 1970s funk shaabi cassette"),
    c("Funk & pop", "Iran, before 1979", 2, 0, E60 | E70, "iranian funk pop 1970s"),
    c("Lebanese jazz & pop", "Beirut, 1970s–80s", 2, 1, E70 | E80, "lebanese 1970s jazz funk ziad rahbani"),
    c("Dabke & synth", "Syria & the Levant", 2, 3, E90 | E00, "dabke synth syrian wedding"),
    c("Filmi funk", "India, 1970s", 3, 0, E70, "bollywood funk 1970s r d burman"),
    c("Qawwali", "Pakistan", 3, 5, E70 | E80 | E90, "qawwali live"),
    c("Lollywood pop", "Pakistan, 1970s", 3, 6, E70, "pakistani film pop 1970s"),
    c("Baila", "Sri Lanka", 3, 6, E70 | E80, "sri lanka baila 1970s"),
    c("Hindustani classical", "North India", 3, 5, E60 | E70 | E80, "hindustani raga sitar sarod"),
    c("Indo jazz", "India, 1960s–70s", 3, 1, E60 | E70, "indo jazz fusion 1970s"),
    c("City pop", "Japan, 1980s", 4, 6, E80, "japanese city pop 1980s"),
    c("Kankyō ongaku", "Japan, 1980s ambient", 4, 3, E80, "japanese ambient 1980s kankyo ongaku"),
    c("Jazz kissa", "Japan, 1970s", 4, 1, E70, "japanese jazz 1970s three blind mice"),
    c("Molam", "Thailand & Laos", 4, 5, E70 | E80, "molam thai funk 1970s luk thung"),
    c("Cambodian rock", "Phnom Penh, 1960s–70s", 4, 2, E60 | E70, "cambodian rock 1960s"),
    c("Pop yeh yeh", "Singapore & Malaysia, 1960s", 4, 2, E60, "pop yeh yeh 1960s malaysia singapore"),
    c("Dangdut & funk", "Indonesia, 1970s", 4, 0, E70, "indonesian funk 1970s"),
    c("Trot & folk rock", "South Korea, 1970s", 4, 2, E70, "korean psych rock 1970s shin joong hyun"),
    c("Manila sound", "Philippines, 1970s", 4, 6, E70, "manila sound 1970s opm"),
    c("Viet soul & rock", "Saigon, before 1975", 4, 2, E60 | E70, "saigon rock soul 1970s"),
    c("Canto & Mando pop", "Hong Kong & Taiwan, 1980s", 4, 6, E80, "cantopop 1980s"),
    c("Krautrock", "West Germany, 1970s", 5, 2, E70, "krautrock 1970s"),
    c("Italo disco", "Italy, 1980s", 5, 3, E80, "italo disco 1983 12 inch"),
    c("Library music", "Italy & France, 1970s", 5, 1, E70, "italian library music 1970s"),
    c("Chanson & yé-yé", "France, 1960s", 5, 6, E60, "french ye ye 1960s"),
    c("French boogie", "France, 1980s", 5, 0, E80, "french boogie funk 1983"),
    c("Fado", "Portugal", 5, 5, E60 | E70, "fado lisboa guitarra"),
    c("Rebetiko", "Greece", 5, 5, E60, "rebetiko 1930s bouzouki"),
    c("Balkan brass & folk", "The Balkans", 5, 5, E70 | E80 | E90, "balkan brass serbian trubaci"),
    c("Yugo new wave", "Yugoslavia, 1980s", 5, 2, E80, "yugoslav new wave 1980s"),
    c("Soviet jazz & funk", "USSR, 1970s", 5, 1, E70, "soviet jazz funk 1970s melodiya"),
    c("Polish jazz", "Poland, 1960s–70s", 5, 1, E60 | E70, "polish jazz 1970s"),
    c("UK garage & jungle", "London, 1990s", 5, 3, E90, "jungle 1994 white label"),
    c("Northern soul", "England's dance halls", 5, 0, E60 | E70, "northern soul rare 45"),
    c("Nordic folk & jazz", "Scandinavia", 5, 1, E70, "swedish jazz 1970s folk"),
    c("Flamenco & rumba", "Spain, 1970s", 5, 5, E70, "rumba flamenca 1970s gipsy rock"),
    c("Tropicália", "Brazil, late 1960s", 6, 2, E60, "tropicalia 1968"),
    c("Samba soul & MPB", "Brazil, 1970s", 6, 0, E70, "brazilian samba soul 1970s"),
    c("Bossa & samba jazz", "Rio, 1960s", 6, 1, E60, "samba jazz 1960s bossa trio"),
    c("Funk carioca antigo", "Rio's favelas", 6, 3, E90 | E00, "funk carioca antigo 1990s"),
    c("Cumbia", "Colombia", 6, 5, E60 | E70, "cumbia colombiana 1970s discos fuentes"),
    c("Chicha", "Peru, 1970s", 6, 2, E70, "chicha peruana cumbia amazonica 1970s"),
    c("Salsa dura", "Colombia & Venezuela", 6, 0, E70, "salsa dura 1970s"),
    c("Nueva canción & folk", "Chile & Argentina", 6, 5, E60 | E70, "nueva cancion chilena folklore"),
    c("Rock nacional", "Argentina, 1970s", 6, 2, E70, "rock argentino 1970s"),
    c("Candombe", "Uruguay", 6, 0, E70, "candombe beat uruguay 1970s"),
    c("Son & boleros", "Mexico", 6, 5, E60, "son jarocho huasteco"),
    c("Roots reggae", "Jamaica, 1970s", 7, 5, E70, "roots reggae 1970s 7 inch"),
    c("Dub", "Kingston's studios", 7, 3, E70 | E80, "dub 1970s king tubby"),
    c("Rocksteady & ska", "Jamaica, 1960s", 7, 0, E60, "rocksteady 1967"),
    c("Digital dancehall", "Jamaica, 1980s", 7, 4, E80, "dancehall 1985 digital riddim"),
    c("Son & descarga", "Cuba", 7, 1, E60, "descarga cubana 1960s"),
    c("Compas & mizik rasin", "Haiti", 7, 5, E70 | E80, "haiti compas 1970s"),
    c("Calypso & soca", "Trinidad", 7, 5, E60 | E70, "calypso 1970s trinidad soca"),
    c("Zouk & gwo ka", "Guadeloupe & Martinique", 7, 6, E80, "zouk antilles 1980s cadence"),
    c("Deep soul", "The American South, 1960s", 8, 0, E60, "deep soul 45 rare 1960s"),
    c("Spiritual jazz", "USA, 1970s", 8, 1, E70, "spiritual jazz 1970s strata east"),
    c("Private press & loner folk", "USA, 1970s", 8, 5, E70, "private press folk 1970s"),
    c("Boogie & modern soul", "USA, early 1980s", 8, 0, E80, "boogie funk 1982 12 inch"),
    c("Detroit techno & house", "Detroit & Chicago", 8, 3, E80 | E90, "detroit techno 1990s underground"),
    c("Memphis rap tapes", "Memphis, 1990s", 8, 4, E90, "memphis rap 1994 tape"),
    c("Boom bap deep cuts", "New York, 1990s", 8, 4, E90, "underground hip hop 1995 12 inch"),
    c("Gospel funk", "USA, 1970s", 8, 0, E70, "gospel funk 1970s"),
    c("Chopped & screwed", "Houston, 1990s", 8, 4, E90, "houston rap 1990s screwed up click"),
    c("Mobb music & hyphy", "The Bay Area", 8, 4, E90 | E00, "bay area mobb music 1990s rap"),
    c("G-funk deep cuts", "Los Angeles, 1990s", 8, 4, E90, "g-funk 1994 rare west coast"),
    c("Jazz rap & abstract", "USA, 1990s–2000s", 8, 4, E90 | E00, "jazz rap abstract hip hop 1990s underground"),
    c("Rap français", "France, 1990s", 5, 4, E90, "rap francais 1995 classique"),
    c("Grime & UK rap", "London, 2000s", 5, 4, E00, "grime 2004 white label instrumental mc"),
    c("Deutschrap", "Germany, 1990s", 5, 4, E90, "deutscher hip hop 1990s underground"),
    c("Rap nacional", "Brazil, 1990s", 6, 4, E90, "rap nacional anos 90"),
    c("Rap en español", "Latin America & Spain", 6, 4, E90 | E00, "rap en español 1990s underground"),
    c("Japanese hip-hop", "Tokyo, 1990s", 4, 4, E90, "japanese hip hop 1990s underground"),
    c("Hiplife & Galsen rap", "Ghana & Senegal", 0, 4, E90 | E00, "senegal hip hop galsen hiplife ghana"),
    c("Bongo flava & kwaito rap", "East & Southern Africa", 1, 4, E90 | E00, "bongo flava old school tanzania hip hop"),
    c("Desi hip-hop", "India & Pakistan", 3, 4, E00 | E10, "desi hip hop underground"),
    c("Arabic rap", "The Levant & Maghreb", 2, 4, E00 | E10, "arabic rap underground palestine morocco"),
    c("Reggaetón roots", "Puerto Rico, 1990s", 7, 4, E90, "reggaeton underground 1990s the noise playero"),
    c("Aotearoa & Aussie hip-hop", "Oceania", 9, 4, E90 | E00, "new zealand hip hop 1990s 2000s"),
    c("Garage & psych", "USA, 1960s", 8, 2, E60, "garage psych 1967 45"),
    c("Zydeco & swamp pop", "Louisiana", 8, 5, E60 | E70 | E80, "zydeco swamp pop"),
    c("Powwow & Native rock", "First Nations", 8, 5, E70, "native american rock 1970s"),
    c("Québec chanson & prog", "Québec, 1970s", 8, 2, E70, "quebec prog folk 1970s"),
    c("Pacific soul & reggae", "Aotearoa & the Pacific", 9, 0, E70 | E80, "new zealand maori soul funk 1970s"),
    c("Pub rock & post-punk", "Australia, 1980s", 9, 2, E80, "australian post punk 1980s"),
    c("String bands", "Papua New Guinea & Melanesia", 9, 5, E70 | E80, "png string band"),
    c("Hawaiian slack key", "Hawaiʻi", 9, 5, E70, "hawaiian slack key 1970s"),
    // The 2010s: scenes with a beginning and, mostly, an end.
    c("Vaporwave", "The internet, 2010s", 8, 3, E10, "vaporwave 2012 album"),
    c("Cloud rap", "USA & Sweden, 2010s", 8, 4, E10, "cloud rap 2012 underground"),
    c("Chicago drill & early trap", "Chicago & Atlanta, early 2010s", 8, 4, E10, "chicago drill 2012 mixtape"),
    c("Witch house", "USA, around 2010", 8, 3, E10, "witch house 2010"),
    c("Chillwave", "USA, around 2010", 8, 6, E10, "chillwave 2010"),
    c("Footwork & juke", "Chicago, 2010s", 8, 3, E10, "chicago footwork juke 2013"),
    c("Gqom", "Durban, 2010s", 1, 3, E10, "gqom durban 2016"),
    c("Shangaan electro", "Limpopo, around 2010", 1, 3, E10, "shangaan electro 2010"),
    c("Singeli", "Dar es Salaam, 2010s", 1, 3, E10, "singeli dar es salaam"),
    c("Azonto & early afrobeats", "Ghana & Nigeria, early 2010s", 0, 6, E10, "azonto 2012 ghana naija"),
    c("Batida & kuduro", "Lisbon, 2010s", 5, 3, E10, "batida lisboa kuduro principe"),
    c("PC Music & bubblegum bass", "London, 2010s", 5, 3, E10, "pc music bubblegum bass 2014"),
    c("UK funky & bassline", "England, around 2010", 5, 3, E00 | E10, "uk funky 2009 bassline"),
    c("Cumbia digital", "Buenos Aires, 2010s", 6, 3, E10, "cumbia digital zzk"),
    c("Reggae revival", "Jamaica, 2010s", 7, 5, E10, "reggae revival 2013 jamaica"),
    c("K-indie", "Seoul, 2010s", 4, 2, E10, "korean indie band 2010s hongdae"),
    c("Indian indie", "India, 2010s", 3, 2, E10, "indian indie rock 2010s"),
    c("Aussie psych revival", "Australia, 2010s", 9, 2, E10, "australian psych rock 2012"),
    // What is being made now.
    n("UK drill", "London", 5, 4, "uk drill"),
    n("New York drill", "Brooklyn & the Bronx", 8, 4, "ny drill sample drill"),
    n("Rage & plugg", "USA, online", 8, 4, "rage plugg underground rap"),
    n("Underground rap", "USA, 2020s", 8, 4, "underground rap 2020s"),
    n("New boom bap & drumless", "Buffalo & beyond", 8, 4, "griselda drumless boom bap new"),
    n("Detroit & Flint rap", "Michigan", 8, 4, "detroit rap flint rap"),
    n("Phonk", "Memphis, by way of the internet", 8, 4, "phonk"),
    n("Jersey club rap", "New Jersey", 8, 4, "jersey club rap"),
    n("UK rap & afroswing", "Britain", 5, 4, "uk rap afroswing"),
    n("Drill & cloud français", "France", 5, 4, "rap francais drill cloud"),
    n("Trap latino", "Latin America", 6, 4, "trap latino"),
    n("K-hip-hop", "Seoul", 4, 4, "korean hip hop khh"),
    n("Indian hip-hop", "Mumbai & Delhi", 3, 4, "indian hip hop rap"),
    n("Afro rap & asakaa", "Ghana & Nigeria", 0, 4, "asakaa ghana drill afro rap"),
    n("Drum & bass", "Britain & beyond", 5, 3, "drum and bass"),
    n("Liquid & new jungle", "Britain", 5, 3, "liquid drum and bass jungle"),
    n("UK garage & speed garage", "Britain", 5, 3, "uk garage speed garage"),
    n("House & tech house", "Clubs everywhere", 5, 3, "house music tech house"),
    n("Hard techno", "Berlin & the Netherlands", 5, 3, "hard techno"),
    n("Dubstep & 140", "Britain & USA", 5, 3, "dubstep 140 deep dubstep"),
    n("Bootlegs & club edits", "Songs you know, flipped", 5, 3, "bootleg edit dnb garage house"),
    n("Amapiano", "South Africa", 1, 3, "amapiano"),
    n("Afro house & 3-step", "South Africa", 1, 3, "afro house 3 step"),
    n("Baile funk", "Brazil", 6, 3, "funk brasileiro mandelao automotivo"),
    n("Jersey & Philly club", "USA", 8, 3, "jersey club"),
    n("Breakcore & hyperpop", "The internet", 8, 3, "breakcore hyperpop"),
    n("Japanese club & future funk", "Japan", 4, 3, "future funk japanese club music"),
    n("Afrobeats", "Nigeria & Ghana", 0, 6, "afrobeats"),
    n("Alté", "Lagos", 0, 6, "alte nigerian music"),
    n("K-pop", "Seoul", 4, 6, "kpop"),
    n("J-pop & Vocaloid", "Japan", 4, 6, "jpop vocaloid"),
    n("Reggaetón & dembow", "Puerto Rico & the Dominican Republic", 7, 6, "reggaeton dembow"),
    n("Dancehall", "Jamaica", 7, 6, "dancehall"),
    n("Bedroom & alt pop", "Online", 8, 6, "bedroom pop alt pop"),
    n("Arabic pop & mahraganat", "Egypt & the Levant", 2, 6, "mahraganat arabic pop"),
    n("Alt R&B", "USA & Britain", 8, 0, "alternative r&b"),
    n("Neo-soul", "USA & Britain", 8, 0, "neo soul"),
    n("Modern funk", "Los Angeles", 8, 0, "modern funk boogie"),
    n("New London jazz", "London", 5, 1, "uk jazz london new"),
    n("Beat scene & jazz beats", "Los Angeles", 8, 1, "beat scene jazz beats instrumental"),
    n("Shoegaze revival", "Online", 8, 2, "shoegaze new bands"),
    n("Post-punk", "Britain & Ireland", 5, 2, "post punk new bands"),
    n("Indie rock", "USA & Britain", 8, 2, "indie rock"),
    n("Midwest emo & math rock", "USA", 8, 2, "midwest emo math rock"),
    n("Japanese indie & math rock", "Japan", 4, 2, "japanese indie rock math rock"),
    n("Indie folk", "USA & Britain", 8, 5, "indie folk"),
    n("Corridos tumbados", "Mexico", 6, 5, "corridos tumbados"),
    n("Desert blues", "The Sahara", 0, 5, "tuareg desert blues tishoumaren"),
    n("Aussie & Kiwi indie", "Oceania", 9, 2, "australian indie rock new zealand indie"),
];

pub const REGIONS: [&str; 10] = ["West & Central Africa", "East & Southern Africa", "North Africa & the Middle East", "South Asia", "East & South-East Asia", "Europe", "Latin America", "The Caribbean", "North America", "Oceania & the Pacific"];

pub const FAMILIES: [&str; 7] = ["Funk & soul", "Jazz", "Rock & psych", "Electronic", "Hip-hop", "Folk & roots", "Pop"];
/// Which families sit next to each one: where a listener of one is led next.
const NEXT_DOOR: [&[u8]; 7] = [&[1, 4, 6], &[0, 4, 5], &[5, 0, 6], &[4, 0, 6], &[0, 1, 3], &[1, 2, 0], &[0, 3, 2]];
/// Words that name a family of sound: in the genres and styles kept of an artist
/// (`genres`: Discogs' "Funk / Soul", "Afrobeats", "Hard Bop"), in a song's title, in
/// what was turned down. Scenes are named as their own people name them, not only in
/// English ("amapiano", "reggaetón", "cumbia"): an artist from one is of its family.
/// (A scene is of the family its crate is: "afrobeats" is pop, "afrobeat" funk.)
const KINDS: [&[&str]; 7] = [
    &["soul", "funk", "r&b", "rnb", "motown", "disco", "boogie", "gospel", "afrobeat", "samba", "mpb", "salsa", "makossa"],
    &["jazz", "bossa", "bebop", "fusion", "swing", "bop", "big band"],
    &["rock", "punk", "metal", "psych", "indie", "grunge", "shoegaze", "emo", "krautrock", "new wave", "psychedelic"],
    &["techno", "house", "electronic", "edm", "drum and bass", "dnb", "jungle", "garage", "ambient", "synth", "dubstep", "trance", "electro", "downtempo", "idm", "breakbeat", "trip hop", "amapiano", "gqom", "kwaito", "footwork", "vaporwave", "breakcore", "hyperpop", "baile funk"],
    &["hip hop", "hip-hop", "hiphop", "rap", "freestyle", "trap", "boom bap", "drill", "grime", "cypher", "phonk", "gangsta", "crunk", "g-funk"],
    &["folk", "reggae", "roots", "country", "blues", "traditional", "acoustic", "world music", "bluegrass", "americana", "highlife", "cumbia", "flamenco", "fado", "celtic", "dub", "ska", "rocksteady", "calypso", "african", "qawwali", "gnawa", "corridos"],
    // ("Hits" and "chart" were tried: every artist has a greatest hits playlist.)
    &["pop", "k-pop", "kpop", "j-pop", "afrobeats", "afropop", "reggaeton", "reggaetón", "dancehall", "bollywood", "chanson", "schlager", "soukous", "zouk", "mandopop", "cantopop"],
];

/// How much of each family of sound some words name (`KINDS`), counted.
fn kinds_in(text: &str) -> [f32; 7] {
    let mut out = [0.0f32; 7];
    for (o, words) in out.iter_mut().zip(KINDS) {
        *o = words.iter().map(|w| said(text, w)).sum::<usize>() as f32;
    }
    out
}

/// What to search for to hear what is being made now in each family.
const NOW_WORDS: [&[&str]; 7] = [&["r&b", "neo soul"], &["jazz"], &["indie rock"], &["drum and bass", "house", "uk garage"], &["rap", "hip hop"], &["indie folk"], &["pop"]];

/// How often `word` is said in `text` as a word of its own ("rap", not "trap").
fn said(text: &str, word: &str) -> usize {
    text.match_indices(word).filter(|(at, _)| !text[..*at].chars().next_back().is_some_and(char::is_alphanumeric) && !text[at + word.len()..].chars().next().is_some_and(char::is_alphanumeric)).count()
}

/// How much each family of sound some words name: a song's title and album, say. A
/// song from a crate is that crate's family outright (its album is the crate's name).
pub fn families_in(text: &str) -> [f32; 7] {
    let text = text.to_lowercase();
    let mut out = [0.0f32; 7];
    if let Some(cr) = CRATES.iter().find(|c| text.contains(&c.name.to_lowercase())) {
        out[cr.family as usize] = 2.0;
        return out;
    }
    kinds_in(&text)
}

fn artist_kinds_file() -> std::path::PathBuf {
    crate::config::dir().join("artist-kinds.json")
}

/// The families of sound an artist makes, 0 to 1 each and summing to 1 (or all 0
/// when nothing says): from the names of the playlists people file them in, looked
/// up once and remembered.
static KNOWN_KINDS: std::sync::Mutex<Option<std::collections::HashMap<String, [f32; 7]>>> = std::sync::Mutex::new(None);

fn read_kinds() -> std::collections::HashMap<String, [f32; 7]> {
    std::fs::read(artist_kinds_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// An artist's families of sound (see `artist_families`) as already known here: never
/// looked up.
pub fn artist_families_known(artist: &str) -> Option<[f32; 7]> {
    KNOWN_KINDS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(read_kinds).get(&crate::lyrics::norm(artist)).copied()
}

pub fn artist_families(artist: &str) -> [f32; 7] {
    use KNOWN_KINDS as KNOWN;
    let key = crate::lyrics::norm(artist);
    let read = read_kinds;
    // One look-up per artist at a time: another asking meanwhile waits for it.
    static ASKING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    static DONE: std::sync::Condvar = std::sync::Condvar::new();
    {
        let mut asking = ASKING.lock().unwrap_or_else(|e| e.into_inner());
        while asking.contains(&key) {
            asking = DONE.wait(asking).unwrap_or_else(|e| e.into_inner());
        }
        if let Some(found) = KNOWN.lock().unwrap().get_or_insert_with(read).get(&key) {
            return *found;
        }
        asking.push(key.clone());
    }
    struct Asked(String);
    impl Drop for Asked {
        fn drop(&mut self) {
            ASKING.lock().unwrap_or_else(|e| e.into_inner()).retain(|k| *k != self.0);
            DONE.notify_all();
        }
    }
    let _asked = Asked(key.clone());
    let filed: String = crate::youtube::playlists_listed(artist).iter().map(|p| p.name.to_lowercase()).collect::<Vec<_>>().join(" | ");
    let Some(found) = kinds_filed(&filed) else {
        return [0.0; 7]; // not found, or not reachable now: asked again next time
    };
    let mut known = KNOWN.lock().unwrap();
    let all = known.get_or_insert_with(read);
    all.insert(key, found);
    if let Ok(json) = serde_json::to_vec(&*all) {
        let _ = crate::config::save(artist_kinds_file(), json);
    }
    found
}

/// An artist's families of sound from the names of the playlists people file them in
/// (`filed`: lower case, joined), summing to 1, or all 0 when none names a family.
/// None when no playlist was listed at all: nothing was learned.
fn kinds_filed(filed: &str) -> Option<[f32; 7]> {
    if filed.is_empty() {
        return None;
    }
    let mut found = kinds_in(filed);
    let total: f32 = found.iter().sum();
    if total > 0.0 {
        found.iter_mut().for_each(|f| *f /= total);
    }
    Some(found)
}

/// What working out the listener's taste (`listened`) learned of each artist on its
/// way (`learned`: each artist, boiled down, with their families of sound) is
/// remembered as `artist_families` remembers it: what is turned down or skipped of
/// theirs then holds their families back (`artist_families_known`) without a question
/// to YouTube. One already known stays as it was looked up.
fn note_kinds(learned: Vec<(String, [f32; 7])>) {
    if learned.is_empty() {
        return;
    }
    let mut known = KNOWN_KINDS.lock().unwrap_or_else(|e| e.into_inner());
    let all = known.get_or_insert_with(read_kinds);
    let before = all.len();
    for (key, kinds) in learned {
        all.entry(key).or_insert(kinds);
    }
    if all.len() > before
        && let Ok(json) = serde_json::to_vec(&*all)
    {
        let _ = crate::config::save(artist_kinds_file(), json);
    }
}

/// What a played song says about the listener: its artist, or, for an upload named by
/// its channel alone (a mix channel is not an artist), the kind of music its title
/// names. Nothing when neither is known.
pub fn subject(t: &Track) -> Option<String> {
    let (artist, _, sure) = crate::lyrics::wanted(t);
    // Who it features is not who it is by: "Aaliyah feat. DMX" is Aaliyah. A comma
    // stays, as it may be in the artist's name ("Earth, Wind & Fire"): the catalogue
    // tells one artist from two (`catalog::lead`).
    let lower = artist.to_lowercase();
    let end = [" feat", " ft.", " ft ", " featuring"].iter().filter_map(|w| lower.find(w)).min().filter(|at| artist.is_char_boundary(*at)).unwrap_or(artist.len());
    let artist = artist[..end].trim().to_owned();
    if sure {
        return Some(artist).filter(|a| a.len() > 1);
    }
    let title = t.name.to_lowercase();
    if let Some(kind) = KINDS.iter().flat_map(|words| words.iter()).find(|w| !["acoustic", "traditional"].contains(w) && said(&title, w) > 0) {
        return Some((*kind).to_owned());
    }
    // A single song on a channel is most likely the artist's own.
    (t.duration_ms < 900_000 && artist.len() > 1).then_some(artist)
}

/// The kinds of music to look for news of, the listener's own first.
pub fn terms() -> Vec<&'static str> {
    terms_of(taste())
}

/// `terms` for a taste.
fn terms_of(taste: [f32; 7]) -> Vec<&'static str> {
    let mut families: Vec<usize> = (0..7).filter(|f| taste[*f] >= 0.2).collect();
    families.sort_by(|a, b| taste[*b].total_cmp(&taste[*a]));
    if families.is_empty() {
        families = vec![4, 6, 3];
    }
    (0..3).flat_map(|i| families.iter().take(3).filter_map(move |f| NOW_WORDS[*f].get(i).copied()).collect::<Vec<_>>()).collect()
}

/// What is trending around what was played here lately.
pub fn trending() -> crate::youtube::Trending {
    crate::limits::labelled("trending", trending_now)
}

/// Whether nothing was ever played here: Home then has nothing of the listener's to go
/// by, and is kept to a few requests (`NEWCOMERS_ASKS`) so that the first song they play
/// isn't behind dozens of them. YouTube holds a guest who asks in bursts.
pub fn newcomer() -> bool {
    crate::HISTORY.read(|history| history.is_empty())
}

/// The most a newcomer's Home asks of YouTube, all told: three searches for what is
/// popular, and one for each of its two rows of songs.
#[cfg(test)]
pub const NEWCOMERS_ASKS: usize = 6;

/// Runs `f` with no music check spent (see `youtube::music_only`), if `newcomer`: what
/// YouTube hasn't been asked about is shown, as when the hour's checks are used up.
fn unchecked_if<R>(newcomer: bool, f: impl FnOnce() -> R) -> R {
    if newcomer { crate::limits::with_tag(crate::limits::Tag { unchecked: true, ..crate::limits::tag() }, f) } else { f() }
}

/// Home's shelves around `seeds` (see `youtube::home_shelves`): a newcomer's, whose seeds
/// are what their Spotify account played lately, spend no music check either.
pub fn home_shelves(seeds: &[Track]) -> crate::youtube::HomeShelves {
    unchecked_if(newcomer(), || crate::youtube::home_shelves(seeds))
}

fn trending_now() -> crate::youtube::Trending {
    unchecked_if(newcomer(), trending_found)
}

fn trending_found() -> crate::youtube::Trending {
    let played = history();
    let mut subjects: Vec<String> = Vec::new();
    for s in played.iter().filter_map(subject) {
        if subjects.len() < 6 && !subjects.iter().any(|k| k.eq_ignore_ascii_case(&s)) {
            subjects.push(s);
        }
    }
    let terms = terms();
    // SoundCloud is where edits live: it is asked alongside, and its answers are mixed
    // in one to YouTube's two.
    const FLIP: [&str; 6] = ["mashup", "remix", "edit", "flip", "bootleg", "blend"];
    let ok = |t: &Track, plays: u64| plays >= 2_000 && !unwanted(t) && !played.iter().any(|h| h.uri == t.uri);
    let (mut found, flips) = crate::pool::scope(|s| {
        let flips: Vec<_> = subjects.iter().take(3).map(|about| s.spawn(move || (about.to_lowercase(), crate::youtube::sound_search(&format!("{about} remix"), 12)))).collect();
        let found = crate::youtube::trending(&subjects, &terms, &played);
        (found, flips.into_iter().filter_map(|j| j.join().ok()).collect::<Vec<_>>())
    });
    // The artists and the kinds of music take turns.
    let in_turn = |lists: Vec<Vec<Track>>| -> Vec<Card> {
        let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
        (0..longest).flat_map(|i| lists.iter().filter_map(move |l| l.get(i))).map(crate::youtube::video_card).collect()
    };
    let in_turn = |lists: Vec<Vec<Track>>| in_turn(lists.into_iter().map(crate::youtube::sound_playable).collect());
    let flips = in_turn(flips.into_iter().map(|(about, list)| {
        list.into_iter().filter(|(t, plays)| {
            let title = t.name.to_lowercase();
            ok(t, *plays) && (90_000..=600_000).contains(&t.duration_ms) && FLIP.iter().any(|w| title.contains(w)) && (crate::youtube::credits(&title, &about) || crate::youtube::credits(&t.artists.to_lowercase(), &about))
        }).map(|(t, _)| t).take(4).collect()
    }).collect());
    let same = |a: &Card, b: &Card| crate::lyrics::norm(&a.name) == crate::lyrics::norm(&b.name);
    found.flips = crate::youtube::blend(std::mem::take(&mut found.flips), flips, same);
    found
}

/// How a seed song's "similar" candidates are sourced, by URI kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimilarKind {
    Video,
    Sound,
    Spotify,
    Record,
}

/// Dispatches a URI to its true similarity source so catalogue records (`deezer:`,
/// `discogs:`, `local:`) never fall into `dig::similar` and return empty.
pub fn similar_kind(uri: &str) -> SimilarKind {
    if crate::youtube::is_video(uri) {
        SimilarKind::Video
    } else if crate::youtube::is_sound(uri) {
        SimilarKind::Sound
    } else if uri.starts_with("spotify:track:") {
        SimilarKind::Spotify
    } else {
        SimilarKind::Record
    }
}

/// Dispatches `t` to its similarity source with injectable providers (for unit testing).
pub(crate) fn similar_for_with(
    t: &Track,
    video_or_sound: impl FnOnce(&Track) -> Vec<Track>,
    spotify: impl FnOnce(&Track) -> Vec<Track>,
    record: impl FnOnce(&Track) -> Vec<Track>,
) -> Vec<Track> {
    let found = match similar_kind(&t.uri) {
        SimilarKind::Video | SimilarKind::Sound => return video_or_sound(t),
        SimilarKind::Spotify => {
            let s = spotify(t);
            if s.is_empty() { record(t) } else { s }
        }
        SimilarKind::Record => record(t),
    };
    let allowed = track_modifiers(t);
    found.into_iter().filter(|x| !unwanted(x) && !strays_modifier_allowed(&allowed, x)).collect()
}

/// Similar songs for any track URI kind: `dig::similar` for YouTube/SoundCloud uploads,
/// Spotify station (with catalogue fallback) for Spotify tracks, and Deezer
/// `catalog::station_of` for `deezer:`/`discogs:`/local records.
pub fn similar_for(t: &Track, spotify: impl FnOnce(&Track) -> Vec<Track>) -> Vec<Track> {
    similar_for_with(t, similar, spotify, crate::catalog::station_of)
}

/// What plays after this song where it comes from: YouTube's mix for a video,
/// SoundCloud's related tracks for a SoundCloud track. Without what was turned down,
/// and without what strays from the song (see `strays`).
pub fn similar(t: &Track) -> Vec<Track> {
    let found = if crate::youtube::is_sound(&t.uri) {
        crate::youtube::sound_related(t)
    } else if crate::youtube::is_video(&t.uri) {
        crate::youtube::mix(t.uri.trim_start_matches("youtube:"))
    } else {
        Vec::new()
    };
    let regional = regional_ok();
    found.into_iter().filter(|x| !unwanted(x) && !strays(t, x, regional)).collect()
}

/// Whether this listener wants regional uploads suggested (see `youtube::elsewhere`),
/// as their own listening shows: they saved one, or listened through (a minute or
/// more) to three different ones. One that slipped in and was skipped is not enough,
/// or it would bring a run of them.
pub fn regional_ok() -> bool {
    let plays = crate::stats::shared();
    let listens: Vec<(&str, &str, &str)> = plays.iter().rev().take(600).filter(|p| p.ms >= 60_000).map(|p| (p.uri.as_str(), p.name.as_str(), p.artist.as_str())).collect();
    wants_regional(&crate::youtube::saved(), &listens)
}

/// `regional_ok` for these saved songs and listens (uri, title, artist).
fn wants_regional(saved: &[Track], listens: &[(&str, &str, &str)]) -> bool {
    let regional = |name: &str, by: &str| crate::youtube::elsewhere(&format!(" {name} {by} ").to_lowercase());
    let mut heard: Vec<&str> = listens.iter().filter(|(_, name, by)| regional(name, by)).map(|(uri, _, _)| *uri).collect();
    heard.sort_unstable();
    heard.dedup();
    saved.iter().any(|t| regional(&t.name, &t.artists)) || heard.len() >= 3
}

/// Speed, pitch, and audio-effect modifier groups filtered universally across all
/// suggestion sources (Spotify, Deezer, YouTube, SoundCloud) unless the seed track or
/// playlist carries that modifier.
pub const MODIFIER_GROUPS: [(&str, &[&str]); 6] = [
    ("slowed", &["slowed"]),
    ("reverb", &["reverb"]),
    ("sped_up", &["sped up", "sped-up", "speed up"]),
    ("nightcore", &["nightcore"]),
    ("8d", &["8d audio", "8d"]),
    ("pitched", &["pitched"]),
];

/// Modifier groups present in `text` (case-insensitive, word-bounded).
pub fn text_modifiers(text: &str) -> Vec<&'static str> {
    let lower = format!(" {text} ").to_lowercase();
    MODIFIER_GROUPS.iter().filter(|(_, words)| words.iter().any(|w| said(&lower, w) > 0)).map(|(group, _)| *group).collect()
}

/// Modifier groups carried by track `t` (checking title, artists, and album).
pub fn track_modifiers(t: &Track) -> Vec<&'static str> {
    text_modifiers(&format!("{} {} {}", t.name, t.artists, t.album))
}

/// True when `x` carries any speed/pitch/effect modifier not present in `allowed`.
pub fn strays_modifier_allowed(allowed: &[&str], x: &Track) -> bool {
    track_modifiers(x).into_iter().any(|m| !allowed.contains(&m))
}

/// True when `x` carries any speed/pitch/effect modifier not present on `seed`.
pub fn strays_modifier(seed: &Track, x: &Track) -> bool {
    strays_modifier_allowed(&track_modifiers(seed), x)
}

/// Whether `x` strays from what the listener wants after the song `seed`: a mashup, a
/// sped-up/slowed/reverb/nightcore/8d/pitched copy or an AI cover after a song that is
/// none of those (after a mashup, more mashups are fair), or a regional upload (see
/// `youtube::elsewhere`) unless `regional` (see `regional_ok`).
pub fn strays(seed: &Track, x: &Track, regional: bool) -> bool {
    const COPIES: [&str; 10] = ["karaoke", "mashup", "mash up", "bootleg", "nonstop", "non stop", "jukebox", "ai cover", "ai version", "suno"];
    let text = |t: &Track| format!(" {} {} ", t.name, t.artists).to_lowercase();
    let (seed_text, x_text) = (text(seed), text(x));
    let copy = |s: &str| COPIES.iter().any(|w| said(s, w) > 0);
    strays_modifier(seed, x) || (copy(&x_text) && !copy(&seed_text)) || (!regional && crate::youtube::elsewhere(&x_text))
}

/// How much of each family of sound the listener plays, from 0 to 1, worked out from
/// what noobify already knows of them (`listened`): nobody is asked.
pub fn taste() -> [f32; 7] {
    let mut weights = listened();
    // What the listener turned down counts against its family of sound, at once.
    for (w, off) in weights.iter_mut().zip(put_off()) {
        *w *= 1.0 - off.min(0.8);
    }
    weights
}

/// What the listener said they are not interested in, as (kind, key, label): kind 0 is
/// one song or cover (the key is its id), 1 an artist or channel (its name boiled
/// down), 2 a crate (its name). The label is what to show for it. A song turned down
/// also comes as `SONG_AS_NAMED` (see `song_passes`).
static PASSED: std::sync::RwLock<Option<Vec<(u8, String, String)>>> = std::sync::RwLock::new(None);

fn passed_file() -> std::path::PathBuf {
    crate::config::dir().join("not-interested.json")
}

pub fn passed() -> Vec<(u8, String, String)> {
    if let Some(known) = &*PASSED.read().unwrap() {
        return known.clone();
    }
    let read: Vec<(u8, String, String)> = std::fs::read(passed_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    *PASSED.write().unwrap() = Some(read.clone());
    read
}

fn set_passed(list: Vec<(u8, String, String)>) {
    if let Ok(json) = serde_json::to_vec(&list) {
        let _ = crate::config::save(passed_file(), json);
    }
    *PASSED.write().unwrap() = Some(list);
    crate::taste::bump_generation();
}

/// A song turned down, by its artist and title boiled down (`song_key`), so the same
/// recording under another id (Spotify's, SoundCloud's, another upload) is left out
/// too. Kept beside the song's own entry (kind 0) as its own entry, with that entry's
/// key as the label: the file stays a list of three, which an older noobify reads (and
/// passes over, matching no crate by it); a list from before has none, and its songs
/// are still known by id. Not shown on its own: it goes with its song (see `unpass`).
pub const SONG_AS_NAMED: u8 = 3;

/// What turning down the song `t` notes (see `pass`): the song by its id, labelled as
/// shown, and by its artist and title when both are known.
pub fn song_passes(t: &Track) -> Vec<(u8, String, String)> {
    let mut out = vec![(0, t.uri.clone(), format!("{} - {}", t.artists, t.name))];
    out.extend(as_named(t, &t.uri));
    out
}

/// The song `t`'s entry by artist and title (`SONG_AS_NAMED`), with `id` the key of its
/// own entry; none when its artist or title is not known.
fn as_named(t: &Track, id: &str) -> Option<(u8, String, String)> {
    let key = song_key(t);
    (!key.starts_with('|') && !key.ends_with('|')).then(|| (SONG_AS_NAMED, key, id.trim_start_matches("youtube:").to_owned()))
}

/// The song a song's card is (`youtube::video_card`, `catalog::song_card`), as far as
/// the card tells (the same reading as its play button's): a record by its id, a
/// YouTube video or SoundCloud track by its link, with its title and artist. None for
/// any other card.
pub fn card_song(c: &Card) -> Option<Track> {
    let uri = if crate::youtube::is_record(&c.id) {
        c.id.clone()
    } else if let Some(id) = c.id.split("v=").nth(1).filter(|id| id.len() == 11) {
        format!("youtube:{id}")
    } else if let Some(id) = c.id.split("soundcloud.com/tracks/").nth(1).filter(|id| !id.is_empty() && id.chars().all(|ch| ch.is_ascii_digit())) {
        format!("soundcloud:{id}")
    } else {
        return None;
    };
    Some(Track { uri, name: c.name.clone(), artists: c.sub.rsplit(" · ").next().unwrap_or_default().to_owned(), credits: c.by.clone(), ..Default::default() })
}

/// What turning down a song's card notes: the card by its id, as before, and the song
/// by its artist and title (see `song_passes`), when the card says them.
pub fn card_passes(c: &Card) -> Vec<(u8, String, String)> {
    let mut out = vec![(0, c.id.clone(), if c.sub.is_empty() { c.name.clone() } else { format!("{} - {}", c.sub, c.name) })];
    out.extend(card_song(c).and_then(|t| as_named(&t, &c.id)));
    out
}

/// Whether a card on Home or the crates page was turned down: by its id, by whoever
/// made it (an artist's card, `artist`, by its name), and a song's card (`song`) also
/// as that song under any id, as a row of songs is (`passed_over`).
pub fn card_turned_down(list: &[(u8, String, String)], c: &Card, artist: bool, song: bool) -> bool {
    turned_down(list, &c.id, if artist { &c.name } else { &c.sub }) || (song && card_song(c).is_some_and(|t| passed_over(list, &t)))
}

/// Notes that the listener is not interested in this song, artist or crate.
pub fn pass(kind: u8, key: &str, label: &str) {
    let key = if kind == 1 { crate::lyrics::norm(key) } else { key.trim_start_matches("youtube:").to_owned() };
    let mut list = passed();
    // (A crate turned down is no longer one kept.)
    if kind == 2 && is_liked_crate(&key) {
        set_liked_crates(liked_crates().into_iter().filter(|n| *n != key).collect());
    }
    if !key.is_empty() && !list.iter().any(|(k, id, _)| *k == kind && *id == key) {
        list.push((kind, key.clone(), label.to_owned()));
        set_passed(list);
    }
    if !key.is_empty() && kind != SONG_AS_NAMED {
        crate::taste::record_not_interested(kind, &key, label);
    }
}

/// The crates the listener saved (a heart on a crate's card or page), by name, in the
/// order saved.
static LIKED_CRATES: std::sync::RwLock<Option<Vec<String>>> = std::sync::RwLock::new(None);

fn liked_crates_file() -> std::path::PathBuf {
    crate::config::dir().join("liked-crates.json")
}

pub fn liked_crates() -> Vec<String> {
    if let Some(known) = &*LIKED_CRATES.read().unwrap() {
        return known.clone();
    }
    let kept: Vec<String> = std::fs::read(liked_crates_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    // (One saved under the name of a crate that went into another is that one, once.)
    let mut read: Vec<String> = Vec::new();
    for name in kept {
        let name = RENAMED.iter().find(|(was, _)| *was == name).map_or(name, |(_, is)| (*is).to_owned());
        if !read.contains(&name) {
            read.push(name);
        }
    }
    *LIKED_CRATES.write().unwrap() = Some(read.clone());
    read
}

fn set_liked_crates(list: Vec<String>) {
    if let Ok(json) = serde_json::to_vec(&list) {
        let _ = crate::config::save(liked_crates_file(), json);
    }
    *LIKED_CRATES.write().unwrap() = Some(list);
}

pub fn is_liked_crate(name: &str) -> bool {
    liked_crates().iter().any(|n| n == name)
}

/// Saves a crate (`on`), or takes it out of those saved. A crate saved is no longer one
/// the listener said they are not interested in.
pub fn like_crate(name: &str, on: bool) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    let mut list = liked_crates();
    let had = list.iter().any(|n| n == name);
    if on {
        if passed().iter().any(|(k, key, _)| *k == 2 && key == name) {
            let mut left = passed();
            left.retain(|(k, key, _)| !(*k == 2 && key == name));
            set_passed(left);
        }
        if !had {
            list.push(name.to_owned());
            set_liked_crates(list);
        }
        crate::taste::record_crate_like(name);
    } else if had {
        list.retain(|n| n != name);
        set_liked_crates(list);
    }
}

/// Takes one of those back (all of them when `key` is None), a song with its entry by
/// artist and title (see `SONG_AS_NAMED`), and clears any mirrored negative penalty in
/// `TasteModel` so un-blocking an artist/crate/song recovers immediately.
pub fn unpass(key: Option<&str>) {
    let before = passed();
    let after = unpassed(before.clone(), key);
    let removed: Vec<(u8, String, String)> = before.into_iter().filter(|e| !after.contains(e)).collect();
    set_passed(after);
    crate::taste::record_unpass(&removed);
    crate::taste::bump_generation();
}

/// `list` less what `unpass` takes back.
fn unpassed(mut list: Vec<(u8, String, String)>, key: Option<&str>) -> Vec<(u8, String, String)> {
    list.retain(|(kind, k, label)| key.is_some_and(|key| key != k && !(*kind == SONG_AS_NAMED && key == label)));
    list
}

/// What the listener turned down that is shown to them (see `SONG_AS_NAMED`).
pub fn passed_shown() -> Vec<(u8, String, String)> {
    passed().into_iter().filter(|(kind, ..)| *kind != SONG_AS_NAMED).collect()
}

/// Whether something with this id, by this artist or uploader, was turned down.
/// `by` is a credit as shown, one artist or several (see `catalog::credited`).
pub fn turned_down(list: &[(u8, String, String)], id: &str, by: &str) -> bool {
    // (A cover from SoundCloud says so before the name.)
    turned_down_as(list, id, "", &crate::catalog::readings(by.rsplit(" · ").next().unwrap_or_default()))
}

/// `turned_down`, with the artist's names (boiled down) known, and the song's artist and
/// title (`song_key`, or nothing for what isn't a song).
fn turned_down_as(list: &[(u8, String, String)], id: &str, song: &str, names: &[String]) -> bool {
    let id = id.trim_start_matches("youtube:");
    list.iter().any(|(kind, key, _)| match *kind {
        0 => key == id,
        1 => names.iter().any(|n| !n.is_empty() && n == key),
        SONG_AS_NAMED => !song.is_empty() && key == song,
        _ => id.strip_prefix("crate:") == Some(key.as_str()),
    })
}

fn song_key(t: &Track) -> String {
    crate::taste::song_key(t)
}

/// Notes that a song was skipped soon after it began (`early`), or heard to its end,
/// routed into the continuous local `TasteModel`. Liked/saved songs are protected across
/// platforms by normalized `song_key` (never penalized).
#[cfg(test)]
pub fn heard_out(t: &Track, early: bool) {
    let (heard_ms, reason) = if early {
        (5_000, crate::taste::LeaveReason::ManualNext)
    } else {
        (t.duration_ms.max(180_000), crate::taste::LeaveReason::AutoEnd)
    };
    crate::taste::record_playback(t, heard_ms, reason, crate::taste::Origin::Neutral);
}

/// Whether skips are held against songs at all: the listener's setting, read once
/// and told of changes by `set_skip_memory`.
static SKIP_MEMORY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

pub(crate) fn skip_memory_on() -> bool {
    skip_memory()
}

fn skip_memory() -> bool {
    use std::sync::atomic::Ordering;
    match SKIP_MEMORY.load(Ordering::Relaxed) {
        2 => {
            let on = crate::config::load().skip_memory;
            SKIP_MEMORY.store(on as u8, Ordering::Relaxed);
            on
        }
        on => on == 1,
    }
}

pub fn set_skip_memory(on: bool) {
    SKIP_MEMORY.store(on as u8, std::sync::atomic::Ordering::Relaxed);
    crate::taste::bump_generation();
}

/// Whether a crate's continuous taste affinity has stepped back below `-0.45`: such a
/// crate is softly demoted to the back of `rest` (never hard-erased if liked, recovers
/// naturally with a 21-day half-life).
pub fn skipped_crate(name: &str) -> bool {
    skip_memory() && !is_liked_crate(name) && crate::taste::crate_score(name, crate::now_secs()) < -0.45
}

/// How many times this song was skipped early lately while still cooled down or negative:
/// 0 when skips aren't held against songs.
pub fn skip_times(t: &Track) -> u32 {
    crate::taste::skip_times(t)
}

/// Forgets every skip penalty & cooldown in `TasteModel` (leaving `skips.json` untouched
/// on disk for rollback safety).
pub fn forget_skips() {
    crate::taste::reset_skips();
}

/// Whether the listener explicitly turned this song, or whoever made it, down
/// (`not-interested.json`). Skips never hard-ban; they softly cool down and re-rank.
pub fn unwanted(t: &Track) -> bool {
    passed_over(&passed(), t)
}

/// Whether the listener said they are not interested in this song, the same song under
/// another id, or whoever made it (`list`: `passed`).
pub fn passed_over(list: &[(u8, String, String)], t: &Track) -> bool {
    if list.is_empty() {
        return false;
    }
    // A record names each of its artists whole: turning down Earth leaves Earth, Wind &
    // Fire be. An upload says only "A, B - Song" (see `catalog::by`).
    let names: Vec<String> = if t.credits.is_empty() { crate::catalog::readings(&t.artists).into_iter().chain(crate::catalog::by(t)).collect() } else { t.credits.iter().map(|c| crate::lyrics::norm(&c.0)).chain(crate::catalog::by(t)).collect() };
    turned_down_as(list, &t.uri, &song_key(t), &names)
}

/// A Dig made ready ahead (in memory, or kept from the last run) as it is opened:
/// without what the listener has said since they are not interested in. Its songs were
/// picked before that was said.
pub fn still_wanted(tracks: Vec<Track>) -> Vec<Track> {
    wanted_of(&passed(), tracks)
}

/// These songs without those turned down in `list` (`passed`): a song, the same song
/// under another id, whoever made it, or the crate it was dug from (named by its
/// album, see `of_crate`).
fn wanted_of(list: &[(u8, String, String)], tracks: Vec<Track>) -> Vec<Track> {
    if list.is_empty() {
        return tracks;
    }
    let crate_gone = |t: &Track| t.album.split(" · ").next().is_some_and(|name| list.iter().any(|(kind, key, _)| *kind == 2 && key == name));
    tracks.into_iter().filter(|t| !passed_over(list, t) && !crate_gone(t)).collect()
}

/// How much each family of sound is held back by what was turned down and by negative
/// artist/tag affinities in `TasteModel`: passing on an artist (`kind == 1`), a crate
/// (`kind == 2`), or a song (`kind == 0`) now all attenuate their families.
fn put_off() -> [f32; 7] {
    let mut off = crate::taste::family_attenuation(crate::now_secs());
    for (kind, key, label) in passed() {
        match kind {
            2 => {
                if let Some(cr) = by_name(&key) {
                    off[cr.family as usize] += 0.25;
                }
            }
            1 => {
                if let Some(kinds) = artist_families_known(&key) {
                    off.iter_mut().zip(kinds).for_each(|(o, k)| *o += 0.18 * k);
                }
            }
            0 => {
                let text = label.to_lowercase();
                let hits = kinds_in(&text);
                let total: f32 = hits.iter().sum();
                if total > 0.0 {
                    off.iter_mut().zip(&hits).for_each(|(o, h)| *o += 0.12 * h / total);
                }
            }
            _ => {}
        }
    }
    off
}

/// The listener's top artists ranked by decayed `Play::weight()` (60-day half-life) via
/// `TasteModel::top_artists`, replacing the flat 600-play raw-`ms` cliff.
pub fn heard_artists(limit: usize) -> Vec<(String, f32)> {
    crate::taste::top_artists(limit)
}

/// What Home's suggestions start from: songs played lately, one per artist, newest
/// first, of the artists really listened to (see `heard_artists`). A song left within
/// a minute was not listened to and starts nothing. One-off artists come only when
/// there are too few of the others; `fallback` is played songs to go by before
/// anything was played here.
pub fn seeds(count: usize, fallback: &[Track]) -> Vec<Track> {
    let played = history();
    let listened: std::collections::HashSet<String> = crate::stats::shared().iter().rev().take(600).filter(|p| p.ms >= 60_000).map(|p| p.uri.clone()).collect();
    let pool: Vec<&Track> = if listened.len() >= 10 { played.iter().filter(|t| listened.contains(&t.uri)).collect() } else if played.is_empty() { fallback.iter().collect() } else { played.iter().collect() };
    let regular: Vec<String> = heard_artists(40).into_iter().map(|(a, _)| crate::lyrics::norm(&a)).collect();
    let artist = |t: &Track| subject(t).map(|a| crate::lyrics::norm(&a)).unwrap_or_default();
    let mut out: Vec<Track> = Vec::new();
    for pass in [true, false] {
        for t in &pool {
            let a = artist(t);
            let fits = !pass || regular.contains(&a);
            if out.len() < count && fits && !a.is_empty() && !out.iter().any(|s| s.uri == t.uri || artist(s) == a) {
                out.push((*t).clone());
            }
        }
        // Enough of the regulars: one-offs stay out.
        if out.len() >= 3 {
            break;
        }
    }
    out
}

/// What noobify knows of the listener's kinds of music without asking anyone: all of
/// it is in the profile already.
#[derive(Default, Debug, Clone)]
pub(crate) struct Signals {
    /// The artists most listened to (`heard_artists`): each with how much, and their
    /// families of sound where those are known (`artist_kinds`).
    pub artists: Vec<(String, f32, Option<[f32; 7]>)>,
    /// The crates something was learned of from what was played or skipped in them
    /// (`TasteModel`'s "crate:" tags), each with its score, -1 to 1.
    pub crates: Vec<(String, f32)>,
    /// What was learned of each family outright (its "family:" tags), -1 to 1.
    pub families: [f32; 7],
    /// The crates saved.
    pub liked: Vec<String>,
    /// The titles of songs heard lately, lower case.
    pub titles: Vec<String>,
}

/// An artist's families of sound, 0 to 1 each and summing to 1, from what is kept of
/// them: the genres and styles Discogs files them under (`genres::of_artist`, by their
/// share), else what was remembered of them before (`artist_families_known`). None
/// when neither says. Never asks.
fn artist_kinds(artist: &str) -> Option<[f32; 7]> {
    let told = crate::genres::of_artist(artist).and_then(|g| kinds_of_genres(&g));
    told.or_else(|| artist_families_known(artist).filter(|k| k.iter().any(|w| *w > 0.0)))
}

/// The families some genres name (`KINDS`), each genre by its share: the styles, which
/// say most ("Afrobeats"), and the broad genres at half that ("Hip Hop").
fn kinds_of_genres(g: &crate::genres::Genres) -> Option<[f32; 7]> {
    let mut out = [0.0f32; 7];
    for (list, say) in [(&g.styles, 1.0), (&g.genres, 0.5)] {
        for (name, share) in list {
            let hits = kinds_in(&name.to_lowercase());
            let total: f32 = hits.iter().sum();
            if total > 0.0 {
                out.iter_mut().zip(hits).for_each(|(o, h)| *o += say * share * h / total);
            }
        }
    }
    let total: f32 = out.iter().sum();
    (total > 0.0).then(|| out.map(|o| o / total))
}

/// What is known of the listener now (`Signals`), read from the profile.
fn signals() -> Signals {
    let now = crate::now_secs();
    let artists = heard_artists(16).into_iter().map(|(artist, say)| { let kinds = artist_kinds(&artist); (artist, say, kinds) }).collect();
    let (crates, families) = crate::taste::read(|m| {
        let crates = m.tags.keys().filter_map(|k| k.strip_prefix("crate:")).map(|name| (name.to_owned(), m.tag_score(&format!("crate:{name}"), now))).collect();
        let mut families = [0.0f32; 7];
        for (f, score) in families.iter_mut().enumerate() {
            *score = m.tag_score(&format!("family:{f}"), now);
        }
        (crates, families)
    });
    // Titles that name a kind of music: of songs heard for a minute or more lately.
    let titles = crate::stats::shared().iter().rev().filter(|p| p.ms >= 60_000).take(80).map(|p| p.name.to_lowercase()).collect();
    Signals { artists, crates, families, liked: liked_crates(), titles }
}

/// The kinds of music listened to, from what is known of the listener (`Signals`):
/// 1 for the family played most, the others by how they compare. All 0 when nothing
/// says anything yet.
/// Mostly the artists listened to, each with the say of how much they are, by the
/// genres kept of them; one whose genres are not known yet goes by their own name,
/// if it names a kind. Then the crates saved and those played through (not those
/// skipped out of: what puts a family off is `put_off`'s), and what was learned of a
/// family outright. Last, a little, the songs heard lately whose title names a kind.
pub(crate) fn taste_from(s: &Signals) -> [f32; 7] {
    let mut by_artists = [0.0f32; 7];
    let mut said_by = 0.0f32;
    for (artist, say, kinds) in &s.artists {
        let kinds = kinds.or_else(|| kinds_filed(&artist.to_lowercase())).filter(|k| k.iter().any(|w| *w > 0.0));
        if let Some(kinds) = kinds {
            let total: f32 = kinds.iter().sum();
            by_artists.iter_mut().zip(kinds).for_each(|(w, k)| *w += say.max(0.0) * k / total);
            said_by += say.max(0.0);
        }
    }
    if said_by > 0.0 {
        by_artists.iter_mut().for_each(|w| *w /= said_by);
    }
    let mut by_crates = [0.0f32; 7];
    for name in &s.liked {
        if let Some(cr) = by_name(name) {
            by_crates[cr.family as usize] += 0.5;
        }
    }
    for (name, score) in &s.crates {
        if let Some(cr) = by_name(name) {
            by_crates[cr.family as usize] += 0.5 * score.max(0.0);
        }
    }
    by_crates.iter_mut().zip(s.families).for_each(|(w, f)| *w = (*w + f.max(0.0)).min(1.0));
    let mut by_titles = [0.0f32; 7];
    let mut naming = 0.0f32;
    for title in &s.titles {
        let hits = kinds_in(title);
        let total: f32 = hits.iter().sum();
        if total > 0.0 {
            by_titles.iter_mut().zip(hits).for_each(|(w, h)| *w += h / total);
            naming += 1.0;
        }
    }
    // (A title or two naming a kind says little: they count as among eight.)
    by_titles.iter_mut().for_each(|w| *w /= naming.max(8.0));
    let mut weights = [0.0f32; 7];
    for f in 0..7 {
        weights[f] = by_artists[f] + 0.6 * by_crates[f] + 0.3 * by_titles[f];
    }
    let most = weights.iter().cloned().fold(0.0, f32::max);
    if most > 0.0 {
        weights.iter_mut().for_each(|w| *w /= most);
    }
    weights
}

/// The kinds of music listened to (`taste_from`), from the listener's own profile
/// alone: the artists they play and the genres kept of those, the crates they saved
/// and played through, what the taste learned. YouTube is not asked (it was, a search
/// for each of sixteen artists a day, to read the names of the playlists they are filed
/// in: "Best of Burna Boy" names no kind of music). So it follows what is played as it
/// is played, and costs nothing to work out.
/// While nothing says anything yet, what was worked out before stands.
fn listened() -> [f32; 7] {
    let known = signals();
    let weights = taste_from(&known);
    if weights.iter().all(|w| *w == 0.0) {
        return crate::taste::cached_families().map(|k| k.1).unwrap_or_default();
    }
    // What was told of each artist is remembered (`artist_families_known`): what is
    // turned down or skipped of theirs then holds their families back.
    note_kinds(known.artists.iter().filter_map(|(artist, _, kinds)| Some((crate::lyrics::norm(artist), (*kinds)?))).collect());
    // Kept, for the day: what stands when nothing says anything, and what an older
    // noobify reads (`taste::set_cached_families`).
    if crate::taste::cached_families().is_none_or(|(on, was)| on != day() || was.iter().zip(weights).any(|(a, b)| (a - b).abs() > 0.05)) {
        crate::taste::set_cached_families(day(), weights);
    }
    weights
}

/// Whether `places` asks MusicBrainz now: when today's answer isn't in yet (`known_on`:
/// the day of the one kept), and only online. Offline every question would fail, each
/// after its wait, for most of a minute: what is known stands instead.
fn asks_places(known_on: Option<u64>, today: u64, online: bool) -> bool {
    online && known_on != Some(today)
}

/// One asking at a time: the turn is taken by setting `flag`, and given back when this
/// is dropped, however the asking ended (with nothing concluded, or by a panic), so the
/// next one is not shut out for as long as noobify runs.
struct Turn(&'static std::sync::atomic::AtomicBool);

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Turn {
    fn take(flag: &'static std::sync::atomic::AtomicBool) -> Option<Turn> {
        (!flag.swap(true, std::sync::atomic::Ordering::Relaxed)).then_some(Turn(flag))
    }
}

/// Which country codes belong to each of `REGIONS`.
const COUNTRIES: [&str; 10] = [
    "NG GH SN ML CI CM CD CG BJ BF TG GN SL LR GM NE CV AO GA",
    "KE TZ UG ET ZA ZW ZM MZ MW RW BW NA MG SO SD",
    "EG MA DZ TN LY LB SY IQ IR IL TR SA AE JO PS YE KW QA",
    "IN PK BD LK NP AF",
    "JP KR CN TW HK TH VN ID PH MY SG KH MM MN",
    "GB IE FR DE IT ES PT NL BE SE NO DK FI IS PL CZ AT CH GR RO HU RU UA RS HR BG SK SI EE LV LT XE",
    "MX BR AR CO CL PE VE EC UY BO PY CR PA GT",
    "JM CU DO PR HT TT BB BS",
    "US CA",
    "AU NZ FJ PG",
];

/// How much of what the listener plays comes from each part of the world, from 0 to 1:
/// MusicBrainz says which country each artist played lately is from. It allows one
/// question a second, so this is worked out in the background once a day; until the
/// first answer is in, every part counts the same (all zero).
pub fn places() -> [f32; 10] {
    static ASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let file = profile_file("places.json");
    let known = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<(u64, u8, [f32; 10])>(&b).ok()).filter(|k| k.1 == 2).map(|(on, _, w)| (on, w));
    if asks_places(known.map(|k| k.0), day(), crate::net::up())
        && let Some(turn) = Turn::take(&ASKING)
    {
        crate::pool::spawn(move || {
            let _turn = turn;
            // The artists really listened to (see `heard_artists`), and only names the
            // catalogue knows as artists: an upload's title is often something else.
            let artists: Vec<String> = heard_artists(30).into_iter().filter_map(|(a, _)| crate::catalog::lead(&a, "").map(|c| c.name)).take(14).collect();
            let mut weights = [0.0f32; 10];
            for artist in &artists {
                // MusicBrainz is often busy; a second go a little later usually gets through.
                let code = crate::details::country(artist).or_else(|| {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    crate::details::country(artist)
                });
                let code = code.unwrap_or_default();
                crate::trace(&format!("places: {artist} -> {code}"));
                if let Some(region) = COUNTRIES.iter().position(|codes| !code.is_empty() && codes.split(' ').any(|c| c == code)) {
                    weights[region] += 1.0;
                }
                std::thread::sleep(std::time::Duration::from_millis(1100));
            }
            // One artist from somewhere is a visit, not a home.
            weights.iter_mut().filter(|w| **w < 2.0).for_each(|w| *w = 0.0);
            let most = weights.iter().cloned().fold(0.0, f32::max);
            // A few answers say little; too few and nothing is concluded today.
            if most >= 2.0 {
                weights.iter_mut().for_each(|w| *w /= most);
                if let Ok(json) = serde_json::to_vec(&(day(), 2u8, weights)) {
                    let _ = crate::config::save(file, json);
                }
            }
        });
    }
    known.map(|k| k.1).unwrap_or_default()
}

/// Every crate sorted into three piles for this listener: the families they play
/// (`lane`), the families next door to those, and everything else. Within a pile the
/// order changes daily and moves around the world rather than staying in one place.
pub fn piles() -> (Vec<&'static Crate>, Vec<&'static Crate>, Vec<&'static Crate>) {
    let taste = taste();
    let own: Vec<u8> = (0..7u8).filter(|f| taste[*f as usize] >= 0.55).collect();
    let next: Vec<u8> = own.iter().flat_map(|f| NEXT_DOOR[*f as usize].iter().copied()).filter(|f| !own.contains(f)).collect();
    let n = CRATES.len() as u64;
    let no = passed();
    let mut order: Vec<&Crate> = (0..n).map(|i| &CRATES[((i * 37 + day() * 11) % n) as usize]).filter(|c| !no.iter().any(|(k, name, _)| *k == 2 && name == c.name)).collect();
    // Round the world: the first crate of each region, then the second of each, and so on.
    let mut seen = [0usize; 10];
    let mut turn: Vec<(usize, &Crate)> = order.drain(..).map(|c| { seen[c.region as usize] += 1; (seen[c.region as usize], c) }).collect();
    turn.sort_by_key(|(nth, _)| *nth);
    // The parts of the world the listener's own artists are from come first; without
    // that to go by, the order stays a trip round the world.
    let places = places();
    if places.iter().any(|w| *w > 0.0) {
        turn.sort_by(|a, b| places[b.1.region as usize].total_cmp(&places[a.1.region as usize]));
    }
    let (mut lane, mut door, mut rest, mut demoted) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (_, c) in turn {
        if skipped_crate(c.name) {
            demoted.push(c);
        } else if own.contains(&c.family) {
            lane.push(c);
        } else if next.contains(&c.family) {
            door.push(c);
        } else {
            rest.push(c);
        }
    }
    rest.extend(demoted);
    (lane, door, rest)
}

/// What the place is called wherever the listener reads its name: "Crates". It was
/// "Dig" on the top bar and on its first tab, "Crates" on Home and "Your crates"
/// inside it, so nobody could tell whether the crates were in the Dig or the Dig in
/// the crates. The crates are the place; going through them without end is its
/// shuffle (`SHUFFLE`, its first tab). To dig is still what one does there.
/// (What it is called inside noobify stays: `crates:dig`, `Act::Dig`, `Config::dig`.)
pub const PLACE: &str = "Crates";
/// What the top bar's pill says of it under the pointer.
pub const PLACE_HINT: &str = "Crates: scenes to dig through, and an endless shuffle of them";
/// The endless shuffle through the crates: its page's name.
pub const SHUFFLE: &str = "Crate shuffle";
/// Its tab's: (name, short name, what it says of itself).
pub const SHUFFLE_TAB: (&str, &str, &str) = ("Shuffle", "Shuffle", "Endless, through the crates");

/// Ten ways in, for a listener of whom nothing is known yet: crates that have brought
/// many people to digging, from eight parts of the world and every family of sound.
pub const STARTERS: [&str; 10] = ["Afrobeat", "City pop", "Ethio-jazz", "Roots reggae", "Samba soul & MPB", "Italo disco", "Spiritual jazz", "Anatolian rock", "Boom bap deep cuts", "Amapiano"];

pub const START_DIGGING: &str = "Start digging";
/// What "Your crates" says of itself while it is that storefront.
pub const START_SUB: &str = "Ten crates to start from, then the rest of the world. What you play here shapes it";

/// "Your crates" as shelves, each with its title: the listener's lane, next door to it
/// and everything else. Before there is a lane (nothing played here yet, or nothing
/// that says what kind of music it is), a storefront instead: `STARTERS` under "Start
/// digging", then the rest round the world, rather than every crate in one pile called
/// "Somewhere else entirely" (else than what?). `cold` says which.
/// The crates saved (`liked`) are on a shelf of their own above these, so in none.
pub struct Storefront {
    pub cold: bool,
    pub shelves: Vec<(&'static str, Vec<&'static Crate>)>,
}

pub fn storefront(liked: &[String]) -> Storefront {
    let (lane, door, rest) = piles();
    storefront_of(lane, door, rest, liked)
}

fn storefront_of(lane: Vec<&'static Crate>, door: Vec<&'static Crate>, rest: Vec<&'static Crate>, liked: &[String]) -> Storefront {
    let unsaved = |pile: Vec<&'static Crate>| -> Vec<&'static Crate> { pile.into_iter().filter(|c| !liked.iter().any(|n| n == c.name)).collect() };
    let cold = lane.is_empty();
    let shelves = if cold {
        // (Whatever was turned down is in no pile, so on no shelf.)
        let all: Vec<&'static Crate> = door.into_iter().chain(rest).collect();
        let starters: Vec<&'static Crate> = STARTERS.iter().filter_map(|name| all.iter().copied().find(|c| c.name == *name)).collect();
        let others: Vec<&'static Crate> = all.into_iter().filter(|c| !STARTERS.contains(&c.name)).collect();
        vec![(START_DIGGING, unsaved(starters)), ("Round the world", unsaved(others))]
    } else {
        vec![("In your lane", unsaved(lane)), ("Next door to what you play", unsaved(door)), ("Somewhere else entirely", unsaved(rest))]
    };
    Storefront { cold, shelves: shelves.into_iter().filter(|(_, pile)| !pile.is_empty()).collect() }
}

/// The crates put forward on Home: some in the listener's lane, more from next door,
/// and a couple from somewhere else entirely. Before there is any taste to go by, a
/// spread from around the world.
pub fn for_you(count: usize, now: bool) -> Vec<&'static Crate> {
    let (lane, door, rest) = piles();
    let of = |pile: Vec<&'static Crate>| pile.into_iter().filter(move |c| c.now == now);
    if lane.is_empty() {
        return if now { of(rest).take(count).collect() } else { today(count) };
    }
    // Mostly the listener's own kind of music, the rest from next door to it, and one
    // from somewhere else entirely at the end of the row.
    let mut picked: Vec<&Crate> = of(lane).take(count * 5 / 8).collect();
    picked.extend(of(door).take(count - picked.len() - 1));
    picked.extend(of(rest).take(count - picked.len()));
    picked
}

/// A file of what Dig works out from the listener's own profile, `name`: a test run's
/// own, apart from every other's (see `limits::Tag::run`), when it has one.
fn profile_file(name: &str) -> std::path::PathBuf {
    #[cfg(test)]
    if crate::limits::tag().run != 0 {
        return crate::config::dir().join(format!("{}-{}.json", name.trim_end_matches(".json"), crate::limits::tag().run));
    }
    crate::config::dir().join(name)
}

/// Where the four covers each crate's collage is made of are remembered (a test's own
/// run keeps its own, apart from every other's).
fn collages_file() -> std::path::PathBuf {
    profile_file("crate-collages.json")
}

/// The collages as kept, read once (and again when the file is another: a test's).
static COLLAGES: std::sync::Mutex<Option<(std::path::PathBuf, std::collections::HashMap<String, Vec<String>>)>> = std::sync::Mutex::new(None);

fn collages<R>(f: impl FnOnce(&mut std::collections::HashMap<String, Vec<String>>) -> R) -> R {
    let file = collages_file();
    let mut kept = COLLAGES.lock().unwrap_or_else(|e| e.into_inner());
    if kept.as_ref().is_none_or(|(at, _)| *at != file) {
        let read = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        *kept = Some((file, read));
    }
    f(&mut kept.as_mut().expect("read").1)
}

/// How many covers a crate's collage is made of: two by two.
pub const COLLAGE: usize = 4;

/// The four covers a crate's card shows two by two, once the crate has been opened:
/// those of four of its songs (`note_collage`). None for a crate not opened yet, whose
/// card is its sleeve, drawn (`views::crate_cover`).
/// Never asks anything: a crate's cover was a playlist search on YouTube for each
/// crate shown (20 for a page of them, up to all of them scrolled through), for a
/// still frame of somebody's video. The pictures are the songs' own covers, which the
/// crate's page fetched to show its songs and the art cache keeps.
pub fn collage(name: &str) -> Option<[String; COLLAGE]> {
    collages(|all| all.get(name).cloned()).and_then(|covers| covers.try_into().ok())
}

/// A crate's songs have been dug up: the covers of the first four that have one, each
/// a different picture, are its collage from now on (kept in the profile). With fewer
/// than four the collage it had stands, or its sleeve. Says whether it changed.
pub fn note_collage(cr: &Crate, songs: &[Track]) -> bool {
    let mut covers: Vec<String> = Vec::new();
    for art in songs.iter().filter_map(|t| t.art.as_deref()).filter(|a| !a.is_empty()) {
        if covers.len() < COLLAGE && !covers.iter().any(|c| c == art) {
            covers.push(art.to_owned());
        }
    }
    if covers.len() < COLLAGE {
        return false;
    }
    keep_collage(cr, covers)
}

/// These four covers are the crate's collage from now on, kept in the profile. Says
/// whether that changed anything.
fn keep_collage(cr: &Crate, covers: Vec<String>) -> bool {
    let json = collages(|all| {
        if all.get(cr.name) == Some(&covers) {
            return None;
        }
        all.insert(cr.name.to_owned(), covers);
        serde_json::to_vec(all).ok()
    });
    let Some(json) = json else { return false };
    let _ = crate::config::save(collages_file(), json);
    true
}

/// Where a crate's sleeve stands on the colour wheel among the crates of its part of
/// the world, and how many places that wheel has (one for each of them): what
/// `views::sleeve_look` turns its hue by. The places are evenly apart, and a crate is
/// a long stride round from the one listed before it in `CRATES`, so no two crates of
/// one part of the world share a colour, and those listed together are far apart.
/// None for a crate not listed there.
pub fn sleeve_turn(cr: &Crate) -> Option<(usize, usize)> {
    let count = CRATES.iter().filter(|c| c.region == cr.region).count();
    let nth = CRATES.iter().filter(|c| c.region == cr.region).position(|c| c.name == cr.name)?;
    Some(((nth * sleeve_stride(count)) % count, count))
}

/// The stride round a wheel of `count` places that visits every one: the first at or
/// past the golden section of it that shares no factor with it.
fn sleeve_stride(count: usize) -> usize {
    let shared = |mut a: usize, mut b: usize| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    };
    let from = ((count as f32 * 0.382).round() as usize).max(1);
    (from..).find(|s| shared(*s, count) == 1).unwrap_or(1)
}

/// How many crates' covers are looked up ahead in one run of noobify (`Prefill`), at
/// most: a shelf's worth, once. The rest keep their sleeves until they are opened.
pub const PREFILL_A_SESSION: usize = 8;
/// How far along the shelf in view covers are looked up ahead: its first crates, the
/// ones a listener sees as the page opens.
pub const PREFILL_A_SHELF: usize = 8;
/// Whose catalogue the covers looked up ahead come from (`catalog`): the host asked.
pub const PREFILL_HOST: &str = "api.deezer.com";

/// What the catalogue is searched for, for a crate's covers ahead of its opening: the
/// crate's name up to its "&" ("Coladeira & funaná": "Coladeira"), without the words
/// that are about the crate rather than its music ("Boom bap deep cuts": "Boom bap").
/// Not its `query`, which is worded for YouTube's search ("underground hip hop 1995 12
/// inch") and finds nothing in a catalogue.
pub fn prefill_query(cr: &Crate) -> String {
    let head = cr.name.split(" & ").next().unwrap_or(cr.name);
    let words: Vec<&str> = head.split_whitespace().collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let two = words.get(i + 1).map(|next| format!("{} {next}", words[i]).to_lowercase());
        if two.as_deref() == Some("deep cuts") {
            i += 2;
        } else if words[i].eq_ignore_ascii_case("tapes") {
            i += 1;
        } else {
            kept.push(words[i]);
            i += 1;
        }
    }
    kept.join(" ")
}

/// Words that name no scene by themselves: a playlist is not taken for a crate's
/// because its name says "pop".
/// Also the kinds of music many scenes share ("house" of Acid house, Witch house,
/// Afro house): the scene's own word is the other one. Not a kind that is all a
/// crate's name has to tell it by ("drill" of UK drill, "garage" of UK garage, "techno"
/// of Hard techno).
const PREFILL_PLAIN: [&str; 36] = [
    "pop", "rock", "folk", "jazz", "rap", "soul", "funk", "music", "deep", "cuts", "new", "early", "tapes", "and", "the", "of", "club", "beat", "scene", "beats", "old", "antigo", "modern", "revival", "hip", "hop",
    "house", "disco", "trap", "wave", "sound", "guitar", "digital", "underground", "drum", "bass",
];

/// A name as its words, folded (see `fold`): lower case, no accents, letters and
/// digits only.
fn plain_words(name: &str) -> Vec<String> {
    crate::fold::fold(name).to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// The word a playlist's name must say to be taken for this crate's: the longest of
/// what it is searched by that names a scene ("Zamrock", "Memphis" of "Memphis rap"),
/// else of the crate's whole name. None when no word of it does ("Funk & pop").
fn prefill_word(cr: &Crate) -> Option<String> {
    let telling = |name: &str| plain_words(name).into_iter().filter(|w| w.chars().count() > 2 && !PREFILL_PLAIN.contains(&w.as_str())).rev().max_by_key(|w| w.chars().count());
    telling(&prefill_query(cr)).or_else(|| telling(cr.name))
}

/// How long a crate's word must be for a playlist's name to say it written apart
/// (`prefill_pick`).
const PREFILL_APART_FROM: usize = 6;

/// A crate's four covers out of what the catalogue's playlists for it are shown by
/// (`catalog::list_covers`: name and cover, best first): the first four, each a
/// different picture, of playlists whose name says the crate's word (`prefill_word`).
/// None with fewer than four: the crate keeps its sleeve.
pub fn prefill_pick(cr: &Crate, lists: &[(String, String)]) -> Option<Vec<String>> {
    let word = prefill_word(cr)?;
    let mut covers: Vec<String> = Vec::new();
    for (name, cover) in lists {
        let said = plain_words(name);
        // Said as a word of its own, or (a long word only) written apart: "zam rock" for
        // "zamrock". A short one is found inside anything: "city" in "electricity".
        let apart = word.chars().count() >= PREFILL_APART_FROM && said.concat().contains(&word);
        if covers.len() < COLLAGE && !cover.is_empty() && !covers.contains(cover) && (said.contains(&word) || apart) {
            covers.push(cover.clone());
        }
    }
    (covers.len() == COLLAGE).then_some(covers)
}

/// How many crates are being dug into right now (`crate_songs`): while one is, no
/// cover is looked up ahead (`Prefill::next`).
static OPENING_NOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

// (In a test, on its own thread only: the tests dig into crates all at once.)
#[cfg(test)]
thread_local!(static OPENING_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

/// Whether a crate is being dug into right now.
pub fn opening_now() -> bool {
    #[cfg(test)]
    return OPENING_HERE.get() > 0;
    #[cfg(not(test))]
    return OPENING_NOW.load(std::sync::atomic::Ordering::Relaxed) > 0;
}

/// A crate being dug into, for as long as this is held.
struct OpeningNow;

impl OpeningNow {
    fn begin() -> OpeningNow {
        #[cfg(test)]
        OPENING_HERE.set(OPENING_HERE.get() + 1);
        OPENING_NOW.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        OpeningNow
    }
}

impl Drop for OpeningNow {
    fn drop(&mut self) {
        #[cfg(test)]
        OPENING_HERE.set(OPENING_HERE.get() - 1);
        OPENING_NOW.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Real covers for crates not opened yet: the first few crates of the shelf in view
/// get four covers from the catalogue (Deezer's, `catalog::list_covers`: one light
/// question each, of playlists of their scene), kept as their collage for good
/// (`crate-collages.json`), until the crate is opened and its own songs' covers take
/// their place (`note_collage`). Never YouTube: a cover was a playlist search there
/// for every crate shown.
/// Gently: `PREFILL_A_SESSION` crates in a run of noobify at most, each asked about
/// once whatever came of it, one at a time; nothing while offline or in a sealed run
/// (`net::allows`), while the catalogue limits noobify, nor while a song is starting,
/// a page is loading or a crate is being dug into (`busy`): those go first, and the
/// crate waits for a later frame with its place in the budget untouched.
pub struct Prefill {
    left: usize,
    asked: std::collections::HashSet<String>,
}

impl Default for Prefill {
    fn default() -> Self {
        Prefill { left: PREFILL_A_SESSION, asked: Default::default() }
    }
}

impl Prefill {
    /// How many crates may still be looked up this run.
    pub fn left(&self) -> usize {
        self.left
    }

    /// The crate to look up now, of the shelf in view (`shelf`: its crates' names in
    /// the order shown): the first of its first `PREFILL_A_SHELF` that has no collage
    /// and was not asked about yet. None while anything else wants the line (`busy`),
    /// while nothing may be asked, or once the run's budget is spent; taking one
    /// spends it.
    pub fn next(&mut self, shelf: &[String], busy: bool) -> Option<&'static Crate> {
        if busy || self.left == 0 || opening_now() || !crate::net::allows(PREFILL_HOST) || crate::limits::DEEZER.limited() {
            return None;
        }
        let cr = shelf.iter().take(PREFILL_A_SHELF).filter(|name| !self.asked.contains(*name)).filter_map(|name| by_name(name)).find(|cr| collage(cr.name).is_none())?;
        self.asked.insert(cr.name.to_owned());
        self.left -= 1;
        Some(cr)
    }
}

/// Looks one crate's covers up in the catalogue (`Prefill`) and keeps them as its
/// collage: one question, none when the crate has a collage by now or when one is
/// being dug into. Says whether it has a collage it had not. On anything else (no
/// answer, fewer than four covers) the crate keeps its sleeve.
pub fn prefill(cr: &Crate) -> bool {
    if collage(cr.name).is_some() || opening_now() || !crate::net::allows(PREFILL_HOST) {
        return false;
    }
    let lists = crate::limits::labelled("cover", || crate::catalog::list_covers(&prefill_query(cr)));
    // (Opened meanwhile: its own songs' covers are its collage, and stay.)
    if collage(cr.name).is_some() {
        return false;
    }
    prefill_pick(cr, &lists).is_some_and(|covers| keep_collage(cr, covers))
}

/// When a crate is from, as its sleeve stamps it: "70s", "60s–70s" for one that spans
/// decades (its first and its last), "Now" for a scene of today.
pub fn era_stamp(cr: &Crate) -> String {
    const SHORT: [&str; 6] = ["60s", "70s", "80s", "90s", "00s", "10s"];
    if cr.now || cr.eras & NOW != 0 {
        return "Now".to_owned();
    }
    let of: Vec<&str> = SHORT.iter().enumerate().filter(|(e, _)| cr.eras & (1 << e) != 0).map(|(_, s)| *s).collect();
    match of.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first, .., last] => format!("{first}\u{2013}{last}"),
    }
}

/// These crates as cards straight away: no network, so a page of crates shows at
/// once. One opened before carries the first cover of its collage (for where a card's
/// picture is shown small; its card shows the collage whole, see `collage`). Also the
/// crates with no collage yet.
pub fn cards_now(crates: &[&'static Crate]) -> (Vec<Card>, Vec<&'static Crate>) {
    let cover = |cr: &Crate| collage(cr.name).map(|[first, ..]| first);
    let cards = crates.iter().map(|cr| card(cr, cover(cr))).collect();
    (cards, crates.iter().filter(|cr| cover(cr).is_none()).copied().collect())
}

/// These crates as cards, each with what is kept of its collage now. Nothing is asked
/// of anyone (it was: a playlist search on YouTube for each crate without a cover).
pub fn covered(crates: Vec<&'static Crate>) -> Vec<Card> {
    cards_now(&crates).0
}

/// Of these crates, the ones still without a collage: none has been made of their songs
/// yet. Worth looking at again on a later visit, when the crate may have been opened.
pub fn covers_failed(crates: &[&'static Crate]) -> Vec<String> {
    cards_now(crates).1.into_iter().map(|cr| cr.name.to_owned()).collect()
}

/// A page of crates is left: what becomes of the crates whose covers it asked for
/// (`asked`), given those whose lookup failed (`failed`, emptied). A cover asked for is
/// not asked again this session, on this page or on coming back to it, unless its
/// lookup failed; that one is asked again by the next page that shows its card.
pub fn covers_asked_on_leaving(asked: &mut std::collections::HashSet<String>, failed: &mut std::collections::HashSet<String>) {
    asked.retain(|name| !failed.contains(name));
    failed.clear();
}

/// The entry that opens the list of every crate.
pub fn all_card() -> Card {
    Card { id: "crates:".into(), name: "Crates".into(), sub: format!("{} scenes to dig through", CRATES.len()), ..Default::default() }
}

/// Days since 1970, where the listener is (near enough: the PC's clock).
fn day() -> u64 {
    crate::now_secs() / 86_400
}

/// Songs played in noobify, newest first.
pub fn history() -> Vec<Track> {
    crate::HISTORY.read(|history| history.iter().map(|(_, t)| t.track.clone()).collect())
}

/// Today's crates, the same all day and others tomorrow: each from another part of
/// the world, and no more than two of one family of sound.
pub fn today(count: usize) -> Vec<&'static Crate> {
    // A fixed shuffle that starts somewhere else every day.
    let n = CRATES.len() as u64;
    let no = passed();
    let (mut front, mut back): (Vec<&Crate>, Vec<&Crate>) = (Vec::new(), Vec::new());
    for cr in (0..n).map(|i| &CRATES[((i * 37 + day() * 11) % n) as usize]).filter(|c| !no.iter().any(|(k, name, _)| *k == 2 && name == c.name)) {
        if skipped_crate(cr.name) { back.push(cr) } else { front.push(cr) }
    }
    let order = front.into_iter().chain(back);
    let (mut picked, mut regions, mut families): (Vec<&Crate>, Vec<u8>, Vec<u8>) = (Vec::new(), Vec::new(), Vec::new());
    for cr in order {
        if !cr.now && picked.len() < count && !regions.contains(&cr.region) && families.iter().filter(|f| **f == cr.family).count() < 2 {
            regions.push(cr.region);
            families.push(cr.family);
            picked.push(cr);
        }
    }
    picked
}

/// A crate by its name; by the name it had, for the two that were the same scene
/// twice over and are one now (a crate liked or learned of under the old name is the
/// one it became).
pub fn by_name(name: &str) -> Option<&'static Crate> {
    let name = RENAMED.iter().find(|(was, _)| *was == name).map_or(name, |(_, is)| is);
    CRATES.iter().find(|c| c.name == name)
}

/// Crates that went into another: (the name it had, the crate it is now).
pub const RENAMED: [(&str, &str); 2] = [("Tishoumaren", "Desert blues"), ("Deep amapiano", "Amapiano")];

/// The card for a crate; `art` is a cover from one of its songs.
pub fn card(cr: &Crate, art: Option<String>) -> Card {
    Card { id: format!("crate:{}", cr.name), name: cr.name.into(), sub: cr.place.into(), art, date: String::new(), by: Vec::new(), added: 0, explicit: false }
}

/// A crate's songs: single tracks, one per uploader, none that were already played
/// here, with the less-played ones nudged towards the front.
pub fn gems(cr: &Crate, max: usize) -> Vec<Track> {
    gems_at(cr, max, 0, u64::MAX, false)
}

/// How many music checks one opening of a crate may ask for (its page, its card's play
/// button, or one more look further into it: `crate_more`). The hour has forty for all
/// that isn't the song playing (`youtube::CHECKS_KEPT_FOR_SONGS`), and one crate wanted
/// about seventy-four of them: its playlists', forty songs', its long sets'.
pub const CHECKS_A_CRATE: usize = 12;

/// How long a crate opened stays as it was found, in seconds: a quarter of an hour, so
/// going Back to it, or playing it from its card and then opening it, asks nothing again.
pub const CRATE_KEPT: u64 = 15 * 60;

/// What is left of the music checks one opening of a crate may ask for.
pub struct Purse(std::sync::Mutex<usize>);

impl Purse {
    pub fn of(checks: usize) -> Self {
        Purse(std::sync::Mutex::new(checks))
    }

    pub fn left(&self) -> usize {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes up to `wanted` of what is left: how many it got.
    fn take(&self, wanted: usize) -> usize {
        let mut left = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let got = (*left).min(wanted);
        *left -= got;
        got
    }

    fn give(&self, back: usize) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) += back;
    }
}

/// A video's id as the music filter knows it (`youtube::music_only`).
fn video_id(t: &Track) -> String {
    t.uri.trim_start_matches("youtube:").to_owned()
}

/// Which of these videos YouTube files as music, for certain, and which are still not
/// asked about. What it said before is free (`youtube::filed_known`); of the rest, as
/// many as `purse` holds and the hour's allowance leaves are asked now, through the
/// music filter itself (`youtube::music_only`: its checks, its allowance, its record of
/// each answer). One still unasked after that is given back as unasked: never as music.
/// (The music filter alone lets through what it could not ask about; a crate opened
/// shows only what was answered.)
fn sure_music(ids: &[String], purse: &Purse) -> (std::collections::HashSet<String>, Vec<String>) {
    use crate::youtube::{Spend, checks_left_for, filed_known};
    let mut unknown: Vec<String> = Vec::new();
    for id in ids {
        if filed_known(id).is_none() && !unknown.contains(id) {
            unknown.push(id.clone());
        }
    }
    let asked = purse.take(unknown.len().min(checks_left_for(Spend::Listed)));
    if asked > 0 {
        let ask: Vec<Track> = unknown[..asked].iter().map(|id| Track { uri: format!("youtube:{id}"), ..Default::default() }).collect();
        let _ = crate::youtube::music_only(ask);
    }
    let music = ids.iter().filter(|id| filed_known(id) == Some(true)).cloned().collect();
    let unasked = unknown.into_iter().filter(|id| filed_known(id).is_none()).collect();
    (music, unasked)
}

/// The video a playlist is judged by, as the music filter judges one
/// (`youtube::playlists`): the one on its cover; of a list with a cover of its own, its
/// first, which takes a browse (only with `browse`).
fn list_first(l: &Card, browse: bool) -> Option<String> {
    let cover = l.art.as_deref().and_then(|a| a.split("/vi/").nth(1)).and_then(|a| a.split('/').next()).filter(|id| id.len() == 11).map(str::to_owned);
    cover.or_else(|| browse.then(|| crate::limits::part("browse", || crate::youtube::playlist_kept(&l.id)).first().map(|(t, _)| video_id(t))).flatten())
}

/// The two playlists a crate opened takes its songs from, of those `listed` for it: the
/// day's choice among the first six, as ever, but each one sure to be music (two checks
/// at most, from `purse`, and two browses) where the music filter would ask about all
/// fourteen. One that cannot be made sure of is passed over for the next.
fn sure_lists(listed: &[Card], day: u64, purse: &Purse) -> Vec<Card> {
    let n = listed.len().min(6);
    let mut order: Vec<usize> = Vec::new();
    for step in [0, 3, 1, 4, 2, 5] {
        let i = (day as usize + step) % n.max(1);
        if i < n && !order.contains(&i) {
            order.push(i);
        }
    }
    let own = Purse::of(purse.take(2));
    let (mut out, mut browses) = (Vec::new(), 2usize);
    for i in order {
        if out.len() >= 2 {
            break;
        }
        let l = &listed[i];
        let Some(first) = list_first(l, false).or_else(|| {
            let browsed = (browses > 0).then(|| list_first(l, true)).flatten();
            browses = browses.saturating_sub(1);
            browsed
        }) else {
            continue;
        };
        if sure_music(std::slice::from_ref(&first), &own).0.contains(&first) {
            out.push(l.clone());
        }
    }
    purse.give(own.left());
    out
}

/// A crate as it was last opened: the cut of it shown (`cut`), when, what is left of
/// that opening's checks for the rows under its songs, its songs sure to be music and
/// those still waiting to be asked about, and the same of its two rows.
#[derive(Clone, Default)]
struct Opening {
    cut: u64,
    made: u64,
    left: usize,
    songs: Vec<Track>,
    waiting: Vec<Track>,
    rows_made: bool,
    lists: Vec<Card>,
    lists_waiting: Vec<Card>,
    sets: Vec<Card>,
    sets_waiting: Vec<Track>,
}

static OPENED: std::sync::Mutex<Option<std::collections::HashMap<String, Opening>>> = std::sync::Mutex::new(None);
static CUTS: std::sync::Mutex<Option<std::collections::HashMap<String, u64>>> = std::sync::Mutex::new(None);

/// What a crate's opening and its cut are kept under: its name (a test's own run
/// apart from every other's, see `limits::Tag::run`).
fn opening_key(name: &str) -> String {
    #[cfg(test)]
    if crate::limits::tag().run != 0 {
        return format!("{}|{name}", crate::limits::tag().run);
    }
    name.to_owned()
}

/// Which cut of a crate is shown: 0 as noobify starts, one further for each "Fresh cuts".
pub fn cut(name: &str) -> u64 {
    CUTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).get(&opening_key(name)).copied().unwrap_or(0)
}

/// "Fresh cuts": the crate's next cut, other songs from another corner of it. The cut
/// shown before is let go of, so opening the crate again digs this one.
pub fn fresh_cut(name: &str) {
    *CUTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).entry(opening_key(name)).or_insert(0) += 1;
}

/// Whether a crate opened at `made` is still shown as it was found, at `now`.
fn opening_fresh(made: u64, now: u64) -> bool {
    now < made + CRATE_KEPT
}

/// The crate's opening, if it is of the cut now shown.
fn opened(cr: &Crate) -> Option<Opening> {
    let cut = cut(cr.name);
    OPENED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).get(&opening_key(cr.name)).filter(|o| o.cut == cut).cloned()
}

fn keep_opening(cr: &Crate, o: Opening) {
    let mut all = OPENED.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(Default::default);
    // (A few dozen crates at most: the oldest goes.)
    if all.len() >= 48 && !all.contains_key(&opening_key(cr.name)) {
        if let Some(oldest) = all.iter().min_by_key(|(_, o)| o.made).map(|(k, _)| k.clone()) {
            all.remove(&oldest);
        }
    }
    all.insert(opening_key(cr.name), o);
}

/// A crate's songs for its own page and its card's play button, each named for its
/// crate as the Dig names them (see `from_crates`): what is learned from a song played
/// or skipped there is learned of its crate too (`taste::crate_of`), and its album
/// column says where it was dug from.
/// Only songs YouTube is known to file as music, asking about `CHECKS_A_CRATE` of them
/// at most (see `sure_music`): the rest wait (`crate_waits`) until looked further into
/// (`crate_more`), and are not shown meanwhile. Opened again within a quarter of an
/// hour (`CRATE_KEPT`) it is as it was found, asking nothing, less what the listener
/// turned down since (`still_wanted`); "Fresh cuts" (`fresh_cut`) digs another cut.
/// Nothing more is asked once `alive` no longer holds (the page was left).
pub fn crate_songs(cr: &Crate, max: usize, alive: Alive) -> Vec<Track> {
    let now = crate::now_secs();
    if let Some(o) = opened(cr).filter(|o| opening_fresh(o.made, now) && !o.songs.is_empty()) {
        let mut songs = still_wanted(o.songs);
        songs.truncate(max);
        return songs;
    }
    let cut = cut(cr.name);
    let purse = Purse::of(CHECKS_A_CRATE);
    // (No cover is looked up ahead meanwhile: see `Prefill`.)
    let _opening = OpeningNow::begin();
    let (songs, waiting) = crate::limits::labelled("gems", || gems_now(cr, max, cut, u64::MAX, false, alive, Check::Sure(&purse)));
    let of = |songs: Vec<Track>| songs.into_iter().map(|t| of_crate(cr, t)).collect::<Vec<_>>();
    let (songs, waiting) = (of(songs), of(waiting));
    if !songs.is_empty() || !waiting.is_empty() {
        keep_opening(cr, Opening { cut, made: now, left: purse.left(), songs: songs.clone(), waiting, ..Default::default() });
    }
    // Its card shows four of these songs' covers from now on.
    note_collage(cr, &songs);
    songs
}

/// Whether what is being made is still wanted: the page it is for is still the one
/// open. Asked before each round of questions, so a page left stops asking.
pub type Alive<'a> = &'a (dyn Fn() -> bool + Sync);

pub const ROW_LISTS: &str = "Playlists from this crate";
pub const ROW_SETS: &str = "Long sets and albums";

/// The rows under a crate's songs, each handed over as it is found: playlists from its
/// scene, then long sets. Neither is asked for once the page was left (`alive`).
/// Of each, only those YouTube is known to file as music (a playlist by the video on its
/// cover), asking with what the crate's opening has left of its checks; the rest wait
/// with its songs (`crate_waits`, `crate_more`).
pub fn crate_rows(cr: &Crate, alive: Alive, each: &mut dyn FnMut(&'static str, crate::Kind, Vec<Card>)) {
    if !alive() {
        return;
    }
    // (An opening kept longer than `CRATE_KEPT` is no longer shown: when the crate dug
    // anew found no songs, none took its place, and its rows were still the old ones.)
    let now = crate::now_secs();
    let mut o = opened(cr).filter(|o| opening_fresh(o.made, now)).unwrap_or_else(|| Opening { cut: cut(cr.name), made: now, left: CHECKS_A_CRATE, ..Default::default() });
    if !o.rows_made {
        let purse = Purse::of(o.left);
        let listed = crate::limits::part("lists", || crate::youtube::playlists_listed(cr.query));
        if !alive() {
            return;
        }
        // (A list with a cover of its own is judged by its first video, which takes a
        // browse: looked into later, with the rest that wait.)
        let firsts: Vec<Option<String>> = listed.iter().map(|l| list_first(l, false)).collect();
        let (music, _) = sure_music(&firsts.iter().flatten().cloned().collect::<Vec<_>>(), &purse);
        for (l, first) in listed.into_iter().zip(firsts) {
            match first.as_ref().map(|f| (music.contains(f), crate::youtube::filed_known(f))) {
                Some((true, _)) => o.lists.push(l),
                Some((false, Some(false))) => {}
                _ => o.lists_waiting.push(l),
            }
        }
        if !alive() {
            return;
        }
        let found = crate::youtube::long_sets_found(cr.query);
        if !alive() {
            return;
        }
        let (music, unasked) = sure_music(&found.iter().map(video_id).collect::<Vec<_>>(), &purse);
        o.sets = found.iter().filter(|t| music.contains(&video_id(t))).map(crate::youtube::long_card).collect();
        o.sets_waiting = found.into_iter().filter(|t| unasked.contains(&video_id(t))).collect();
        (o.left, o.rows_made) = (purse.left(), true);
        keep_opening(cr, o.clone());
    }
    for (title, kind, cards) in [(ROW_LISTS, crate::Kind::YtList, o.lists), (ROW_SETS, crate::Kind::YtVideo, o.sets)] {
        if !cards.is_empty() && alive() {
            each(title, kind, cards);
        }
    }
}

/// What of a crate opened still waits to be asked about, for its page to say: how many
/// songs, how many playlists and long sets, and whether the hour has a check left to
/// ask with (`spent`: none, so asking now would learn nothing).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Waits {
    pub songs: usize,
    pub rows: usize,
    pub spent: bool,
}

pub fn crate_waits(cr: &Crate) -> Waits {
    let Some(o) = opened(cr) else { return Waits::default() };
    Waits { songs: o.waiting.len(), rows: o.lists_waiting.len() + o.sets_waiting.len(), spent: crate::youtube::checks_left_for(crate::youtube::Spend::Listed) == 0 }
}

/// What a crate's page says under its songs of what still waits there, and what its
/// link to ask about some of it is called (none once the hour's checks are used up:
/// asking then would learn nothing). None when nothing waits. `shown`: how many songs
/// the page shows.
pub fn waits_said(w: Waits, shown: usize) -> Option<(String, Option<&'static str>)> {
    if w.songs + w.rows == 0 {
        return None;
    }
    let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let what = match (w.songs, w.rows) {
        (songs, 0) => plural(songs, "more song", "more songs"),
        (0, rows) => plural(rows, "playlist or long set", "playlists and long sets"),
        (songs, rows) => format!("{} and {}", plural(songs, "more song", "more songs"), plural(rows, "playlist or long set", "playlists and long sets")),
    };
    let verb = if w.songs + w.rows == 1 { "is" } else { "are" };
    let so_far = if shown == 0 { "None of this crate is known to be music yet: " } else { "" };
    if w.spent {
        return Some((format!("{so_far}{what} here {verb} not checked for being music yet. This hour's checks are used up, so they are asked about later."), None));
    }
    Some((format!("{so_far}{what} here {verb} not checked for being music yet, so not shown."), Some("Check more")))
}

pub const CHECK_MORE_HINT: &str = "Asks YouTube whether a few more of them are music, twelve at most. Only those that are get shown";
pub const FRESH_CUTS_HINT: &str = "Another cut of this crate: other songs, from another corner of it";

/// Whether a crate's page looks further into it by itself this frame: its end is near
/// the view (`near`) after the listener scrolled there (`scrolled`: a short page has
/// its end in view as it opens, and would go on asking by itself until the hour's
/// checks were gone), and not again until the last such look brought more songs
/// (`looked`: how many it showed then).
pub fn looks_further(scrolled: bool, near: bool, songs: usize, looked: Option<usize>) -> bool {
    scrolled && near && looked.is_none_or(|n| songs > n)
}

/// What looking further into a crate found (`crate_more`): the songs to add under those
/// shown, and each row that gained something, whole.
#[derive(Default)]
pub struct More {
    pub songs: Vec<Track>,
    pub rows: Vec<(&'static str, crate::Kind, Vec<Card>)>,
}

/// Looks further into a crate opened: another `CHECKS_A_CRATE` checks at most, asked of
/// what waits. Its rows first, a third of them (so they show at all), then its songs,
/// and whatever is left over back to its rows. What YouTube says isn't music is let go
/// of; what is still unasked goes on waiting.
pub fn crate_more(cr: &Crate, alive: Alive) -> More {
    let Some(mut o) = opened(cr) else { return More::default() };
    if !alive() {
        return More::default();
    }
    let purse = Purse::of(CHECKS_A_CRATE);
    let (lists_before, sets_before) = (o.lists.len(), o.sets.len());
    let rows = Purse::of(purse.take(CHECKS_A_CRATE / 3));
    more_rows(&mut o, &rows);
    purse.give(rows.left());
    let ids: Vec<String> = o.waiting.iter().map(video_id).collect();
    let (music, unasked) = sure_music(&ids, &purse);
    let found: Vec<Track> = still_wanted(o.waiting.iter().filter(|t| music.contains(&video_id(t))).cloned().collect());
    o.waiting.retain(|t| unasked.contains(&video_id(t)));
    let found: Vec<Track> = found.into_iter().filter(|t| !o.songs.iter().any(|s| s.uri == t.uri)).collect();
    o.songs.extend(found.iter().cloned());
    more_rows(&mut o, &purse);
    let mut more = More { songs: found, rows: Vec::new() };
    if o.lists.len() > lists_before {
        more.rows.push((ROW_LISTS, crate::Kind::YtList, o.lists.clone()));
    }
    if o.sets.len() > sets_before {
        more.rows.push((ROW_SETS, crate::Kind::YtVideo, o.sets.clone()));
    }
    if !alive() {
        return More::default();
    }
    // (Its fourth cover may have come only now: its card has its collage at once.)
    note_collage(cr, &o.songs);
    keep_opening(cr, o);
    more
}

/// `crate_more`'s look at the rows: the playlists waiting, each by its first video (a
/// browse for one with a cover of its own; one whose first video cannot be found is let
/// go of, as it can never be made sure of), then the long sets waiting. Half of `purse`
/// to each while both wait.
fn more_rows(o: &mut Opening, purse: &Purse) {
    let share = if o.sets_waiting.is_empty() { purse.left() } else { purse.left().div_ceil(2) };
    let lists: Vec<Card> = o.lists_waiting.drain(..share.min(o.lists_waiting.len())).collect();
    let firsts: Vec<Option<String>> = lists.iter().map(|l| list_first(l, true)).collect();
    let (music, unasked) = sure_music(&firsts.iter().flatten().cloned().collect::<Vec<_>>(), purse);
    let mut back = Vec::new();
    for (l, first) in lists.into_iter().zip(firsts) {
        match first {
            Some(f) if music.contains(&f) => o.lists.push(l),
            Some(f) if unasked.contains(&f) => back.push(l),
            _ => {}
        }
    }
    back.append(&mut o.lists_waiting);
    o.lists_waiting = back;
    let (music, unasked) = sure_music(&o.sets_waiting.iter().map(video_id).collect::<Vec<_>>(), purse);
    o.sets.extend(o.sets_waiting.iter().filter(|t| music.contains(&video_id(t))).map(crate::youtube::long_card));
    o.sets_waiting.retain(|t| unasked.contains(&video_id(t)));
}

/// A song as one dug from this crate: its album names the crate and its place.
fn of_crate(cr: &Crate, t: Track) -> Track {
    Track { album: format!("{} · {}", cr.name, cr.place), ..t }
}

/// The same from another corner of the crate: `turn` is added to the day wherever the
/// day decides what is looked at and in which order, so each turn gives other songs;
/// and nothing with more than `most_plays` plays is taken. `digging`: for the Dig
/// page, whose point is finding what the listener doesn't know yet: the less-played
/// songs lead firmly (a scene of today's too, which otherwise goes by YouTube's order),
/// and a scene of today is also asked for its underground every other day.
pub fn gems_at(cr: &Crate, max: usize, salt: u64, most_plays: u64, digging: bool) -> Vec<Track> {
    gems_while(cr, max, salt, most_plays, digging, &|| true)
}

/// `gems_at`, for as long as it is still wanted (see `Alive`): nothing more is asked,
/// and nothing given, once it isn't.
pub fn gems_while(cr: &Crate, max: usize, salt: u64, most_plays: u64, digging: bool, alive: Alive) -> Vec<Track> {
    crate::limits::labelled("gems", || gems_now(cr, max, salt, most_plays, digging, alive, Check::Batch).0)
}

/// How what a crate's searches found is checked for being music.
enum Check<'a> {
    /// As the Dig and Home's rows are: a batch at a time by the music filter, which
    /// lets through what the hour's checks do not reach.
    Batch,
    /// As a crate opened is: only what YouTube is known to file as music, asking at
    /// most what the purse holds; the rest waits.
    Sure(&'a Purse),
}

/// The crate's songs, and (for a crate opened, `Check::Sure`) those of them still
/// waiting to be asked about, in the order they would be shown.
fn gems_now(cr: &Crate, max: usize, salt: u64, most_plays: u64, digging: bool, alive: Alive, check: Check) -> (Vec<Track>, Vec<Track>) {
    if !alive() {
        return Default::default();
    }
    use crate::limits::part;
    let day = || day() + salt;
    // Different corners of the crate on different days.
    // (Asking for "45 rpm" or "b-side" was tried and pulls in records from anywhere.)
    const ANGLES: [&str; 6] = [" rare", " obscure", " deep cuts", " vinyl", " underground", " forgotten"];
    let turn = (day() as usize + cr.name.len()) % ANGLES.len();
    // A scene of today is asked about as it is now: what went up this past year, and
    // plays do not come into it.
    let now_ask = if digging && day() % 2 == 1 { "underground" } else { "new" };
    let asks = [cr.query.to_owned(), if cr.now { format!("{} {now_ask}", cr.query) } else { format!("{}{}", cr.query, ANGLES[turn]) }];
    let look = if cr.now { crate::youtube::search_recent } else { crate::youtube::search_counted };
    // Two places to look: playlists that people who know the scene put together (the
    // main source; which two of them changes by the day), and plain searches.
    let lists = part("lists", || match check {
        Check::Batch => crate::youtube::playlists(cr.query),
        Check::Sure(_) => crate::youtube::playlists_listed(cr.query),
    });
    // (Left meanwhile: its searches and browses, and the music checks of what they
    // would find, are not spent on a page nobody is looking at.)
    if !alive() {
        return Default::default();
    }
    let chosen: Vec<Card> = match check {
        Check::Batch => (0..2).filter_map(|k| lists.get((day() as usize + k * 3) % lists.len().clamp(1, 6))).cloned().collect(),
        Check::Sure(purse) => sure_lists(&lists, day(), purse),
    };
    if !alive() {
        return Default::default();
    }
    let (found, sounds): (Vec<(Track, u64)>, Vec<(Track, u64)>) = crate::pool::scope(|s| {
        let sounds = s.spawn(|| part("sound", || crate::youtube::sound_search(cr.query, 20)));
        let searches: Vec<_> = asks.iter().map(|q| s.spawn(move || part("search", || look(q).into_iter().take(16).collect::<Vec<_>>()))).collect();
        let from_lists: Vec<_> = chosen.iter().map(|list| s.spawn(move || part("browse", || crate::youtube::playlist_kept(&list.id)))).collect();
        // Only the top of each search: further down YouTube drifts off the subject.
        (from_lists.into_iter().chain(searches).flat_map(|j| j.join().unwrap_or_default()).collect(), sounds.join().unwrap_or_default())
    });
    let found: Vec<(Track, u64)> = found.into_iter().filter(|(_, plays)| *plays <= most_plays).collect();
    let sounds: Vec<(Track, u64)> = sounds.into_iter().filter(|(_, plays)| *plays <= most_plays).collect();
    if !alive() {
        return Default::default();
    }
    let lean = match (digging, cr.now) {
        (true, false) => 1.2,
        (true, true) => 0.9,
        (false, false) => 0.6,
        (false, true) => 0.0,
    };
    let (picked, waiting) = match check {
        Check::Batch => (pick_at(found, max, lean, salt), Vec::new()),
        Check::Sure(purse) => {
            // Down the order, those that may yet be shown: asked about as far as the
            // purse goes, shown only if YouTube said music.
            let ranked: Vec<Track> = ranked_at(found, lean, salt).into_iter().filter(|t| crate::youtube::filed_known(&video_id(t)) != Some(false)).take(max).collect();
            let (music, unasked) = sure_music(&ranked.iter().map(video_id).collect::<Vec<_>>(), purse);
            let (sure, rest): (Vec<Track>, Vec<Track>) = ranked.into_iter().partition(|t| music.contains(&video_id(t)));
            (sure, rest.into_iter().filter(|t| unasked.contains(&video_id(t))).collect())
        }
    };
    // From SoundCloud too, one to YouTube's two: single songs that have been listened
    // to, one per uploader, starting somewhere else in the answers each day.
    let heard = history();
    let mut by: Vec<String> = Vec::new();
    let mut sounds: Vec<Track> = sounds
        .into_iter()
        // (On the Dig, nothing SoundCloud has played a million times: those are known.)
        .filter(|(t, plays)| *plays >= 500 && (!digging || (*plays < 1_000_000 && !dig_junk(&t.name.to_lowercase()))) && (100_000..=600_000).contains(&t.duration_ms) && !unwanted(t) && !heard.iter().any(|h| h.uri == t.uri))
        .map(|(t, _)| t)
        .filter(|t| {
            let new = !by.contains(&t.artists);
            by.push(t.artists.clone());
            new
        })
        .collect();
    if !sounds.is_empty() {
        let turn = day() as usize % sounds.len();
        sounds.rotate_left(turn);
    }
    sounds.truncate(max / 3 + 2);
    let mut sounds = part("sound", || crate::youtube::sound_playable(sounds));
    sounds.truncate(max / 3);
    let mut all = crate::youtube::blend(picked, sounds, crate::youtube::same_song);
    all.truncate(max);
    (all, waiting)
}

/// From songs with their play counts, a varied handful: single tracks, one per uploader,
/// none already played here, in a shuffled order. `lean` says how much less-played
/// songs are favoured: 0 not at all (plays do not matter), 0.6 a gentle nudge, which
/// is what a crate uses, about 1 firm, for the Dig. Well-known songs still turn up;
/// they just do not lead. An artist with several songs among them is represented by
/// the one ranked highest, so with a lean, by a lesser-known song of theirs rather
/// than the hit YouTube lists first.
/// The shuffle is the one of `turn` days from now.
fn pick_at(found: Vec<(Track, u64)>, max: usize, lean: f32, turn: u64) -> Vec<Track> {
    // Only music: checked a batch at a time, down the order, until there is enough.
    let mut picked: Vec<Track> = Vec::new();
    let ranked = ranked_at(found, lean, turn);
    for batch in ranked.chunks(max.max(8)) {
        if picked.len() >= max {
            break;
        }
        picked.extend(crate::youtube::music_only(batch.to_vec()));
    }
    picked.truncate(max);
    picked
}

/// `pick_at`'s order, before any of it is checked for being music: the songs worth
/// showing, one per artist, shuffled and leant as it says, then as the listener's taste
/// has them (`by_taste`).
fn ranked_at(found: Vec<(Track, u64)>, lean: f32, turn: u64) -> Vec<Track> {
    let day = || day() + turn;
    let heard: Vec<(String, String)> = history().into_iter().map(|t| (t.uri, t.artists.to_lowercase())).collect();
    let mut ranked: Vec<(f32, Track)> = Vec::new();
    let mut songs: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (place, (t, views)) in found.into_iter().enumerate() {
        let title = t.name.to_lowercase();
        // One song, not a mix or a whole album; and not the machine-made "lost tapes"
        // that fill the very bottom of YouTube, which nobody has listened to.
        let song = (100_000..=600_000).contains(&t.duration_ms) && !["full album", "playlist", "compilation", " mix", "hour", "lofi", "lo-fi", "ai "].iter().any(|w| title.contains(w));
        // Dug for (a firm lean): a real record by its artist, heard by a few thousand
        // people at least, not a beat for sale, an edit, a parody or a clip.
        let digging = lean >= 0.9;
        if digging && (views < 5_000 || dig_junk(&title)) {
            continue;
        }
        if !song || views < 1_500 || unwanted(&t) || heard.iter().any(|(uri, by)| *uri == t.uri || (!by.is_empty() && *by == t.artists.to_lowercase())) {
            continue;
        }
        if ranked.iter().any(|(_, r)| r.uri == t.uri) {
            continue;
        }
        // The same song put up by someone else (its artist and title boiled down,
        // `song_key`; only where both are told): once is enough, the first found.
        let key = song_key(&t);
        if !key.starts_with('|') && !key.ends_with('|') && !songs.insert(key) {
            continue;
        }
        // YouTube's own order says how well it fits; the fewer plays, the further up it moves.
        // Mostly a shuffle (another one each day, so a crate does not show the same top
        // row every time), tilted by `lean` towards songs with fewer plays.
        let shuffle = ((place as u64 * 2654435761 + day() * 97) % 100) as f32 / 100.0;
        ranked.push(((views as f32).log10() * lean + shuffle * 2.0, t));
    }
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    // One per artist: the first of theirs in the order, after the lean has had its say.
    let mut seen: Vec<String> = Vec::new();
    ranked.retain(|(_, t)| {
        let by = t.artists.to_lowercase();
        let new = !seen.contains(&by);
        seen.push(by);
        new
    });
    by_taste(ranked.into_iter().map(|(_, t)| t).collect())
}

/// Songs found, in the order the listener's taste has them (`taste::rerank`: gently, so
/// with nothing learned of any of them the order stays as it was), and those cooling
/// off after being skipped (`taste::cooling`) last: not gone, but behind everything
/// else, where a crate's few music checks seldom reach them.
pub(crate) fn by_taste(songs: Vec<Track>) -> Vec<Track> {
    let now = crate::now_secs();
    let (mut keen, cooling): (Vec<Track>, Vec<Track>) = songs.into_iter().partition(|t| !crate::taste::cooling(t, now));
    crate::taste::rerank(&mut keen, now);
    keen.extend(cooling);
    keen
}

/// Uploads the Dig leaves out: beats and instrumentals for sale, slowed or sped-up
/// edits, TikTok/CapCut/AMV/status edits, "X but it's Y" parodies, battles, compilations
/// of footage and old-school beat tapes. Genuine DJ club edits (e.g. in "Bootlegs & club
/// edits") are preserved.
fn dig_junk(title: &str) -> bool {
    const WORDS: [&str; 25] = [
        "sampled beat", "gym", "motivational", "historical", "evolution of", "documentary", "type beat", "instrumental", "[free]", "(free)", "free beat", "rap beat", "hip hop beat", "prod. by", "slowed", "sped up", "reverb", "nightcore", "but it's", "but its", " vs ", " battle", "footage", "8d audio", "bass boosted",
    ];
    const EDIT_JUNK: [&str; 5] = ["slowed", "tiktok", "capcut", "amv", "status"];
    let clean = title.replace("radio edit", "");
    WORDS.iter().any(|w| clean.contains(w)) || ((said(&clean, "edit") > 0 || said(&clean, "edits") > 0) && EDIT_JUNK.iter().any(|w| clean.contains(w)))
}

/// The next songs after `cur`, staying with what was asked for: more by the same
/// artist (the rest of the album first), songs by the artists next to them, and what
/// the service itself would play next (`similar`). An artist other than the one being
/// played gets two songs at most, and nothing turned down comes back.
/// Autoplay's songs while this PC is offline (see `net`): songs on this PC alone, its
/// own files and the songs played here whose audio is in the bank, the artist's own
/// first, then the rest, a different turn of each every ten minutes.
pub fn from_this_pc(cur: &Track) -> Vec<Track> {
    let mut here = crate::local::all();
    here.retain(|t| !crate::local::missing(&t.uri));
    here.extend(history().into_iter().take(2000).filter(|t| !crate::local::is_local(&t.uri) && crate::youtube::is_banked(t)));
    this_pc_picks(cur, here, crate::now_secs() as usize / 600, &unwanted)
}

/// `from_this_pc`, from the songs here: one of each song, none unwanted, the artist's
/// own first, each part turned by `turn`.
fn this_pc_picks(cur: &Track, here: Vec<Track>, turn: usize, unwanted: &dyn Fn(&Track) -> bool) -> Vec<Track> {
    let song = |t: &Track| {
        let (artist, title, _) = crate::lyrics::wanted(t);
        format!("{}|{}", crate::lyrics::norm(&artist), crate::lyrics::norm(&title))
    };
    let seed = crate::catalog::by(cur);
    let mut seen = std::collections::HashSet::from([song(cur)]);
    let (mut own, mut rest) = (Vec::new(), Vec::new());
    for t in here {
        if t.uri == cur.uri || unwanted(&t) || !seen.insert(song(&t)) {
            continue;
        }
        if crate::catalog::one_artist(&seed, &crate::catalog::by(&t)) { own.push(t) } else { rest.push(t) }
    }
    for part in [&mut own, &mut rest] {
        if !part.is_empty() {
            let n = turn % part.len();
            part.rotate_left(n);
        }
    }
    own.truncate(6);
    own.into_iter().chain(rest).take(25).collect()
}

pub fn radio(cur: &Track, similar: Vec<Track>) -> Vec<Track> {
    // The lead artist, boiled down: "2Pac ft. Dr. Dre" and "2Pac" are one artist, and so
    // are "Snoop Dogg" and the channel "SnoopDoggTV"; but "Earth" is not "Earth, Wind &
    // Fire" (see `catalog::one_artist`).
    let who = crate::catalog::by;
    let song = |t: &Track| {
        let (artist, title, _) = crate::lyrics::wanted(t);
        format!("{}|{}", crate::catalog::readings(&artist).pop().unwrap_or_default(), crate::lyrics::norm(&title))
    };
    let now = crate::now_secs();
    let turn = now as usize / 600;
    let (mut own, mut adjacent) = crate::catalog::around(cur, turn);
    let mut similar = similar;
    crate::taste::rerank(&mut own, now);
    crate::taste::rerank(&mut adjacent, now);
    crate::taste::rerank(&mut similar, now);
    let allowed_mods = track_modifiers(cur);
    let heard: std::collections::HashSet<String> = history().into_iter().take(300).map(|t| song(&t)).collect();
    let seed = who(cur);
    let same = |a: &[String], b: &[String]| crate::catalog::one_artist(a, b);
    // How close to stay is the listener's choice: the order to draw from, and how many
    // of the twelve may be the artist's own.
    let (order, own_most) = match crate::config::load().reach {
        0 => ([0, 0, 1, 0, 1, 0, 2, 0, 1, 0, 1, 0], 7),
        1 => ([0, 1, 2, 1, 0, 2, 1, 2, 0, 1, 2, 1], 4),
        _ => ([1, 2, 1, 2, 0, 1, 2, 1, 2, 1, 2, 1], 1),
    };
    let mut songs = vec![song(cur)];
    let mut artists: Vec<(Vec<String>, usize)> = vec![(seed.clone(), 0)];
    // Takes the next song of a list that is new here and whose artist still has room.
    let mut next = |list: &mut std::vec::IntoIter<Track>, again: bool| -> Option<Track> {
        for t in list.by_ref() {
            let (name, key) = (who(&t), song(&t));
            if t.uri == cur.uri || unwanted(&t) || strays_modifier_allowed(&allowed_mods, &t) || songs.contains(&key) || (!again && heard.contains(&key)) {
                continue;
            }
            let at = artists.iter().position(|(a, _)| same(a, &name)).unwrap_or_else(|| {
                artists.push((name.clone(), 0));
                artists.len() - 1
            });
            if artists[at].1 >= if same(&seed, &name) { own_most } else { 2 } {
                continue;
            }
            artists[at].1 += 1;
            songs.push(key);
            return Some(t);
        }
        None
    };
    let (mut own, mut adjacent, mut near) = (own.into_iter(), adjacent.into_iter(), similar.into_iter());
    let mut out = Vec::new();
    // 0 is the artist's own, 1 a neighbour's, 2 the service's pick.
    for from in order {
        // More by the artist may be something heard before; the rest is new.
        let found = match from {
            0 => next(&mut own, true).or_else(|| next(&mut near, false)).or_else(|| next(&mut adjacent, false)),
            1 => next(&mut adjacent, false).or_else(|| next(&mut near, false)).or_else(|| next(&mut own, true)),
            _ => next(&mut near, false).or_else(|| next(&mut adjacent, false)).or_else(|| next(&mut own, true)),
        };
        out.extend(found);
    }
    out
}

/// Shelves that stay close to what was played: for each of the artists played lately
/// (the lead artists of `seeds`, newest first) songs by the artists next to them, and
/// one row of those neighbouring artists themselves.
pub fn near(seeds: &[Track]) -> (Vec<(String, Vec<Card>)>, Vec<Card>) {
    let turn = day() as usize;
    // Each with a song of theirs, which tells apart artists of one name.
    let mut names: Vec<(String, String)> = Vec::new();
    for (name, song) in seeds.iter().filter_map(|t| Some((subject(t)?, crate::lyrics::wanted(t).1))) {
        if names.len() < 6 && !names.iter().any(|n| crate::lyrics::norm(&n.0) == crate::lyrics::norm(&name)) {
            names.push((name, song));
        }
    }
    let found: Vec<Option<(Card, Vec<Card>)>> = crate::pool::scope(|s| {
        let jobs: Vec<_> = names.iter().map(|(name, song)| s.spawn(move || crate::catalog::lead(name, song).map(|a| { let near = crate::catalog::related(&a.id); (a, near) }))).collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    let found: Vec<(Card, Vec<Card>)> = found.into_iter().flatten().filter(|(_, near)| near.len() >= 4).collect();
    let played: Vec<String> = found.iter().map(|(a, _)| a.id.clone()).collect();
    // Songs for the three played most lately: two each from eight neighbours.
    let seed_mods: Vec<&'static str> = seeds.iter().flat_map(track_modifiers).collect();
    let shelves: Vec<(String, Vec<Card>)> = crate::pool::scope(|s| {
        let jobs: Vec<_> = found.iter().take(3).map(|(artist, near)| {
            let seed_mods = seed_mods.clone();
            s.spawn(move || {
                let songs: Vec<Vec<Track>> = crate::pool::scope(|s| {
                    let jobs: Vec<_> = near.iter().take(8).map(|c| s.spawn(move || crate::catalog::top(&c.id, 10).into_iter().skip(1 + turn % 4).take(2).collect::<Vec<_>>())).collect();
                    jobs.into_iter().map(|j| j.join().unwrap_or_default()).collect()
                });
                let cards: Vec<Card> = (0..2).flat_map(|n| songs.iter().filter_map(move |list| list.get(n))).filter(|t| !unwanted(t) && !strays_modifier_allowed(&seed_mods, t)).map(crate::catalog::song_card).collect();
                (format!("Because you played {}", artist.name), cards)
            })
        }).collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).filter(|(_, cards)| cards.len() >= 5).collect()
    });
    // The neighbours themselves, one from each played artist in turn.
    let mut artists: Vec<Card> = Vec::new();
    for n in 0..6 {
        for card in found.iter().filter_map(|(_, near)| near.get(n)) {
            if artists.len() < 18 && !played.contains(&card.id) && !artists.iter().any(|a| a.id == card.id) {
                artists.push(card.clone());
            }
        }
    }
    (shelves, artists)
}

/// What digging adds to Home.
#[derive(Default, Clone)]
pub struct Home {
    /// Crates of old records to dig through, and scenes of today.
    pub crates: Vec<Card>,
    pub scenes: Vec<Card>,
    /// The songs of one crate and of one scene, each under its shelf title.
    pub from_crate: Option<(String, Vec<Track>)>,
    pub from_scene: Option<(String, Vec<Track>)>,
}

/// How often at most Home's rows that ask YouTube (the crates and scenes, what is
/// popular, the shelves from the artists played) are made again: half an hour. Its
/// rows made from what is on this PC are made again for every song, as before.
pub const HOME_ASKS_EVERY: u64 = 30 * 60;

/// One of Home's rows that ask YouTube, as last made (see `HOME_ASKS_EVERY`).
pub struct Asked<T> {
    /// When it was last made, and what it was.
    last: std::sync::Mutex<Option<(u64, std::sync::Arc<T>)>>,
    /// Held while it is made: a second Home load waits for the first's rows rather
    /// than asking for them beside it.
    making: std::sync::Mutex<()>,
}

impl<T> Asked<T> {
    pub const fn new() -> Self {
        Self { last: std::sync::Mutex::new(None), making: std::sync::Mutex::new(()) }
    }

    /// The rows: as last made, if that was within `HOME_ASKS_EVERY`; made now (`make`)
    /// if `may_ask` (Home is being opened, or is the page showing in a window that can
    /// be seen); else as last made, however long ago, or none. Rows that came back
    /// empty (offline, say) are made again at the next load that may ask.
    pub fn get(&self, may_ask: bool, empty: impl Fn(&T) -> bool, make: impl FnOnce() -> T) -> Option<std::sync::Arc<T>> {
        self.get_at(crate::now_secs(), may_ask, empty, make)
    }

    fn get_at(&self, now: u64, may_ask: bool, empty: impl Fn(&T) -> bool, make: impl FnOnce() -> T) -> Option<std::sync::Arc<T>> {
        let _one = self.making.lock().unwrap_or_else(|e| e.into_inner());
        let last = self.last.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match last {
            Some((at, rows)) if now < at + HOME_ASKS_EVERY && !empty(&rows) => Some(rows),
            _ if may_ask => {
                let rows = std::sync::Arc::new(make());
                *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some((now, rows.clone()));
                Some(rows)
            }
            last => last.map(|(_, rows)| rows),
        }
    }

    /// Whether the rows were made (or tried) within `HOME_ASKS_EVERY`.
    pub fn fresh(&self) -> bool {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(at, _)| crate::now_secs() < at + HOME_ASKS_EVERY)
    }

    /// The rows as last made, however long ago.
    pub fn last(&self) -> Option<std::sync::Arc<T>> {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, rows)| rows.clone())
    }

    /// Whether they were ever made in this run.
    pub fn made(&self) -> bool {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }
}

/// Whether Home is the page showing, in a window that can be seen (not minimised, not
/// the mini player): only then, or when it is being opened, may its rows ask YouTube.
static HOME_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_home_shown(shown: bool) {
    HOME_SHOWN.store(shown, std::sync::atomic::Ordering::Relaxed);
}

pub fn home_shown() -> bool {
    HOME_SHOWN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn home() -> Home {
    crate::pool::scope(|s| {
        let old = s.spawn(|| home_row(false));
        let new = s.spawn(|| home_row(true));
        let (old_cards, new_cards) = (s.spawn(|| home_cards(false)), s.spawn(|| home_cards(true)));
        Home { crates: old_cards.join().unwrap_or_default(), scenes: new_cards.join().unwrap_or_default(), from_crate: old.join().ok().flatten(), from_scene: new.join().ok().flatten() }
    })
}

/// The crates (`now`: the scenes of today) Home puts forward.
/// Choosing them asks nothing of anyone (`listened`).
pub fn home_crates(now: bool) -> Vec<&'static Crate> {
    for_you(8, now)
}

/// Home's row of crates (`now`: of scenes) as cards, with their covers; the crates end
/// with the card that opens every crate.
pub fn home_cards(now: bool) -> Vec<Card> {
    let mut cards = covered(home_crates(now));
    if !now {
        cards.push(Card { name: "Every crate".into(), ..all_card() });
    }
    cards
}

/// What `home_cards` shows before any cover is looked up (see `cards_now`).
pub fn home_cards_now(now: bool) -> Vec<Card> {
    let mut cards = cards_now(&home_crates(now)).0;
    if !now {
        cards.push(Card { name: "Every crate".into(), ..all_card() });
    }
    cards
}

/// The title of Home's row of songs from a crate (`now`: from a scene).
pub fn home_row_title(cr: &Crate) -> String {
    if cr.now { format!("Right now: {} ({})", cr.name, cr.place) } else { format!("From the crates: {} ({})", cr.name, cr.place) }
}

/// The songs of the first crate (`now`: scene) Home puts forward, under their shelf
/// title; the second is tried, after, only when the first has fewer than 5.
pub fn home_row(now: bool) -> Option<(String, Vec<Track>)> {
    if newcomer() {
        return newcomers_row(now);
    }
    home_crates(now).into_iter().take(2).find_map(|cr| {
        let songs = gems(cr, 16);
        (songs.len() >= 5).then(|| (home_row_title(cr), songs))
    })
}

/// `home_row` for a newcomer: the first crate's songs from one search, unchecked.
fn newcomers_row(now: bool) -> Option<(String, Vec<Track>)> {
    let cr = home_crates(now).into_iter().next()?;
    let look = if now { crate::youtube::search_recent } else { crate::youtube::search_counted };
    let found = crate::limits::labelled("gems", || crate::limits::part("search", || look(cr.query)));
    let songs = unchecked_if(true, || pick_at(found, 16, if now { 0.0 } else { 0.6 }, 0));
    (songs.len() >= 5).then(|| (home_row_title(cr), songs))
}

// ---- Digging: an endless shuffle through the crates, kept to what is asked for.

/// What a dig is kept to. Nothing chosen in a row means all of it.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Filter {
    /// 0 a plain shuffle, 1 leaning to the listener's own kinds of music, 2 only
    /// what is being made now, 3 what was saved while digging, 4 records drawn
    /// from Discogs, which has filters of its own (`discogs::Wanted`).
    pub mode: u8,
    /// The kinds of music wanted: bit `f` for `FAMILIES[f]`.
    pub sounds: u8,
    /// The parts of the world wanted: bit `r` for `REGIONS[r]`.
    pub places: u16,
    /// The times wanted: bit `e` for `ERAS[e]`.
    pub eras: u8,
    /// How far from the well-known: an index into `DEPTHS`.
    pub depth: u8,
}

/// A dig starts as "For You": near what the listener plays.
impl Default for Filter {
    fn default() -> Self {
        Self { mode: 1, sounds: 0, places: 0, eras: 0, depth: 0 }
    }
}

/// The times a crate can be from; the last is the scenes of today.
pub const ERAS: [&str; 7] = ["Before 1970", "1970s", "1980s", "1990s", "2000s", "2010s on", "Right now"];
/// How far down to dig, each with the most plays a song may have.
pub const DEPTHS: [(&str, u64); 3] = [("Anything", u64::MAX), ("Under 250K plays", 250_000), ("Under 25K plays", 25_000)];
/// The last is another source altogether: records from Discogs (see `discogs`).
pub const MODES: [&str; 5] = ["Shuffle", "For You", "Trending", "Favorites", "Discogs"];

impl Filter {
    fn takes(&self, cr: &Crate) -> bool {
        let wanted = |bits: u32, bit: usize| bits == 0 || bits & (1 << bit) != 0;
        // (A crate is of every decade it spans: `Crate::eras`.)
        let of_time = |bits: u32| bits == 0 || bits & cr.eras as u32 != 0;
        wanted(self.sounds as u32, cr.family as usize) && wanted(self.places as u32, cr.region as usize) && if self.mode == 2 { cr.now } else { of_time(self.eras as u32) }
    }

    /// The crates this dig goes through.
    pub fn crates(&self) -> Vec<&'static Crate> {
        CRATES.iter().filter(|cr| self.takes(cr)).collect()
    }
}

/// Those of `names` whose bit is on in `bits`, said in a few words: `all` when none
/// is chosen, one or two by name, more as the first two and how many besides.
fn some_of(names: &[&str], bits: u32, all: &str) -> String {
    let on: Vec<&str> = names.iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).map(|(_, n)| *n).collect();
    match on.len() {
        0 => all.to_owned(),
        1 | 2 => on.join(", "),
        n => format!("{}, {} +{}", on[0], on[1], n - 2),
    }
}

/// What a dig is kept to, said in one line: its mode, then each of the rows of its
/// filters as it stands ("For You · Jazz · Everywhere · 1970s, 1980s · Anything"). It
/// is what the filters' bar shows while they are folded away (`views::filter_drawer`),
/// so what is being dug through can be read without them taking half the window.
/// (`discogs`: what a dig through Discogs is kept to, said when that is the mode.)
pub fn filter_said(f: &Filter, discogs: &crate::discogs::Wanted) -> String {
    let mode = MODES.get(f.mode as usize).copied().unwrap_or(MODES[0]);
    let parts: Vec<String> = match f.mode {
        3 => vec!["What you saved while digging".to_owned()],
        4 => {
            let kind = match (discogs.genre.as_str(), discogs.style.as_str()) {
                ("", _) => "Any genre".to_owned(),
                (genre, "") => genre.to_owned(),
                (genre, style) => format!("{genre}: {style}"),
            };
            let country = if discogs.country.trim().is_empty() { "Any country".to_owned() } else { discogs.country.trim().to_owned() };
            let rarity = crate::discogs::RARITIES.get(discogs.rarity as usize).map_or("Anything", |r| r.0);
            vec![kind, country, some_of(&ERAS, discogs.eras as u32, "Any years"), rarity.to_owned()]
        }
        mode => {
            let mut parts = vec![some_of(&FAMILIES, f.sounds as u32, "All sounds"), some_of(&REGIONS, f.places as u32, "Everywhere")];
            // ("Trending" is the scenes of today, whatever the time asked for.)
            if mode != 2 {
                parts.push(some_of(&ERAS, f.eras as u32, "Any time"));
            }
            parts.push(DEPTHS.get(f.depth as usize).map_or(DEPTHS[0].0, |d| d.0).to_owned());
            parts
        }
    };
    std::iter::once(mode.to_owned()).chain(parts).collect::<Vec<_>>().join(" \u{b7} ")
}

/// How many of a dig's rows of filters are set to something (the mode is not one):
/// said on the filters' bar, so a dig kept to something says so while they are folded.
pub fn filters_on(f: &Filter, discogs: &crate::discogs::Wanted) -> usize {
    match f.mode {
        3 => 0,
        4 => [!discogs.genre.is_empty(), !discogs.style.is_empty(), !discogs.country.trim().is_empty(), discogs.eras != 0, discogs.rarity != 0].into_iter().filter(|on| *on).count(),
        mode => [f.sounds != 0, f.places != 0, mode != 2 && f.eras != 0, f.depth != 0].into_iter().filter(|on| *on).count(),
    }
}

/// Whether what is behind a card comes from the internet alone, so offline (see `net`)
/// it is greyed and opens nothing: the crates' pages, and a crate.
pub fn card_needs_net(id: &str) -> bool {
    id.starts_with("crates:") || id.starts_with("crate:")
}

/// What a page of digging with no songs says once it is done loading: what happened,
/// why, and what its button to ask again is called (none where asking again changes
/// nothing). `label` is the page's ("dig", "crate"), `mode` the Dig's (`Filter::mode`),
/// `online` whether the internet may be asked (`net::up`). None for a page that isn't
/// one of digging.
pub fn nothing_dug(label: &str, mode: u8, online: bool) -> Option<(&'static str, &'static str, Option<&'static str>)> {
    match label {
        "dig" if mode == 3 => Some(("Nothing saved while digging yet.", "Liking a song found while digging collects it here.", None)),
        "dig" if !online => Some((crate::net::OFFLINE, "The shuffle's songs come from the internet. They are dug up once it is back online.", Some("Dig again"))),
        "dig" => Some(("Nothing came up this time.", "The crates did not answer, or nothing fits these filters.", Some("Dig again"))),
        "crate" if !online => Some((crate::net::OFFLINE, "A crate's songs come from the internet. They are dug up once it is back online.", Some("Try again"))),
        "crate" => Some(("Nothing came up from this crate.", "Nowhere answered with its songs just now. Try again in a moment.", Some("Try again"))),
        _ => None,
    }
}

/// Whether the next Dig is made ready ahead of being opened. It asks YouTube for five
/// crates' songs, so only where that serves: the crates' own shuffles (not the saved
/// songs, a list read from this PC, nor Discogs, whose every draw is a round of
/// questions to it), online, and not after a Dig that brought nothing up (`came_up`:
/// the next would bring as little).
pub fn warms_ahead(mode: u8, online: bool, came_up: bool) -> bool {
    online && came_up && !matches!(mode, 3 | 4)
}

/// Whether a Dig's page ends in its button to go on ("Keep digging"): one that goes on
/// (`endless`), done loading, with songs to go on from (`songs`). An empty one has its
/// own "Dig again" where its songs would be (`nothing_dug`), and no second one under it.
pub fn keeps_digging(label: &str, loading: bool, endless: bool, songs: usize) -> bool {
    label == "dig" && !loading && endless && songs > 0
}

/// Whether asking for the Dig (the pill in the top bar, its shortcut) opens it from
/// the page at `url` (a `Nav::YouTube`'s; None for any other page): from everywhere
/// but the Dig itself. From a crate or the crates' own pages too, which are lit as
/// digging but are not the Dig.
pub fn dig_opens_from(url: Option<&str>) -> bool {
    url != Some("crates:dig")
}

/// What one of digging's tabs is called in the room it has: its name where that fits
/// (`name_w` wide, in `room`), else its short one ("Your crates" as "Yours"), never a
/// name cut off at the tab's edge.
pub fn tab_name<'a>(name: &'a str, short: &'a str, name_w: f32, room: f32) -> &'a str {
    if name_w <= room { name } else { short }
}

/// A number that is another one every time it is asked for.
pub(crate) fn chance() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let mut x = now ^ LAST.fetch_add(0x9E3779B97F4A7C15, std::sync::atomic::Ordering::Relaxed);
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51AFD7ED558CCD);
    x ^ (x >> 33)
}

fn dug_file() -> std::path::PathBuf {
    crate::config::dir().join("dug.json")
}

/// The songs a dig has put forward, so those saved from one can be told apart.
pub fn dug() -> Vec<String> {
    std::fs::read(dug_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Whether the dig as it is set now goes on and on: the saved songs are a list with
/// an end.
pub fn endless() -> bool {
    crate::config::load().dig.mode != 3
}

/// The next stretch of a dig, none of it in `have`: from the crates, or from Discogs
/// when that is the mode. What it puts forward is remembered as dug.
pub fn stream(filter: &Filter, have: &[String]) -> Vec<Track> {
    let mut out = Vec::new();
    stream_each(filter, have, &mut |some| out.extend(some));
    out
}

/// The same, handed over in parts as they are found, so the first songs can show
/// while the slowest crates are still being asked.
pub fn stream_each(filter: &Filter, have: &[String], each: &mut dyn FnMut(Vec<Track>)) {
    stream_each_while(filter, have, &|| true, each)
}

/// `stream_each`, for as long as it is still wanted (see `Alive`).
pub fn stream_each_while(filter: &Filter, have: &[String], alive: Alive, each: &mut dyn FnMut(Vec<Track>)) {
    let mut found: Vec<String> = Vec::new();
    let mut pass = |some: Vec<Track>| {
        if !some.is_empty() {
            found.extend(some.iter().map(|t| t.uri.clone()));
            each(some);
        }
    };
    if filter.mode == 4 {
        crate::discogs::dig_each(have, alive, &mut pass);
    } else {
        from_crates(filter, have, alive, &mut pass);
    }
    if found.is_empty() {
        return;
    }
    let mut known = dug();
    known.extend(found);
    let from = known.len().saturating_sub(3000);
    let _ = crate::config::save(dug_file(), serde_json::to_string(&known[from..]).unwrap_or_default());
}

/// A few songs from each of a handful of crates drawn by lot from those the filter
/// takes, each named for its crate, and none of `have`. "For You" keeps to the
/// listener's own kinds of music and those next door to them, their own three times
/// as often; a crate whose songs keep being skipped is left out (see `skipped_crate`).
fn from_crates(filter: &Filter, have: &[String], alive: Alive, each: &mut dyn FnMut(Vec<Track>)) {
    if !alive() {
        return;
    }
    let mut pool = filter.crates();
    let kept: Vec<&'static Crate> = pool.iter().copied().filter(|c| !skipped_crate(c.name)).collect();
    if !kept.is_empty() {
        pool = kept;
    }
    if pool.is_empty() {
        return;
    }
    if filter.mode == 1 {
        let (lane, door, _) = piles();
        let near: Vec<&'static Crate> = pool.iter().copied().filter(|c| lane.iter().chain(&door).any(|p| p.name == c.name)).collect();
        // Before there is any taste to go by, or when the filter leaves nothing near, the
        // whole pool.
        if !near.is_empty() {
            pool = near;
        }
        let again = |pile: &[&'static Crate], times: usize| -> Vec<&'static Crate> { pool.iter().filter(|c| pile.iter().any(|p| p.name == c.name)).flat_map(|c| std::iter::repeat_n(*c, times)).collect() };
        let more: Vec<&Crate> = again(&lane, 2);
        pool.extend(more);
    }
    let mut drawn: Vec<&Crate> = Vec::new();
    for _ in 0..40 {
        let cr = pool[(chance() % pool.len() as u64) as usize];
        if drawn.len() < 5 && !drawn.iter().any(|d| d.name == cr.name) {
            drawn.push(cr);
        }
    }
    let most = DEPTHS[(filter.depth as usize).min(DEPTHS.len() - 1)].1;
    // The first two crates to answer are handed over together, the rest once all have:
    // songs show after the quicker crates rather than the slowest.
    let mut given: Vec<String> = have.to_vec();
    let mut deal = |found: &[Vec<Track>]| {
        // The crates take turns, so two songs in a row are never from the same one.
        let mut out: Vec<Track> = Vec::new();
        for i in 0..6 {
            for t in found.iter().filter_map(|songs| songs.get(i)) {
                if !given.contains(&t.uri) {
                    given.push(t.uri.clone());
                    out.push(t.clone());
                }
            }
        }
        each(out);
    };
    crate::pool::scope(|s| {
        let (tx, rx) = std::sync::mpsc::channel();
        for cr in &drawn {
            let tx = tx.clone();
            s.spawn(move || {
                let songs = gems_while(cr, 6, chance() % 365, most, true, alive).into_iter().map(|t| of_crate(cr, t)).collect::<Vec<_>>();
                let _ = tx.send(songs);
            });
        }
        drop(tx);
        let mut waiting: Vec<Vec<Track>> = Vec::new();
        let mut first = true;
        for songs in rx {
            if !songs.is_empty() {
                waiting.push(songs);
            }
            if first && waiting.len() == 2 {
                deal(&std::mem::take(&mut waiting));
                first = false;
            }
        }
        if !waiting.is_empty() {
            deal(&waiting);
        }
    });
}

#[cfg(test)]
mod tests {
    /// Held by every test that saves a crate: each change reads the saved crates and
    /// writes them all back, so two at once would put back what the other took out.
    fn crates_held() -> std::sync::MutexGuard<'static, ()> {
        static HELD: std::sync::Mutex<()> = std::sync::Mutex::new(());
        HELD.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A crate's heart: saved once however often, taken out again, and never both saved
    /// and turned down. (Names of their own, as other tests share the files.)
    #[test]
    fn a_crate_saved_is_kept_once_and_never_also_turned_down() {
        use super::{is_liked_crate, like_crate, liked_crates, pass, passed};
        let _held = crates_held();
        let name = "Test Crate Liked 7f3a";
        // (Run alone, the test's settings folder isn't there yet.)
        let _ = std::fs::create_dir_all(crate::config::dir());
        like_crate(name, true);
        like_crate(name, true);
        assert!(is_liked_crate(name));
        assert_eq!(liked_crates().iter().filter(|n| *n == name).count(), 1);
        // Read back from the file, as after a restart.
        *super::LIKED_CRATES.write().unwrap() = None;
        assert!(is_liked_crate(name));
        like_crate(name, false);
        assert!(!is_liked_crate(name));
        like_crate(name, false);
        assert!(!is_liked_crate(name));
        // Turned down: no longer saved.
        let other = "Test Crate Passed 9c1e";
        like_crate(other, true);
        pass(2, other, other);
        assert!(!is_liked_crate(other));
        assert!(passed().iter().any(|(k, key, _)| *k == 2 && key == other));
        // Saved again: no longer turned down.
        like_crate(other, true);
        assert!(is_liked_crate(other));
        assert!(!passed().iter().any(|(k, key, _)| *k == 2 && key == other));
        like_crate(other, false);
    }

    /// A song turned down is left out under any id it comes by (Spotify's, a record's,
    /// an upload's), by its artist and title; a list kept before that (ids alone) still
    /// leaves its songs out by id, and an older noobify reads the new list. Taking the
    /// song back takes back both its entries.
    #[test]
    fn a_song_turned_down_is_left_out_under_any_id() {
        use super::{passed_over, song_passes, unpassed};
        let song = |uri: &str, name: &str| Track { uri: uri.into(), name: name.into(), artists: "Ni Test Band".into(), ..Default::default() };
        let gone = song("spotify:track:NiTestGone0000000000001", "Ni Test Song (Remastered)");
        let list = song_passes(&gone);
        assert_eq!(list.len(), 2);
        for other in [song("deezer:9900002", "Ni Test Song"), Track { artists: "Ni Test Channel".into(), ..song("youtube:NiTestVid01", "Ni Test Band - Ni Test Song (Official Video)") }] {
            assert!(passed_over(&list, &other), "{}", other.uri);
        }
        assert!(!passed_over(&list, &song("deezer:9900003", "Ni Other Song")));
        // A list from before: the song by id alone, still left out by it.
        let old: Vec<(u8, String, String)> = serde_json::from_str(r#"[[0,"spotify:track:NiTestGone0000000000001","Ni Test Band - Ni Test Song"]]"#).unwrap();
        assert!(passed_over(&old, &gone));
        assert!(!passed_over(&old, &song("deezer:9900002", "Ni Test Song")));
        // The new list is still a list of three, as an older noobify reads it.
        let json = serde_json::to_string(&list).unwrap();
        assert_eq!(serde_json::from_str::<Vec<(u8, String, String)>>(&json).unwrap(), list);
        // Taken back from Settings (by the song's key): both go; anything else stays.
        let mut all = list.clone();
        all.push((1, "someoneelse".into(), "Someone Else".into()));
        assert_eq!(unpassed(all, Some(gone.uri.as_str())), [(1, "someoneelse".to_owned(), "Someone Else".to_owned())]);
        // A song with no artist or no title is known by its id alone.
        assert_eq!(song_passes(&Track { uri: "youtube:NiTestNoName".into(), ..Default::default() }).len(), 1);
    }

    /// Home's song cards (a YouTube video's, a record's) are turned down and left out by
    /// the song's artist and title too, the same key as a row of songs: a song turned
    /// down from a card is left out of rows under another id, and one turned down from a
    /// row is left off cards. A card without an artist or title is known by its id alone.
    #[test]
    fn a_song_card_is_turned_down_and_left_out_by_name() {
        use super::{card_passes, card_turned_down, passed_over, song_passes};
        let video = Track { uri: "youtube:CardTest001".into(), name: "Card Test Band - Card Test Song (Official Video)".into(), artists: "Card Test Channel".into(), ..Default::default() };
        let record = Track { uri: "deezer:9900011".into(), name: "Card Test Song".into(), artists: "Card Test Band".into(), ..Default::default() };
        let (video_card, record_card) = (crate::youtube::video_card(&video), crate::catalog::song_card(&record));
        // From a card: the card goes by its id, and the song as a row under another id.
        let list = card_passes(&video_card);
        assert_eq!(list.len(), 2);
        assert!(card_turned_down(&list, &video_card, false, true));
        assert!(passed_over(&list, &record));
        assert!(card_turned_down(&list, &record_card, false, true));
        // From a row: the song's card under another id goes too.
        let list = song_passes(&record);
        assert!(card_turned_down(&list, &video_card, false, true));
        // Not a song's card (a list's): matched by id and artist alone, as before.
        assert!(!card_turned_down(&list, &video_card, false, false));
        // Another song's card stays; a card with no artist adds no entry by name.
        let other = crate::youtube::video_card(&Track { uri: "youtube:CardTest002".into(), name: "Card Test Band - Another Song".into(), artists: "Card Test Channel".into(), ..Default::default() });
        assert!(!card_turned_down(&list, &other, false, true));
        let unnamed = Card { id: "deezer:9900012".into(), name: "Card Test Song".into(), ..Default::default() };
        assert_eq!(card_passes(&unnamed).len(), 1);
        assert!(!card_turned_down(&card_passes(&unnamed), &record_card, false, true));
    }

    /// Skipping a song the listener liked or saved (including a cross-platform copy with
    /// the same normalized song_key) never counts against it, however often. Not liked,
    /// skipping softens its affinity and cools it down (never hard-banning via `unwanted`).
    #[test]
    fn a_liked_song_is_never_held_back_for_skips() {
        use super::{heard_out, skip_times, song_key, unwanted};
        let run = super::counts::new_run();
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let _ = std::fs::create_dir_all(crate::config::dir());
            let t = Track { uri: "spotify:track:SkipLikedTest000000001".into(), name: "Skip Liked Test Song".into(), artists: "Skip Liked Test Band".into(), ..Default::default() };
            let deezer_copy = Track { uri: "deezer:990001122".into(), name: "Skip Liked Test Song".into(), artists: "Skip Liked Test Band".into(), ..Default::default() };
            crate::youtube::set_saved(&t, true);
            for _ in 0..3 {
                heard_out(&t, true);
                heard_out(&deezer_copy, true);
            }
            let liked = (skip_times(&t), unwanted(&t), crate::taste::read(|m| m.track_score(&t, crate::now_secs())));
            crate::youtube::set_saved(&t, false);
            assert_eq!(liked, (0, false, 0.0), "a liked song was held against for skips");
            for _ in 0..3 {
                heard_out(&t, true);
            }
            assert_eq!(skip_times(&t), 3);
            // Skips softly cool down & demote rather than hard-banning (`unwanted` is Not Interested only).
            assert!(!unwanted(&t));
            assert!(crate::taste::multiplier(&t, crate::now_secs()) < 0.1);
            crate::taste::forgive(crate::taste::CooledKind::Track, &song_key(&t));
        });
    }

    /// A crate the listener saved is never demoted for its songs being skipped; one not
    /// saved is.
    #[test]
    fn a_saved_crate_is_never_dropped_for_skips() {
        use super::{like_crate, skipped_crate};
        let _held = crates_held();
        let run = super::counts::new_run();
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let _ = std::fs::create_dir_all(crate::config::dir());
            let name = "Test Crate Skipped 4d2b";
            let now = crate::now_secs();
            crate::taste::edit(|m| {
                m.tags.insert(format!("crate:{name}"), crate::taste::Affinity { score: -0.60, updated_at: now, skips: 4, ..Default::default() });
            });
            assert!(skipped_crate(name));
            like_crate(name, true);
            let saved = skipped_crate(name);
            like_crate(name, false);
            crate::taste::edit(|m| {
                m.tags.remove(&format!("crate:{name}"));
            });
            assert!(!saved, "a saved crate was dropped for skips");

            // Soft demotion: a real crate below -0.45 moves to the back of `rest` in
            // `piles_with` rather than being hard-erased.
            let target = CRATES[0].name;
            crate::taste::edit(|m| {
                m.tags.insert(format!("crate:{target}"), crate::taste::Affinity { score: -0.60, updated_at: now, skips: 4, ..Default::default() });
            });
            let (lane, door, rest) = super::piles();
            assert!(!lane.iter().any(|c| c.name == target) && !door.iter().any(|c| c.name == target));
            assert_eq!(rest.last().map(|c| c.name), Some(target), "demoted crate moves to back of rest");
            crate::taste::edit(|m| {
                m.tags.remove(&format!("crate:{target}"));
            });
        });
    }

    /// The listener's own artists and Home's seeds, from this PC's real data (read only).
    #[test]
    #[ignore]
    fn heard_live() {
        for (a, say) in super::heard_artists(16) {
            println!("artist {say:.2} {a}");
        }
        for t in super::seeds(12, &[]) {
            println!("seed {} | {}", t.name, t.artists);
        }
    }

    /// What the Dig brings up for one filter, live: `NOOB_DIG=16 cargo test dig_live -- --ignored`
    /// (the number is `Filter::sounds`; mode is For You).
    #[test]
    #[ignore]
    fn dig_live() {
        let sounds = std::env::var("NOOB_DIG").ok().and_then(|s| s.parse().ok()).unwrap_or(16);
        let filter = super::Filter { mode: 1, sounds, ..Default::default() };
        super::from_crates(&filter, &[], &|| true, &mut |songs| {
            for t in songs {
                println!("{} | {} | {}", t.album, t.artists, t.name);
            }
        });
    }

    /// Real YouTube mixes, showing what is left out: `NOOB_SEEDS=id,id cargo test mix_live -- --ignored`.
    #[test]
    #[ignore]
    fn mix_live() {
        for id in std::env::var("NOOB_SEEDS").unwrap().split(',') {
            let all = crate::youtube::mix(id);
            let seed = all.iter().find(|t| t.uri.ends_with(id)).cloned().unwrap_or_else(|| super::Track { uri: format!("youtube:{id}"), ..Default::default() });
            println!("== {} | {} ({} in mix)", seed.name, seed.artists, all.len());
            for t in &all {
                println!("{} {} | {}", if super::strays(&seed, t, false) { "OUT" } else { " in" }, t.name, t.artists);
            }
        }
    }

    #[test]
    fn the_dig_leaves_out_beats_edits_and_parodies() {
        for junk in [
            "Skepta x Chip Type Beat - \"Roman\"",
            "[FREE] UK Grime Instrumental 'Raging Flow' (Prod. Lean6am)",
            "lahdeedah (Jersey Club) - Slowed",
            "CUPHEAD RAP but it's Jersey Club.",
            "1990s Vs 2020s RAP BATTLE Freestyle",
            "Deja Vu 92.3 Footage | Tinchy Stryder",
            "SKEPTA VS DEVILMAN | WIZE EDIT",
            "Song Name (TikTok Edit)",
            "Anime CapCut Edit - Song",
            "Song Name AMV Edit",
            "WhatsApp Status Edit Song",
            "Song Name Slowed Edit",
            "Best TikTok Edits 2025",
            "Anime AMV Edits Compilation",
        ] {
            assert!(super::dig_junk(&junk.to_lowercase()), "{junk}");
        }
        for fine in [
            "J Nazier - In My Soul [Official Video]",
            "Slew Dem - Risky Roadz 2 Freestyles",
            "C-Bo - \"Deadly Game\" (feat. X-Raided)",
            "Tyson Tyler - Universal Language (Official Video)",
            "Young Cellski - Livin In The Bay 1994",
            "Fred again.. - Rumble (Club Edit)",
            "Disclosure - Latch (VIP Edit)",
            "Rihanna - Work (Sammy Virji Edit)",
        ] {
            assert!(!super::dig_junk(&fine.to_lowercase()), "{fine}");
        }
    }

    #[test]
    fn is_record_dispatch_routes_deezer_and_discogs_to_catalogue_discovery() {
        let track = |uri: &str| Track { uri: uri.into(), name: "Track".into(), artists: "Artist".into(), ..Default::default() };
        assert_eq!(super::similar_kind("youtube:abcdefghijk"), super::SimilarKind::Video);
        assert_eq!(super::similar_kind("soundcloud:123456"), super::SimilarKind::Sound);
        assert_eq!(super::similar_kind("spotify:track:abc123"), super::SimilarKind::Spotify);
        assert_eq!(super::similar_kind("deezer:12345"), super::SimilarKind::Record);
        assert_eq!(super::similar_kind("discogs:99999"), super::SimilarKind::Record);
        assert_eq!(super::similar_kind("local:abc"), super::SimilarKind::Record);

        // Deezer & Discogs records must hit record discovery (NOT dig::similar -> empty).
        for uri in ["deezer:12345", "discogs:99999"] {
            let got = super::similar_for_with(
                &track(uri),
                |_| panic!("record must not hit video/sound dig::similar"),
                |_| panic!("record must not hit spotify radio"),
                |_| vec![track("deezer:found1"), track("deezer:found2")],
            );
            assert_eq!(got.len(), 2, "{uri}");
        }
        // Spotify falls back to record discovery if Spotify radio returns empty.
        let got = super::similar_for_with(&track("spotify:track:abc"), |_| vec![], |_| vec![], |_| vec![track("deezer:fallback1")]);
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn universal_modifier_filter_blocks_across_all_sources_unless_seed_has_it() {
        let t = |uri: &str, name: &str| Track { uri: uri.into(), name: name.into(), artists: "SZA".into(), ..Default::default() };
        let normal_seed = t("spotify:track:seed1", "Snooze");
        let bad = [
            t("spotify:track:m1", "Snooze (Slowed + Reverb)"),
            t("deezer:m2", "Kill Bill (Sped Up)"),
            t("youtube:m3abcdefgh1", "Good Days [Nightcore]"),
            t("soundcloud:m4", "Saturn (8D Audio)"),
            t("spotify:track:m5", "Shirt (Pitched Up)"),
            t("deezer:m6", "Blind (Reverb Version)"),
            t("deezer:m7", "Open Arms (Slowed+Reverb)"),
        ];
        for cand in &bad {
            assert!(super::strays_modifier(&normal_seed, cand), "should reject {} ({})", cand.name, cand.uri);
        }
        // Normal candidates across all sources pass.
        for ok in [
            t("spotify:track:ok1", "Kill Bill"),
            t("deezer:ok2", "Good Days (Remix)"),
            t("youtube:ok3abcdefg1", "Saturn (Live)"),
            t("soundcloud:ok4", "Shirt (Club Edit)"),
        ] {
            assert!(!super::strays_modifier(&normal_seed, &ok), "should allow {}", ok.name);
        }
        // When the seed itself carries the modifier, matching candidates are allowed,
        // while OTHER modifiers are still rejected.
        let slowed_seed = t("spotify:track:seed_slow", "Snooze (Slowed + Reverb)");
        assert!(!super::strays_modifier(&slowed_seed, &t("deezer:s1", "Kill Bill (Slowed + Reverb)")));
        assert!(!super::strays_modifier(&slowed_seed, &t("soundcloud:s2", "Good Days (Slowed)")));
        assert!(super::strays_modifier(&slowed_seed, &t("deezer:s3", "Kill Bill (Sped Up)")));
        assert!(super::strays_modifier(&slowed_seed, &t("youtube:s4abcdefg12", "Good Days (Nightcore)")));
    }

    #[test]
    fn offline_autoplay_picks_the_artists_own_songs_here_first() {
        let t = |uri: &str, name: &str, by: &str| super::Track { uri: uri.into(), name: name.into(), artists: by.into(), ..Default::default() };
        let seed = t("local:1", "Snooze", "SZA");
        let here = vec![
            t("local:2", "Thinkin Bout You", "Frank Ocean"),
            t("local:1", "Snooze", "SZA"),
            t("youtube:a", "Kill Bill", "SZA"),
            t("youtube:b", "Kill Bill", "SZA"),
            t("youtube:c", "Skipped", "Someone"),
            t("local:3", "Good Days", "SZA"),
        ];
        let picks = super::this_pc_picks(&seed, here, 0, &|t| t.name == "Skipped");
        let names: Vec<&str> = picks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Kill Bill", "Good Days", "Thinkin Bout You"]);
        // Another turn, another order within each part; the artist's own still first.
        let again = super::this_pc_picks(&seed, picks.clone(), 1, &|_| false);
        assert_eq!(again.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Good Days", "Kill Bill", "Thinkin Bout You"]);
    }

    #[test]
    fn mashups_and_regional_uploads_stay_out_of_a_songs_mix() {
        let t = |name: &str, by: &str| super::Track { name: name.into(), artists: by.into(), ..Default::default() };
        let seed = t("SZA - Snooze (Official Video)", "SZA");
        for off in [
            t("SZA x Arijit Singh Mashup 2025 | Nonstop Love Mashup", "DJ Something"),
            t("Snooze but it's an AI cover", "Covers"),
            t("Snooze (sped up)", "speedy"),
            t("Tum Hi Ho Lofi Hindi Song", "Lofi Beats"),
            t("Kesariya | Bollywood Romantic", "T-Series"),
            t("तेरे बिना", "Music"),
        ] {
            assert!(super::strays(&seed, &off, false), "{}", off.name);
        }
        for fine in [t("Frank Ocean - Thinkin Bout You", "Frank Ocean"), t("Kill Bill (Remix)", "SZA"), t("Desire", "Years & Years")] {
            assert!(!super::strays(&seed, &fine, false), "{}", fine.name);
        }
        // Regional uploads go by each listener's own listening: three listened through, or
        // one saved; not one that slipped in, however often it was started.
        let song = |name: &str| t(name, "Saregama Music");
        assert!(!super::wants_regional(&[], &[("a", "Tum Hi Ho | Hindi", "x"), ("a", "Tum Hi Ho | Hindi", "x"), ("a", "Tum Hi Ho | Hindi", "x")]));
        assert!(super::wants_regional(&[], &[("a", "Tum Hi Ho", "T-Series"), ("b", "Kesariya", "T-Series"), ("c", "Raataan Lambiyan", "T-Series")]));
        assert!(super::wants_regional(&[song("Chaiyya Chaiyya")], &[]));
        assert!(!super::wants_regional(&[song("Chaiyya Chaiyya")][..0], &[("a", "Runaway", "Kanye West")]));
        // After a mashup, more of them are what was asked for.
        assert!(!super::strays(&t("Best Mashup 2025", "DJ"), &t("Love Mashup", "DJ"), false));
        // After a Hindi song that slipped in, still no more of them; unless the listener
        // saved some themselves.
        let hindi = t("Kya Khoob Lagti Ho Lyrical | Old Hindi Songs", "Best of Mukesh");
        assert!(super::strays(&hindi, &t("Andhera Andhera | Asha Bhosle | Bollywood", "Swapan Das"), false));
        assert!(!super::strays(&hindi, &t("Andhera Andhera | Asha Bhosle | Bollywood", "Swapan Das"), true));
    }

    use super::*;

    /// A crate is from the decades it says outright (`Crate::eras`): every one it spans
    /// ("1960s–70s" is of both), and one whose place names no time is dated all the same.
    /// Where a place does name a year, the crate is of that year's decade. A scene of
    /// today is of right now and nothing else; an old crate never is.
    #[test]
    fn a_crate_is_from_the_time_its_place_names() {
        let of = |name: &str| by_name(name).unwrap().eras;
        assert_eq!(of("Highlife"), E60 | E70);
        assert_eq!(of("Afrobeat"), E70);
        assert_eq!(of("Boogie & modern soul"), E80);
        assert_eq!(of("Jazz rap & abstract"), E90 | E00);
        assert_eq!(of("Alt R&B"), NOW);
        assert_eq!(of("Fado"), E60 | E70);
        assert_eq!([E60, E70, E80, E90, E00, E10, NOW].map(|e| e.trailing_zeros() as usize), [0, 1, 2, 3, 4, 5, 6], "a bit for each of ERAS, in its order");
        for cr in CRATES {
            assert!(cr.eras != 0 && (cr.eras as u32) < 1 << ERAS.len(), "{} is from no time", cr.name);
            assert_eq!(cr.now, cr.eras == NOW, "{}", cr.name);
            assert!(cr.now || cr.eras & NOW == 0, "{} is an old crate of right now", cr.name);
            let digits: Vec<char> = cr.place.chars().collect();
            let year = digits.windows(4).find(|w| w.iter().all(char::is_ascii_digit)).and_then(|w| w.iter().collect::<String>().parse::<u32>().ok());
            if let (Some(year), false) = (year, cr.now) {
                let bit = match year {
                    ..1970 => E60,
                    1970..1980 => E70,
                    1980..1990 => E80,
                    1990..2000 => E90,
                    2000..2010 => E00,
                    _ => E10,
                };
                assert!(cr.eras & bit != 0, "{} ({}) is not of {year}", cr.name, cr.place);
            }
        }
    }

    #[test]
    fn nothing_chosen_takes_every_crate() {
        assert_eq!(Filter::default().crates().len(), CRATES.len());
        let jazz = Filter { sounds: 1 << 1, ..Default::default() };
        assert!(!jazz.crates().is_empty() && jazz.crates().iter().all(|c| c.family == 1));
        let now = Filter { mode: 2, ..Default::default() };
        assert!(now.crates().iter().all(|c| c.now));
    }

    /// Every time chip finds crates enough to dig through (five at least), and exactly
    /// those of its decade. No crate is left under no chip: the forty whose place names
    /// no time ("Portugal") were under none, so a Dig kept to any time never reached
    /// them (before that, all of them were counted among the 1970s').
    /// The 2010s have scenes of their own, with a beginning and mostly an end, apart
    /// from what is being made right now.
    #[test]
    fn every_time_has_its_crates() {
        let chip = |e: usize| Filter { mode: 0, eras: 1 << e, ..Default::default() }.crates();
        for e in 0..ERAS.len() {
            let found = chip(e);
            assert!(found.len() >= 5, "{} finds {} crates", ERAS[e], found.len());
            assert!(found.iter().all(|c| c.eras & (1 << e) != 0));
            assert_eq!(found.len(), CRATES.iter().filter(|c| c.eras & (1 << e) != 0).count());
        }
        for cr in CRATES {
            assert!((0..ERAS.len()).any(|e| chip(e).iter().any(|c| c.name == cr.name)), "{} is under no time", cr.name);
        }
        let fado = by_name("Fado").unwrap();
        let under = |e: usize| chip(e).iter().any(|c| c.name == fado.name);
        assert!(under(0) && under(1) && !under(3) && !under(6));
        let tens = chip(5);
        assert!((10..=20).contains(&tens.iter().filter(|c| c.eras == E10).count()), "{:?}", tens.iter().map(|c| c.name).collect::<Vec<_>>());
        assert!(tens.iter().all(|c| !c.now) && chip(6).iter().all(|c| c.now));
        assert_eq!(Filter { mode: 0, ..Default::default() }.crates().len(), CRATES.len());
        // Two times chosen: the crates of either.
        let both = Filter { mode: 0, eras: E60 | E10, ..Default::default() }.crates();
        assert_eq!(both.len(), CRATES.iter().filter(|c| c.eras & (E60 | E10) != 0).count());
        // (The day's order goes through the crates 37 apart: it reaches every one only
        // while their number is no multiple of 37.)
        assert!(CRATES.len() % 37 != 0, "{}", CRATES.len());
    }

    /// Working out where the listener's artists are from is one asking at a time, and the
    /// turn is given back when it ends: one that concluded nothing (too few answers)
    /// left it taken, and nothing was asked again until noobify was started again. And
    /// offline nothing is asked: what is known stands.
    #[test]
    fn places_gives_its_turn_back_and_asks_nothing_offline() {
        static ASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let first = Turn::take(&ASKING).expect("free at first");
        assert!(Turn::take(&ASKING).is_none(), "one at a time");
        drop(first);
        let again = Turn::take(&ASKING).expect("given back when the asking ends");
        // (Given back by a panic too.)
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _turn = again;
            panic!("asking failed");
        }));
        assert!(Turn::take(&ASKING).is_some());

        assert!(asks_places(None, 100, true) && asks_places(Some(99), 100, true));
        assert!(!asks_places(Some(100), 100, true));
        assert!(!asks_places(None, 100, false) && !asks_places(Some(99), 100, false));
    }

    /// What the taste learns of each artist heard (their families of sound, as the
    /// words filed under them name them) is kept in artist-kinds.json, where turning
    /// them down looks for it: it was worked out and thrown away, so only a song playing
    /// ever filled that file. One nothing is filed under teaches nothing, and one known
    /// already stays as it was.
    #[test]
    fn what_the_taste_learns_of_an_artist_is_remembered() {
        let (quartet, nobody) = ("Kinds Test Quartet 835".to_owned(), "Kinds Test Nobody 835".to_owned());
        let learned = |artist: &String, filed: &str| Some((crate::lyrics::norm(artist), kinds_filed(filed)?));
        note_kinds([learned(&quartet, "jazz essentials | bebop and swing"), learned(&nobody, "")].into_iter().flatten().collect());
        let kinds = artist_families_known(&quartet).expect("remembered");
        assert_eq!(kinds, [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(artist_families_known(&nobody), None);
        assert_eq!(read_kinds().get(&crate::lyrics::norm(&quartet)), Some(&kinds), "kept on disk");
        note_kinds(learned(&quartet, "hip hop | rap").into_iter().collect());
        assert_eq!(artist_families_known(&quartet), Some(kinds));
        // (Read as `artist_families` reads them.)
        assert_eq!(kinds_filed("soul classics | funk | jazz"), Some([2.0 / 3.0, 1.0 / 3.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        assert_eq!(kinds_filed("best of 1999"), Some([0.0; 7]));
        assert_eq!(kinds_filed(""), None);
    }

    /// Years of an imported Spotify export fill in the taste Dig and the radios go by
    /// when there are few listens lately (600 lines, mostly skips), with half the say
    /// of the artists heard lately; with 600 listens lately, lately is taste enough.
    #[test]
    fn an_imported_history_fills_in_the_taste_when_listens_lately_are_few() {
        let run = super::counts::new_run();
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let log = |lately_all_listens: bool| {
                let mut log = String::new();
                let mut add = |at: u64, ms: u32, artist: &str, n: u64, from: &str| {
                    let p = crate::stats::Play { at, ms, uri: format!("spotify:track:{}{n}", artist.replace(' ', "")), name: format!("{artist} song {n}"), artist: artist.into(), dur: if from.is_empty() { 200_000 } else { 0 }, from: from.into(), ..Default::default() };
                    log.push_str(&serde_json::to_string(&p).unwrap());
                    log.push('\n');
                };
                // Sade, years ago, from Spotify's export.
                for n in 0..40 {
                    add(1_400_000_000 + n * 600, 240_000, "Sade", n, "spotify-export");
                }
                for n in 0..600u64 {
                    let artist = ["Burna Boy", "Tems", "Rema"][(n / 20 % 3) as usize];
                    let (artist, ms) = if lately_all_listens || n % 20 == 0 { (artist, 200_000) } else { ("Skipper", 10_000) };
                    add(1_700_000_000 + n * 300, ms, artist, n, "");
                }
                std::fs::create_dir_all(crate::config::dir()).unwrap();
                std::fs::write(crate::stats::file_for_tests(), log).unwrap();
            };
            log(false);
            let heard = heard_artists(16);
            let mut names: Vec<&str> = heard.iter().map(|(a, _)| a.as_str()).collect();
            assert_eq!(names.pop(), Some("Sade"), "{heard:?}");
            names.sort_unstable();
            assert_eq!(names, ["Burna Boy", "Rema", "Tems"]);
            assert!((heard[3].1 - 0.4).abs() < 1e-4, "taste_seed weighted at 0.4x: {:?}", heard[3]);
            log(true);
            let heard = heard_artists(16);
            assert!(!heard.iter().any(|(a, _)| a == "Sade"), "{heard:?}");
            let _ = std::fs::remove_file(crate::stats::file_for_tests());
        });
    }
}

/// What Home, the crates and the Dig ask of YouTube, counted where every request starts
/// (`limits::Limiter::gate`, before anything can turn it away), with YouTube answered
/// from fixtures. Counts the web service's lookups and yt-dlp's, not the player checks
/// of the music filter (their own allowance, counted apart) nor pictures from
/// `i.ytimg.com`, which never come to a gate: this is not all of the traffic.
#[cfg(test)]
pub(crate) mod counts {
    use super::*;
    use serde_json::{Value, json};

    fn hash(s: &str) -> u64 {
        crate::hash::fnv1a64(s.bytes())
    }

    /// An 11-character video id for the `n`th answer to `what`.
    fn video(what: &str, n: usize) -> String {
        format!("{:011x}", hash(&format!("{what}#{n}")))[..11].to_owned()
    }

    fn rows(cells: &[&str]) -> Value {
        json!({ "metadataRows": cells.iter().map(|c| json!({ "metadataParts": [{ "text": { "content": c } }] })).collect::<Vec<_>>() })
    }

    /// YouTube, as the fixtures have it. A playlist search: 14 lists, every other one
    /// with a cover of its own (no video's picture), so the music filter browses it for
    /// its first video. A video search: 20 songs by 20 artists. A playlist: 30 songs.
    /// The player: a video whose id ends in d, e or f is not music, the rest are.
    pub(crate) fn fixture(url: &str, body: Option<&Value>) -> Option<Value> {
        let body = body?;
        if url.starts_with(crate::youtube::CHECKS_URL) {
            let id = body["videoId"].as_str()?;
            let music = !id.ends_with(['d', 'e', 'f']);
            return Some(json!({ "videoDetails": {}, "microformat": { "microformatDataRenderer": { "category": if music { "Music" } else { "Gaming" } } } }));
        }
        if url.contains("/search") {
            let q = body["query"].as_str()?;
            let params = body["params"].as_str().unwrap_or_default();
            if params == "EgIQAw%3D%3D" {
                // (One topic in five: no list with a video's picture, so no crate cover.)
                let bare = hash(q) % 5 == 0;
                let lists: Vec<Value> = (0..14)
                    .map(|i| {
                        let art = if i % 2 == 0 && !bare { format!("https://i.ytimg.com/vi/{}/hqdefault.jpg?sqp=x", video(q, i)) } else { format!("https://yt3.ggpht.com/own-cover-{i}") };
                        json!({ "lockupViewModel": {
                            "contentId": format!("PL{:016x}", hash(&format!("{q}#{i}"))),
                            "metadata": { "lockupMetadataViewModel": { "title": { "content": format!("{q} list {i}") }, "metadata": { "contentMetadataViewModel": rows(&[&format!("Curator {i}")]) } } },
                            "contentImage": { "collectionThumbnailViewModel": { "primaryThumbnail": { "thumbnailViewModel": { "image": { "sources": [{ "url": art }] } } } } }
                        } })
                    })
                    .collect();
                return Some(json!({ "contents": lists }));
            }
            let what = format!("{q}|{params}");
            let videos: Vec<Value> = (0..20)
                .map(|i| {
                    json!({ "videoRenderer": {
                        "videoId": video(&what, i),
                        "title": { "simpleText": format!("{q} song {i}") },
                        "ownerText": { "runs": [{ "text": format!("Artist {} {i}", hash(&what) % 1000) }] },
                        "lengthText": { "simpleText": "3:30" },
                        "viewCountText": { "simpleText": format!("{} views", 1_000 + i * 7_919) }
                    } })
                })
                .collect();
            return Some(json!({ "contents": videos }));
        }
        if url.contains("/browse") {
            let list = body["browseId"].as_str()?;
            let songs: Vec<Value> = (0..30)
                .map(|i| {
                    json!({ "lockupViewModel": {
                        "contentId": video(list, i),
                        "metadata": { "lockupMetadataViewModel": { "title": { "content": format!("{list} song {i}") }, "metadata": { "contentMetadataViewModel": rows(&[&format!("Band {} {i}", hash(list) % 1000), &format!("{}K views", 2 + i)]) } } },
                        "contentImage": { "overlay": { "thumbnailBadgeViewModel": { "text": "4:05" } } }
                    } })
                })
                .collect();
            return Some(json!({ "contents": songs }));
        }
        None
    }

    /// A run of its own (see `limits::Tag::run`): nothing it keeps is seen by another.
    pub(crate) fn new_run() -> u64 {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        (nanos & 0xffff_ffff_0000) | NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    /// Runs `f` as `run`, in `area`, answered by the fixtures; YouTube's lookups it
    /// wanted, by label (player checks left out), and what it gave.
    pub(crate) fn counted<R>(run: u64, area: &'static str, f: impl FnOnce() -> R) -> (Vec<(String, usize)>, R) {
        let tag = crate::limits::Tag { run, ..Default::default() };
        crate::limits::with_tag(tag, || {
            let before = crate::limits::wanted("YouTube");
            let got = crate::limits::area(area, f);
            let after = crate::limits::wanted("YouTube");
            let counts = after
                .into_iter()
                .filter(|(l, _)| !l.ends_with("(check)"))
                .map(|(l, n)| {
                    let was = before.iter().find(|(b, _)| *b == l).map_or(0, |(_, n)| *n);
                    (l, n - was)
                })
                .filter(|(_, n)| *n > 0)
                .collect();
            (counts, got)
        })
    }

    pub(crate) fn total(counts: &[(String, usize)]) -> usize {
        counts.iter().map(|(_, n)| n).sum()
    }

    /// The shared gates as these counts need them, for the length of `f`: YouTube open
    /// and answered by the fixtures, SoundCloud shut (nothing may leave the test), and
    /// the hour's player checks all there.
    pub(crate) fn with_fixtures<R>(f: impl FnOnce() -> R) -> R {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE);
        crate::limits::tests::hold(&crate::limits::SOUNDCLOUD);
        *crate::youtube::ANSWERS.lock().unwrap() = Some(fixture);
        let got = crate::youtube::with_fresh_checks(f);
        *crate::youtube::ANSWERS.lock().unwrap() = None;
        crate::limits::tests::open(&crate::limits::SOUNDCLOUD);
        got
    }

    /// What Home asks of YouTube as it opens on a profile with nothing played: the
    /// crates' and scenes' covers, what is popular around the kinds of music a new
    /// listener is given, the shelves from the artists played (none), and its rows of
    /// songs from a crate and a scene when they are within a screen of the view
    /// (`rows`: how many of the two are).
    fn home_opens_with(rows: usize) {
        crate::pool::scope(|s| {
            s.spawn(|| (home_cards(false), home_cards(true)));
            s.spawn(|| crate::limits::labelled("trending", || crate::youtube::trending(&[], &terms_of([0.0; 7]), &[])));
            s.spawn(|| crate::youtube::home_shelves(&[]));
            for now in [true, false].into_iter().take(rows) {
                s.spawn(move || home_row(now));
            }
        });
    }

    /// Home opened on a fresh profile in a window where both rows of songs are near
    /// the top: everything of Home's is asked for.
    fn home_opens() {
        home_opens_with(2)
    }

    /// Home opened by somebody who never played anything, both its rows of songs in
    /// view: a handful of requests of YouTube, music checks counted too (it was 52
    /// within seconds of "Continue without Spotify": 39 checks and 13 lookups), and
    /// still the shelves to start from.
    #[test]
    fn a_newcomers_home_asks_youtube_a_handful_of_things() {
        with_fixtures(|| {
            assert!(newcomer(), "something was played in the tests' profile");
            // (What is popular as YouTube has it: official uploads with plays enough, which
            // the fixture's aren't, so that there is something of it to check.)
            *crate::youtube::ANSWERS.lock().unwrap() = Some(|url, body| {
                let mut found = fixture(url, body)?;
                if url.contains("/search") && body?["query"].as_str()?.starts_with("new ") {
                    for v in found["contents"].as_array_mut()? {
                        let title = v["videoRenderer"]["title"]["simpleText"].as_str()?.to_owned();
                        v["videoRenderer"]["title"]["simpleText"] = json!(format!("{title} (Official Audio)"));
                        v["videoRenderer"]["viewCountText"]["simpleText"] = json!("900,000 views");
                    }
                }
                Some(found)
            });
            let run = |f: &(dyn Fn() + Sync)| {
                let tag = crate::limits::Tag { run: new_run(), ..Default::default() };
                crate::limits::with_tag(tag, || crate::limits::area("home", f));
                crate::limits::with_tag(tag, || crate::limits::wanted("YouTube"))
            };
            let unchecked = |asked: &[(String, usize)]| !asked.is_empty() && asked.iter().all(|(l, _)| !l.ends_with("(check)"));
            // (What `Nav::Home` and its rows of songs call, as they call it.)
            let (rows, popular) = (std::sync::Mutex::new(Vec::new()), std::sync::Mutex::new(0));
            let asked = run(&|| {
                crate::pool::scope(|s| {
                    s.spawn(|| (home_cards(false), home_cards(true)));
                    s.spawn(|| home_shelves(&[]));
                    s.spawn(|| *popular.lock().unwrap() = trending().songs.len());
                    for now in [true, false] {
                        let rows = &rows;
                        s.spawn(move || {
                            let row = home_row(now);
                            rows.lock().unwrap().push(row);
                        });
                    }
                })
            });
            assert!(total(&asked) <= NEWCOMERS_ASKS, "{asked:?}");
            assert!(unchecked(&asked), "{asked:?}");
            let rows = rows.into_inner().unwrap();
            assert!(rows.len() == 2 && rows.iter().all(|r| r.as_ref().is_some_and(|(_, songs)| songs.len() >= 5)), "a row of songs left out");
            assert!(popular.into_inner().unwrap() >= 5, "nothing popular to check");
            // With Spotify connected, its songs seed the shelves: no check for those either.
            let seeds = [Track { uri: "spotify:track:newcomer1".into(), name: "Glass".into(), artists: "Nova Kade".into(), duration_ms: 200_000, ..Default::default() }];
            let asked = run(&|| drop(home_shelves(&seeds)));
            assert!(unchecked(&asked), "{asked:?}");
        });
    }

    /// What Home's row of songs from `cr` can ask of the fixtures' YouTube at most: its
    /// two searches, and its playlists browsed. The music filter browses each list with
    /// a cover of its own for its first video: 7 of a topic's 14, or all 14 of a topic
    /// with no video's picture (one in five, see `fixture`); and the two lists chosen
    /// for their songs are browsed if they weren't yet (all were, of such a topic).
    /// And the search for its playlists, which is the row's own now: it was the search
    /// for the crate's cover, counted with Home's sixteen of those (`HOME_ASKS_FIRST`),
    /// which are gone. (So Home's ceiling went from 19 and two rows to 3 and two rows,
    /// each row one more.)
    fn row_asks_at_most(cr: &Crate) -> usize {
        1 + 2 + if hash(cr.query) % 5 == 0 { 14 } else { 7 + 2 }
    }

    /// What Home asks at most before its rows of songs: 3 searches for what is popular.
    /// (And a cover for each of its 8 crates and 8 scenes, before a crate's card was
    /// its sleeve or its songs' covers: 19.)
    const HOME_ASKS_FIRST: usize = 3;

    /// What the rows of songs of run `run`'s Home can ask at most, the scene's then the
    /// crate's: which scene and crate lead Home changes with the day (and the taste),
    /// and one in five of the fixtures' topics costs the music filter twice the browses,
    /// so a ceiling is worked out from the two that lead, not one number for every day.
    /// (Chosen without asking anything: the taste last worked out stands.)
    fn rows_ask_at_most(run: u64) -> [usize; 2] {
        counted(run, "home", || [true, false].map(|now| home_crates(now).first().map_or(0, |cr| row_asks_at_most(cr)))).1
    }

    /// The counts, each a run as the listener would see it, YouTube answered by the
    /// fixtures. Before beta.13 (as counted here at its start): a fresh start asked
    /// 67 for Home and about 60 more for the Dig made ahead (127); a start again within
    /// the day 40 for Home (and the Dig again); an hour of listening (15 songs, Home made
    /// again for each) about 600; the Crates page every cover it hadn't, 155, and as
    /// many again on every visit for those YouTube had no picture for.
    /// Now: playlist searches and browses are kept a day, one crate and one scene are
    /// looked into rather than two of each, the Dig is made ahead only when the pointer
    /// rests on the way to it, Home's rows of songs load when scrolled near, and a
    /// crate found without a cover is asked again only after a week.
    #[test]
    fn what_home_the_crates_and_the_dig_ask_of_youtube() {
        with_fixtures(|| {
            let run = new_run();
            let (fresh, _) = counted(run, "home", home_opens);
            let (again, _) = counted(run, "home", home_opens);
            let below = new_run();
            let (unscrolled, _) = counted(below, "home", || home_opens_with(1));
            let (scrolled, _) = counted(below, "home", || home_opens_with(2));
            let (dig, _) = counted(new_run(), "dig.ahead", || from_crates(&Filter::default(), &[], &|| true, &mut |_| {}));
            // An hour of songs, Home not showing, its rows made again for every song if
            // they were allowed to (they are not, see the test after).
            let (hour, _) = counted(run, "home", || (0..15).for_each(|_| home_opens()));
            let screen = new_run();
            let (crates, _) = counted(screen, "crates", || covered(CRATES.iter().take(24).collect()));
            let (crates_again, _) = counted(screen, "crates", || covered(CRATES.iter().take(24).collect()));
            println!("fresh {} {fresh:?}\nunscrolled {} {unscrolled:?}\nscrolled {} {scrolled:?}\nagain {} {again:?}\nhour {} {hour:?}\ndig {} {dig:?}\ncrates {} {crates:?}\ncrates again {} {crates_again:?}", total(&fresh), total(&unscrolled), total(&scrolled), total(&again), total(&hour), total(&dig), total(&crates), total(&crates_again));
            // (Which of a crate's playlists are browsed for its songs changes with the
            // day, and some of them were browsed for the music filter already: a few
            // either way. And which scene and crate lead Home changes with the day: see
            // `rows_ask_at_most`.)
            let [scene, a_crate] = rows_ask_at_most(run);
            assert!(total(&fresh) <= HOME_ASKS_FIRST + scene + a_crate, "{fresh:?}");
            // Only the scene's row of songs near the top: the crate's comes when scrolled.
            assert!(total(&unscrolled) <= HOME_ASKS_FIRST + scene, "{unscrolled:?}");
            assert!(total(&scrolled) <= a_crate, "{scrolled:?}");
            // The Dig's five crates are drawn at random, and how many of a crate's
            // playlists need browsing to be checked differs: so not a total, but what
            // five crates can ask at most, one playlist search, two searches and at most
            // a search's 14 playlists browsed each.
            let of = |part: &str| dig.iter().filter(|(k, _)| k.ends_with(part)).map(|(_, n)| n).sum::<usize>();
            assert!(of(".lists") <= 5 && of(".search") <= 5 * 2 && of(".browse") <= 5 * 14 && total(&dig) == of(".lists") + of(".search") + of(".browse"), "{dig:?}");
            // What was asked is kept a day: nothing is asked again.
            assert_eq!(total(&again), 0, "{again:?}");
            assert_eq!(total(&hour), 0, "{hour:?}");
            // A page of crates' covers: nothing (it was a search each, 24 here: a
            // crate's card is its sleeve, or its own songs' covers once it was opened).
            assert_eq!(total(&crates), 0, "{crates:?}");
            assert_eq!(total(&crates_again), 0, "{crates_again:?}");
            assert!(!fresh.iter().chain(&unscrolled).any(|(k, _)| k.ends_with(".cover")), "{fresh:?} {unscrolled:?}");
        });
    }

    /// Offline, one crate's card is greyed as the crates' own are: its songs come from
    /// the internet as theirs do. And a crate opened with no songs says why, with a way
    /// to ask again, rather than a page of nothing under its name.
    #[test]
    fn a_crate_offline_is_greyed_and_says_so_when_opened() {
        assert!(card_needs_net("crates:") && card_needs_net("crates:dig") && card_needs_net("crates:now"));
        assert!(card_needs_net("crate:Afrobeat"));
        assert!(!card_needs_net("PLabc") && !card_needs_net("https://www.youtube.com/playlist?list=PLcrate:"));
        let (said, why, again) = nothing_dug("crate", 1, false).expect("an offline crate says so");
        assert_eq!(said, crate::net::OFFLINE);
        assert!(why.contains("back online"), "{why}");
        assert_eq!(again, Some("Try again"));
        let (said, _, again) = nothing_dug("crate", 1, true).expect("an empty crate says so");
        assert_ne!(said, crate::net::OFFLINE);
        assert_eq!(again, Some("Try again"));
        // (Whatever the Dig's mode: a crate is no part of it.)
        assert_eq!(nothing_dug("crate", 3, true), nothing_dug("crate", 1, true));
        assert_eq!(nothing_dug("playlist", 1, true), None);
        assert_eq!(nothing_dug("crates", 1, false), None);
    }

    /// The Dig made ready ahead after one is shown: only for the crates' shuffles, online,
    /// after a Dig that found something. Not in Favourites, in Discogs, offline, or after
    /// an empty one, where it was a second round of questions for nothing.
    #[test]
    fn the_next_dig_is_made_ahead_only_where_it_serves() {
        for mode in 0..=2 {
            assert!(warms_ahead(mode, true, true), "mode {mode}");
            assert!(!warms_ahead(mode, false, true), "mode {mode}, offline");
            assert!(!warms_ahead(mode, true, false), "mode {mode}, after an empty dig");
        }
        for mode in [3, 4] {
            assert!(!warms_ahead(mode, true, true), "mode {mode}");
        }
    }

    /// Resting the pointer on a crate's card starts no Dig: that was five crates' songs
    /// asked of YouTube for a page the card does not open. Only the way to the Dig itself
    /// (its tab, the pill in the top bar) gets it ready, and only where a Dig made ahead
    /// serves (`warms_ahead`: not offline).
    #[test]
    fn a_crate_s_card_pointed_at_gets_no_dig_ready() {
        let views = include_str!("views.rs");
        assert!(!views.contains("rest_dig = true"), "a card sets the Dig warming");
        assert_eq!(views.matches("rest_dig |= to_dig").count(), 1, "the Dig's tab still does");
        let main = include_str!("main.rs");
        let rest = &main[main.find("fn rest_on_dig(").unwrap()..];
        let rest = &rest[..rest.find("\n    }\n").unwrap()];
        assert!(rest.contains("dig::warms_ahead("), "{rest}");
    }

    /// A crate's page, or a Dig, left while it loads asks YouTube nothing more: not its
    /// songs, not the playlists and long sets under them (which were asked for, and their
    /// music checks spent, before looking whether the page was still open).
    #[test]
    fn a_page_of_digging_left_asks_nothing_more() {
        with_fixtures(|| {
            let cr = by_name("Afrobeat").unwrap();
            let (asked, songs) = counted(new_run(), "crates", || crate_songs(cr, 40, &|| false));
            assert_eq!((total(&asked), songs.len()), (0, 0), "{asked:?}");
            let (asked, ()) = counted(new_run(), "crates", || crate_rows(cr, &|| false, &mut |title, _, _| panic!("{title} given to a page left")));
            assert_eq!(total(&asked), 0, "{asked:?}");
            let mut given = 0;
            let (asked, ()) = counted(new_run(), "dig", || from_crates(&Filter { mode: 0, ..Default::default() }, &[], &|| false, &mut |some| given += some.len()));
            assert_eq!((total(&asked), given), (0, 0), "{asked:?}");
            // Left once the crate's playlists were listed: none is browsed, nothing searched.
            let listed = std::sync::atomic::AtomicUsize::new(0);
            let until_listed = || listed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0;
            let (asked, songs) = counted(new_run(), "crates", || crate_songs(cr, 40, &until_listed));
            assert!(songs.is_empty() && asked.iter().all(|(what, _)| !what.ends_with(".search")), "{asked:?}");
            // A page still open is given all of it.
            let mut rows: Vec<(&str, usize)> = Vec::new();
            let (_, songs) = counted(new_run(), "crates", || {
                let songs = crate_songs(cr, 40, &|| true);
                crate_rows(cr, &|| true, &mut |title, _, cards| rows.push((title, cards.len())));
                songs
            });
            assert!(!songs.is_empty());
            assert!(matches!(rows.first(), Some(("Playlists from this crate", n)) if *n > 0), "{rows:?}");
        });
    }

    /// Going Back to a page of crates looks again for no crate's collage it looked for
    /// already this session, only for those that had none.
    #[test]
    fn a_cover_asked_for_is_asked_again_only_if_it_failed() {
        let set = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<std::collections::HashSet<String>>();
        let (mut asked, mut failed) = (set(&["Afrobeat", "Highlife", "Zamrock"]), set(&["Highlife"]));
        covers_asked_on_leaving(&mut asked, &mut failed);
        assert_eq!(asked, set(&["Afrobeat", "Zamrock"]));
        assert!(failed.is_empty());
        // (Left again with nothing new failed: as it was.)
        covers_asked_on_leaving(&mut asked, &mut failed);
        assert_eq!(asked, set(&["Afrobeat", "Zamrock"]));
        // Which are looked at again: a crate with no collage yet (it has not been
        // opened; it may be by the next visit), not one that has its own. Looking asks
        // nobody anything.
        with_fixtures(|| {
            let run = new_run();
            let crates: Vec<&'static Crate> = CRATES.iter().take(12).collect();
            let song = |n: usize| Track { uri: format!("youtube:CollageAsk{n:02}"), art: Some(format!("https://i.ytimg.com/vi/CollageAsk{n:02}/hqdefault.jpg")), ..Default::default() };
            let (asked, without) = counted(run, "crates", || {
                assert!(note_collage(crates[0], &(0..4).map(song).collect::<Vec<_>>()));
                covered(crates.clone());
                covers_failed(&crates)
            });
            assert_eq!(total(&asked), 0, "{asked:?}");
            assert_eq!(without, crates[1..].iter().map(|c| c.name.to_owned()).collect::<Vec<_>>());
            let (_, never_opened) = counted(new_run(), "crates", || covers_failed(&crates[..2]));
            assert_eq!(never_opened, vec![crates[0].name.to_owned(), crates[1].name.to_owned()]);
        });
    }

    /// What a run wanted of the catalogue (Deezer) and of YouTube, with what it gave.
    fn asked_of_both<R>(run: u64, f: impl FnOnce() -> R) -> (usize, usize, R) {
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let got = crate::limits::area("crates", f);
            let of = |service: &str| crate::limits::wanted(service).iter().map(|(_, n)| n).sum::<usize>();
            (of("Deezer"), of("YouTube"), got)
        })
    }

    /// Covers looked up ahead keep to their budget and to the front of the shelf in
    /// view: eight crates in a run of noobify, the shelf's first eight and no further,
    /// one question of the catalogue each and none of YouTube, each crate asked about
    /// once whatever came of it; and a crate that has a collage is not asked about.
    #[test]
    fn covers_ahead_keep_to_their_budget_and_the_front_of_the_shelf() {
        assert!(PREFILL_A_SESSION <= 8 && (6..=8).contains(&PREFILL_A_SHELF));
        with_fixtures(|| {
            crate::limits::tests::open(&crate::limits::DEEZER);
            let shelf: Vec<String> = CRATES.iter().take(20).map(|c| c.name.to_owned()).collect();
            let (catalogue, youtube, (taken, left, again)) = asked_of_both(new_run(), || {
                let mut ahead = Prefill::default();
                let mut taken = Vec::new();
                while let Some(cr) = ahead.next(&shelf, false) {
                    taken.push(cr.name.to_owned());
                    // (Nothing answers in a test: its sleeve stays.)
                    assert!(!prefill(cr));
                    assert_eq!(collage(cr.name), None);
                }
                // Spent: another shelf, further down, gets nothing this run.
                let further: Vec<String> = CRATES.iter().skip(40).take(8).map(|c| c.name.to_owned()).collect();
                (taken, ahead.left(), ahead.next(&shelf, false).is_some() || ahead.next(&further, false).is_some())
            });
            assert_eq!(taken, shelf[..PREFILL_A_SHELF.min(PREFILL_A_SESSION)]);
            assert_eq!((catalogue, youtube), (taken.len(), 0), "one light question a crate, none of YouTube");
            assert_eq!((left, again), (PREFILL_A_SESSION - taken.len(), false));
            // The front of the shelf only, and only what has no collage there: with its
            // first crate's collage kept and budget to spare, the ninth is still not asked.
            let (catalogue, youtube, (taken, left)) = asked_of_both(new_run(), || {
                let song = |n: usize| Track { uri: format!("youtube:AheadHas{n:03}"), art: Some(format!("https://i.ytimg.com/vi/AheadHas{n:03}/hqdefault.jpg")), ..Default::default() };
                assert!(note_collage(&CRATES[0], &(0..4).map(song).collect::<Vec<_>>()));
                let mut ahead = Prefill { left: 20, asked: Default::default() };
                let mut taken = Vec::new();
                while let Some(cr) = ahead.next(&shelf, false) {
                    taken.push(cr.name.to_owned());
                    prefill(cr);
                }
                // (And one that has a collage is never asked about, even asked outright.)
                assert!(!prefill(&CRATES[0]));
                (taken, ahead.left())
            });
            assert_eq!(taken, shelf[1..PREFILL_A_SHELF]);
            assert_eq!((catalogue, youtube, left), (PREFILL_A_SHELF - 1, 0, 20 - (PREFILL_A_SHELF - 1)));
        });
    }

    /// Covers are looked up ahead only when nothing else wants the line and something
    /// may be asked: not while a song is starting or a page loading (`busy`), not while
    /// a crate is being dug into, not offline, not in a sealed run, not while the
    /// catalogue limits noobify. Then nothing is asked of anyone, and nothing is spent
    /// of the run's budget: the crate is still first in line afterwards.
    #[test]
    fn covers_ahead_wait_for_everything_else_and_ask_nothing_offline_or_sealed() {
        let shelf: Vec<String> = CRATES.iter().skip(20).take(8).map(|c| c.name.to_owned()).collect();
        let quiet = |held: &'static str, hold: &(dyn Fn() + Sync), busy: bool| {
            let shelf = shelf.clone();
            std::thread::scope(|s| {
                s.spawn(move || {
                    with_fixtures(|| {
                        crate::limits::tests::open(&crate::limits::DEEZER);
                        let (catalogue, youtube, left) = asked_of_both(new_run(), || {
                            hold();
                            let mut ahead = Prefill::default();
                            assert!(ahead.next(&shelf, busy).is_none(), "{held}: a cover was looked up ahead");
                            // (Even asked outright, nothing leaves offline or sealed.)
                            if !crate::net::allows(PREFILL_HOST) {
                                assert!(!prefill(by_name(&shelf[0]).unwrap()), "{held}");
                            }
                            ahead.left()
                        });
                        assert_eq!((catalogue, youtube, left), (0, 0, PREFILL_A_SESSION), "{held}");
                        crate::limits::tests::open(&crate::limits::DEEZER);
                    });
                })
                .join()
                .unwrap();
            });
        };
        quiet("busy", &|| {}, true);
        quiet("offline", &crate::net::offline_here, false);
        quiet("sealed", &|| crate::net::SEALED_HERE.with(|s| s.set(true)), false);
        quiet("limited", &|| crate::limits::tests::hold(&crate::limits::DEEZER), false);
        // A crate being dug into (its page opening, its card's play button): it goes first.
        with_fixtures(|| {
            crate::limits::tests::open(&crate::limits::DEEZER);
            let (catalogue, _, (during, after)) = asked_of_both(new_run(), || {
                let mut ahead = Prefill::default();
                let opening = OpeningNow::begin();
                let during = (ahead.next(&shelf, false).is_some(), prefill(by_name(&shelf[0]).unwrap()), ahead.left());
                drop(opening);
                (during, ahead.next(&shelf, false).map(|cr| cr.name.to_owned()))
            });
            assert_eq!(during, (false, false, PREFILL_A_SESSION));
            assert_eq!((after.as_deref(), catalogue), (Some(shelf[0].as_str()), 0));
        });
        // Digging into a crate holds the line for as long as it digs, and no longer.
        // (Read with its lines ended one way: a Windows checkout ends them "\r\n".)
        let src = include_str!("dig.rs").replace("\r\n", "\n");
        let from = src.find("\npub fn crate_songs(").unwrap();
        assert!(src[from..from + src[from..].find("\n}\n").unwrap()].contains("let _opening = OpeningNow::begin();"));
        assert!(!opening_now());
    }

    /// What the catalogue is searched for, for a crate's covers, and which of what it
    /// answers are taken: four different covers of playlists that name the crate's
    /// scene, kept as its collage for good, until the crate's own songs' covers take
    /// their place. Fewer than four, or playlists of something else: its sleeve stays.
    #[test]
    fn covers_ahead_are_four_of_its_scenes_playlists_kept_for_good() {
        let named = |name: &'static str| Crate { name, place: "Nowhere, 1970s", region: 0, family: 0, eras: E70, query: "worded for youtube 1970s 12 inch", now: false };
        for (name, query, word) in [("Boom bap deep cuts", "Boom bap", "boom"), ("Memphis rap tapes", "Memphis rap", "memphis"), ("Coladeira & funaná", "Coladeira", "coladeira"), ("Zamrock", "Zamrock", "zamrock"), ("Québec chanson & prog", "Québec chanson", "chanson"), ("Jazz rap & abstract", "Jazz rap", "abstract")] {
            let cr = named(name);
            assert_eq!((prefill_query(&cr).as_str(), prefill_word(&cr).as_deref()), (query, Some(word)), "{name}");
        }
        assert_eq!(prefill_word(&named("Funk & pop")), None);
        // A kind of music many scenes share is not the scene's word: the other one is.
        for (name, word) in [("Acid house", Some("acid")), ("Witch house", Some("witch")), ("Afro house & 3-step", Some("afro")), ("Mande guitar", Some("mande")), ("Cumbia digital", Some("cumbia")), ("Italo disco", Some("italo")), ("Trap latino", Some("latino")), ("Detroit techno & house", Some("detroit")), ("Underground rap", None), ("Drum & bass", None)] {
            assert_eq!(prefill_word(&named(name)).as_deref(), word, "{name}");
        }
        // A kind that is all a crate's name tells it by stays its word.
        for (name, word) in [("UK drill", "drill"), ("UK garage & jungle", "garage"), ("Hard techno", "techno")] {
            assert_eq!(prefill_word(&named(name)).as_deref(), Some(word), "{name}");
        }
        // And of the crates there are, none is told by a word on the list.
        for cr in CRATES {
            assert!(prefill_word(cr).is_none_or(|w| !PREFILL_PLAIN.contains(&w.as_str())), "{}", cr.name);
        }
        // Every crate there is has something to be searched by.
        assert!(CRATES.iter().all(|cr| !prefill_query(cr).trim().is_empty()));
        let list = |name: &str, cover: &str| (name.to_owned(), cover.to_owned());
        let zam = named("Zamrock");
        let lists = [list("Zamrock", "a"), list("Latin Grammy 2026", "x"), list("zam rock", "b"), list("ZAMROCK!", "a"), list("Welcome to Zamrock", "c"), list("70s rock", "y"), list("Zamrock nights", ""), list("Zamrock & more", "d"), list("Zamrock again", "e")];
        assert_eq!(prefill_pick(&zam, &lists), Some(["a", "b", "c", "d"].map(str::to_owned).to_vec()));
        assert_eq!(prefill_pick(&zam, &lists[..6]), None, "three covers are no collage");
        assert_eq!(prefill_pick(&named("Funk & pop"), &lists), None);
        // A short word is said only as a word of its own: "city" is not in "electricity",
        // nor "boom" in "kaboom". A long one may be written apart ("zam rock", above).
        let inside = [list("Electricity", "a"), list("Kaboom!", "b"), list("Velocity pop", "c"), list("Boom town rats", "d"), list("Simplicity", "e"), list("city-pop", "f")];
        assert_eq!(prefill_pick(&named("City pop"), &inside), None);
        assert_eq!(prefill_pick(&named("Boom bap deep cuts"), &inside), None);
        let said: Vec<(String, String)> = ["w", "x", "y", "z"].iter().map(|c| list("City Pop nights", c)).chain([list("Electricity", "no")]).collect();
        assert_eq!(prefill_pick(&named("City pop"), &said), Some(["w", "x", "y", "z"].map(str::to_owned).to_vec()));
        assert!(PREFILL_APART_FROM >= 6 && "zamrock".len() >= PREFILL_APART_FROM);
        with_fixtures(|| {
            crate::limits::tests::open(&crate::limits::DEEZER);
            let cr = named("Ahead Kept 840 & more");
            let (catalogue, youtube, ()) = asked_of_both(new_run(), || {
                let answer = |covers: &[&str]| serde_json::json!({"data": covers.iter().map(|c| serde_json::json!({"title": "Ahead Kept 840 mix", "picture_medium": format!("https://covers.test/{c}.jpg"), "picture_type": "cover"})).collect::<Vec<_>>()});
                // Three covers: nothing is kept, and its sleeve stays.
                crate::catalog::list_covers_answered("Ahead Kept 840", answer(&["a", "b", "b", "c"]));
                assert!(!prefill(&cr));
                assert_eq!(collage(cr.name), None);
                crate::catalog::list_covers_answered("Ahead Kept 840", answer(&["a", "b", "b", "c", "d", "e"]));
                assert!(prefill(&cr));
                let four = ["a", "b", "c", "d"].map(|c| format!("https://covers.test/{c}.jpg"));
                assert_eq!(collage(cr.name), Some(four.clone()));
                // Kept in the profile, where every collage is; and not looked up again.
                let kept: std::collections::HashMap<String, Vec<String>> = serde_json::from_slice(&std::fs::read(collages_file()).unwrap()).unwrap();
                assert_eq!(kept.get(cr.name), Some(&four.to_vec()));
                assert!(!prefill(&cr));
                // Opened, its own songs' covers are its collage from then on.
                let song = |n: usize| Track { uri: format!("youtube:AheadOwn{n:03}"), art: Some(format!("own-{n}")), ..Default::default() };
                assert!(note_collage(&cr, &(0..4).map(song).collect::<Vec<_>>()));
                assert_eq!(collage(cr.name).map(|c| c[0].clone()), Some("own-0".to_owned()));
            });
            // (Answered from what was kept: nothing was asked of anyone.)
            assert_eq!((catalogue, youtube), (0, 0));
        });
        // Never YouTube's search: the catalogue's, and nothing else.
        let src = include_str!("dig.rs").replace("\r\n", "\n");
        let from = src.find("\npub fn prefill(").unwrap();
        let body = &src[from..from + src[from..].find("\n}\n").unwrap()];
        assert!(body.contains("crate::catalog::list_covers(") && !body.contains("youtube") && !body.contains("discogs"), "{body}");
    }

    /// A crate's card is its sleeve until the crate is opened, then four of its songs'
    /// covers two by two: the first four that have one, each a different picture, kept
    /// in the profile. Fewer than four make no collage (and leave the one it had). And
    /// a crate opened leaves its collage behind without asking for one.
    #[test]
    fn a_crate_opened_leaves_its_songs_covers_for_its_card() {
        with_fixtures(|| {
            let run = new_run();
            let cr = Crate { name: "Collage Crate 840", place: "Nowhere, 1970s", region: 0, family: 0, eras: E70, query: "collage crate 840", now: false };
            let song = |n: usize, art: Option<&str>| Track { uri: format!("youtube:CollageSng{n:01}"), art: art.map(str::to_owned), ..Default::default() };
            counted(run, "crates", || {
                assert_eq!(collage(cr.name), None);
                // Three pictures (one twice, one song without, one empty): no collage.
                assert!(!note_collage(&cr, &[song(0, Some("a")), song(1, Some("a")), song(2, None), song(3, Some("")), song(4, Some("b")), song(5, Some("c"))]));
                assert_eq!(collage(cr.name), None);
                let songs = [song(0, Some("a")), song(1, Some("a")), song(2, None), song(3, Some("b")), song(4, Some("c")), song(5, Some("d")), song(6, Some("e"))];
                assert!(note_collage(&cr, &songs));
                assert_eq!(collage(cr.name), Some(["a", "b", "c", "d"].map(str::to_owned)));
                // The same again changes nothing; too few leave it as it is.
                assert!(!note_collage(&cr, &songs) && !note_collage(&cr, &songs[..3]));
                assert_eq!(collage(cr.name).map(|c| c[3].clone()), Some("d".to_owned()));
                // Kept in the profile: read again from the file, it is there.
                let kept: std::collections::HashMap<String, Vec<String>> = serde_json::from_slice(&std::fs::read(collages_file()).unwrap()).unwrap();
                assert_eq!(kept[cr.name].len(), COLLAGE);
                // Its card carries the first of them; one of a crate not opened, none.
                assert_eq!(card(&cr, collage(cr.name).map(|[first, ..]| first)).art.as_deref(), Some("a"));
            });
            // Opened for real: its songs' covers, with no search for a cover.
            let dug = Crate { name: "Collage Dug 840", query: "collage dug 840 crate", ..Crate { name: "", place: "Nowhere, 1970s", region: 0, family: 0, eras: E70, query: "", now: false } };
            let (asked, (songs, four)) = counted(new_run(), "crates", || (crate_songs(&dug, 40, &|| true), collage(dug.name)));
            assert!(!asked.iter().any(|(k, _)| k.ends_with(".cover")), "{asked:?}");
            let with_art: Vec<&str> = songs.iter().filter_map(|t| t.art.as_deref()).collect();
            if with_art.len() >= COLLAGE {
                let four = four.expect("a collage of its songs' covers");
                assert!(four.iter().all(|c| with_art.contains(&c.as_str())), "{four:?}");
            } else {
                assert_eq!(four, None, "{with_art:?}");
            }
        });
        // What a sleeve stamps: when the crate is from.
        let stamp = |name: &str| era_stamp(by_name(name).unwrap());
        assert_eq!([stamp("Afrobeat"), stamp("Highlife"), stamp("Gnawa"), stamp("Grime & UK rap"), stamp("Vaporwave"), stamp("Amapiano")], ["70s", "60s\u{2013}70s", "70s\u{2013}90s", "00s", "10s", "Now"]);
        assert!(CRATES.iter().all(|c| !era_stamp(c).is_empty()));
    }

    /// A Dig made ready before the listener said "Not interested" is shown without what
    /// they turned down: that song (under any id), that artist's songs, that crate's.
    #[test]
    fn a_dig_made_ahead_leaves_out_what_was_turned_down_since() {
        use super::{song_passes, wanted_of};
        let cr = by_name("Afrobeat").unwrap();
        let song = |id: &str, name: &str, by: &str, from: &Crate| of_crate(from, Track { uri: format!("youtube:{id}"), name: name.into(), artists: by.into(), ..Default::default() });
        let other = by_name("Highlife").unwrap();
        let made = vec![song("DigAhead001", "Dig Ahead Band - First Song", "Dig Ahead Channel", cr), song("DigAhead002", "Second Song", "Dig Ahead Other", other), song("DigAhead003", "Third Song", "Dig Ahead Third", other)];
        let uris = |tracks: Vec<Track>| tracks.into_iter().map(|t| t.uri).collect::<Vec<_>>();
        assert_eq!(uris(wanted_of(&[], made.clone())).len(), 3);
        // The song itself.
        assert_eq!(uris(wanted_of(&song_passes(&made[1]), made.clone())), ["youtube:DigAhead001", "youtube:DigAhead003"]);
        // Its artist.
        let artist = [(1u8, crate::lyrics::norm("Dig Ahead Third"), "Dig Ahead Third".to_owned())];
        assert_eq!(uris(wanted_of(&artist, made.clone())), ["youtube:DigAhead001", "youtube:DigAhead002"]);
        // Its crate: every song dug from it.
        let highlife = [(2u8, "Highlife".to_owned(), "Highlife".to_owned())];
        assert_eq!(uris(wanted_of(&highlife, made.clone())), ["youtube:DigAhead001"]);
        // (A Dig through Discogs names a record as its album, no crate.)
        let record = Track { uri: "discogs:1:1".into(), name: "A".into(), artists: "B".into(), album: "Highlife Hits".into(), ..Default::default() };
        assert_eq!(wanted_of(&highlife, vec![record]).len(), 1);
    }

    /// An empty Dig has one button to dig again, where its songs would be: not a second
    /// "Dig again" under it, where a Dig with songs has "Keep digging".
    #[test]
    fn an_empty_dig_has_one_button_to_dig_again() {
        assert!(nothing_dug("dig", 1, true).is_some_and(|(_, _, again)| again == Some("Dig again")));
        assert!(!keeps_digging("dig", false, true, 0));
        assert!(keeps_digging("dig", false, true, 12));
        // (As before: not while it loads, not for the saved songs, not on another page.)
        assert!(!keeps_digging("dig", true, true, 12) && !keeps_digging("dig", false, false, 12) && !keeps_digging("crate", false, true, 12));
        let views = include_str!("views.rs");
        assert_eq!(views.matches("\"Dig again\"").count(), 0, "the one Dig again is `nothing_dug`'s");
    }

    /// Favourites with nothing saved while digging says how songs get there, as an empty
    /// Liked Songs does: not a page of nothing under the filters. (Nothing to ask again:
    /// it is a list read from this PC.)
    #[test]
    fn favourites_with_nothing_saved_says_how_songs_get_there() {
        for online in [true, false] {
            let (said, why, again) = nothing_dug("dig", 3, online).expect("an empty Favourites says so");
            assert!(said.contains("saved") && why.to_lowercase().contains("lik"), "{said} {why}");
            assert_eq!(again, None);
        }
    }

    /// An empty Dig while offline says the PC is offline, whichever its mode: not that
    /// the crates did not answer (they were never asked).
    #[test]
    fn an_empty_dig_offline_says_offline() {
        for mode in [0, 1, 2, 4] {
            let (said, why, again) = nothing_dug("dig", mode, false).expect("says so");
            assert_eq!(said, crate::net::OFFLINE, "mode {mode}");
            assert!(!why.contains("did not answer") && why.contains("back online"), "{why}");
            assert_eq!(again, Some("Dig again"));
            let (said, why, _) = nothing_dug("dig", mode, true).unwrap();
            assert_eq!((said, why), ("Nothing came up this time.", "The crates did not answer, or nothing fits these filters."), "mode {mode}");
        }
    }

    /// The Dig pill in the top bar opens the Dig from a crate and from Your crates, as
    /// from any page: it did nothing there. Only on the Dig itself is there nowhere to go.
    #[test]
    fn the_dig_pill_opens_the_dig_from_a_crate_and_the_crates() {
        for from in [None, Some("crate:Afrobeat"), Some("crates:"), Some("crates:now"), Some("crates:sound"), Some("crates:place"), Some("https://www.youtube.com/playlist?list=PLx")] {
            assert!(dig_opens_from(from), "{from:?}");
        }
        assert!(!dig_opens_from(Some("crates:dig")));
    }

    /// In a narrow window (1024 wide) a tab too narrow for "Your crates" says "Yours"
    /// rather than showing the name cut off; with room, the whole name as before.
    #[test]
    fn a_tab_too_narrow_for_its_name_says_its_short_one() {
        assert_eq!(tab_name("Your crates", "Yours", 78.0, 120.0), "Your crates");
        assert_eq!(tab_name("Your crates", "Yours", 78.0, 78.0), "Your crates");
        assert_eq!(tab_name("Your crates", "Yours", 78.0, 70.0), "Yours");
        // (Each tab of `dig_tabs` has a short name, used through this.)
        let views = include_str!("views.rs");
        let tabs = &views[views.find("fn dig_tabs(").unwrap()..];
        let tabs = &tabs[..tabs.find("\n}\n").unwrap()];
        assert!(tabs.contains("\"Your crates\", \"Yours\"") && tabs.contains("crate::dig::tab_name("), "{tabs}");
    }

    /// What opening one crate spends of the hour's music checks (YouTube's player, one
    /// video each), measured both ways on two crates of their own (so no other test's
    /// checks are already kept for their videos): as it was opened before (the music
    /// filter asked about all its playlists, forty songs and its long sets, and took
    /// the hour's whole forty), and as it is opened now, within `CHECKS_A_CRATE`.
    /// And a crate left before it loaded spends none of them.
    #[test]
    fn what_one_crate_opened_spends_of_the_hour_s_checks() {
        with_fixtures(|| {
            let used = crate::youtube::checks_used;
            let cr = Crate { name: "Checks Counted 835", place: "Nowhere, 1970s", region: 0, family: 0, eras: E70, query: "checks counted 835 crate", now: false };
            let before = used();
            counted(new_run(), "crates", || {
                crate_songs(&cr, 40, &|| false);
                crate_rows(&cr, &|| false, &mut |_, _, _| {});
            });
            assert_eq!(used() - before, 0, "a crate left spends no checks");
            // Before: its songs by the music filter's batches, its playlists and long sets
            // checked whole, as its page asked until now.
            let old = Crate { name: "Checks Counted 840 Before", query: "checks counted 840 before crate", ..Crate { name: "", place: "Nowhere, 1970s", region: 0, family: 0, eras: E70, query: "", now: false } };
            let (old_asked, (old_songs, old_spent)) = crate::youtube::with_fresh_checks(|| {
                counted(new_run(), "crates", || {
                    let songs = gems_while(&old, 40, 0, u64::MAX, false, &|| true).len();
                    let _ = (crate::youtube::playlists(old.query), crate::youtube::long_mixes(old.query));
                    (songs, used())
                })
            });
            // Now.
            let (asked, (songs, after_songs, spent, waits)) = crate::youtube::with_fresh_checks(|| {
                counted(new_run(), "crates", || {
                    let songs = crate_songs(&cr, 40, &|| true);
                    let after_songs = used();
                    crate_rows(&cr, &|| true, &mut |_, _, _| {});
                    (songs, after_songs, used(), crate_waits(&cr))
                })
            });
            println!("one crate opened, before: {old_spent} checks for {old_songs} songs and its rows; lookups {} {old_asked:?}", total(&old_asked));
            println!("one crate opened, now: {spent} checks ({after_songs} by its songs) for {} songs sure to be music, {} songs and {} rows waiting; lookups {} {asked:?}", songs.len(), waits.songs, waits.rows, total(&asked));
            assert_eq!(old_spent, 40, "before, one crate took all the hour has for what isn't the song playing");
            assert!(!songs.is_empty() && after_songs > 0);
            assert!(spent <= CHECKS_A_CRATE, "a crate opened spent {spent} checks");
            assert!(spent * 10 <= old_spent * 4, "at least 60% fewer: {spent} against {old_spent}");
            assert!(total(&asked) < total(&old_asked), "and fewer lookups: {asked:?} against {old_asked:?}");
        });
    }

    /// A crate opened shows only songs YouTube said are music: none it said isn't, and
    /// none it was not asked about (the music filter alone lets those through when the
    /// hour's checks run out; a crate opened never does). Those wait, are said to, and
    /// are asked about twelve at a time when looked further into; with the hour's checks
    /// used up nothing more is shown, and the page says they are asked about later.
    #[test]
    fn a_crate_opened_shows_only_what_youtube_said_is_music() {
        with_fixtures(|| {
            let cr = Crate { name: "Sure Music 840", place: "Nowhere, 1970s", region: 0, family: 0, eras: E70, query: "sure music 840 crate", now: false };
            let used = crate::youtube::checks_used;
            let sure = |songs: &[Track]| songs.iter().all(|t| crate::youtube::filed_known(&video_id(t)) == Some(true) && !t.uri.ends_with(['d', 'e', 'f']));
            let run = new_run();
            let (_, (songs, waits, spent)) = counted(run, "crates", || {
                let songs = crate_songs(&cr, 40, &|| true);
                crate_rows(&cr, &|| true, &mut |_, _, cards| assert!(!cards.is_empty()));
                (songs, crate_waits(&cr), used())
            });
            assert!(!songs.is_empty() && sure(&songs), "{:?}", songs.iter().map(|t| &t.uri).collect::<Vec<_>>());
            assert!(spent <= CHECKS_A_CRATE && songs.len() <= spent, "{} songs for {spent} checks", songs.len());
            assert!(waits.songs > 0 && !waits.spent, "{waits:?}");
            let (line, button) = waits_said(waits, songs.len()).expect("what waits is said");
            assert!(line.contains("not checked for being music yet") && button == Some("Check more"), "{line}");
            // Looked further into: twelve more checks at most, and only music is added.
            let (_, (more, after)) = counted(run, "crates", || (crate_more(&cr, &|| true), crate_waits(&cr)));
            assert!(used() - spent <= CHECKS_A_CRATE, "a further look spent {}", used() - spent);
            assert!(sure(&more.songs) && more.songs.iter().all(|t| t.album == "Sure Music 840 · Nowhere, 1970s" && !songs.iter().any(|s| s.uri == t.uri)));
            assert!(after.songs + after.rows < waits.songs + waits.rows, "{after:?} after {waits:?}");
            for (_, _, cards) in &more.rows {
                assert!(!cards.is_empty());
            }
            // A page left meanwhile takes nothing, and keeps what waits waiting.
            let (_, left) = counted(run, "crates", || crate_more(&cr, &|| false));
            assert!(left.songs.is_empty() && left.rows.is_empty());
            assert_eq!(counted(run, "crates", || crate_waits(&cr)).1, after);
            // The hour's checks used up (by anything else): asked again, nothing is
            // shown unasked, and what waits is said to be asked about later.
            let rest: Vec<Track> = (0..60).map(|i| Track { uri: format!("youtube:{}", video("sure music 840 others", i)), ..Default::default() }).collect();
            crate::youtube::music_only(rest);
            assert_eq!(crate::youtube::checks_left_for(crate::youtube::Spend::Listed), 0);
            let at = used();
            let (_, (none, spent_out)) = counted(run, "crates", || (crate_more(&cr, &|| true), crate_waits(&cr)));
            assert_eq!((none.songs.len(), used()), (0, at));
            assert!(spent_out.spent && spent_out.songs == after.songs, "{spent_out:?}");
            let (line, button) = waits_said(spent_out, songs.len() + more.songs.len()).unwrap();
            assert!(line.contains("used up") && button.is_none(), "{line}");
            // A fresh opening while they are used up: what is known to be music, no more.
            let dry = Crate { name: "Sure Music 840 Dry", query: "sure music 840 dry crate", ..Crate { name: "", place: "Nowhere, 1970s", region: 0, family: 0, eras: E70, query: "", now: false } };
            let (_, (dry_songs, dry_waits)) = counted(new_run(), "crates", || (crate_songs(&dry, 40, &|| true), crate_waits(&dry)));
            assert_eq!(used(), at, "a crate opened with the hour's checks used up spent one");
            assert!(dry_songs.iter().all(|t| !t.uri.starts_with("youtube:")), "shown unasked: {:?}", dry_songs.iter().map(|t| &t.uri).collect::<Vec<_>>());
            assert!(dry_waits.songs > 0 && dry_waits.spent);
        });
    }

    /// A crate opened again within a quarter of an hour (Back, or its card's play button
    /// and then its page) is as it was found: nothing asked, no check spent. Less what
    /// was turned down since. "Fresh cuts" digs another cut, which is also without it.
    #[test]
    fn a_crate_opened_again_is_as_found_less_what_was_turned_down() {
        with_fixtures(|| {
            let cr = Crate { name: "Kept Crate 840", place: "Nowhere, 1970s", region: 0, family: 0, eras: E70, query: "kept crate 840", now: false };
            let used = crate::youtube::checks_used;
            let run = new_run();
            let uris = |songs: &[Track]| songs.iter().map(|t| t.uri.clone()).collect::<Vec<_>>();
            let open = || {
                let mut rows = Vec::new();
                let songs = crate_songs(&cr, 40, &|| true);
                crate_rows(&cr, &|| true, &mut |title, _, cards| rows.push((title, cards.len())));
                (songs, rows)
            };
            let (first_asked, (first, first_rows)) = counted(run, "crates", open);
            let spent = used();
            assert!(first.len() >= 3 && total(&first_asked) > 0);
            let (again_asked, (again, again_rows)) = counted(run, "crates", open);
            assert_eq!((total(&again_asked), used()), (0, spent), "{again_asked:?}");
            assert_eq!((uris(&again), &again_rows), (uris(&first), &first_rows));
            // Turned down since: left out of the crate as kept.
            let gone = first[1].clone();
            pass(0, &gone.uri, "Kept Crate 840 song");
            let (asked, (kept, _)) = counted(run, "crates", open);
            assert_eq!(total(&asked), 0);
            assert_eq!(uris(&kept), uris(&first).into_iter().filter(|u| *u != gone.uri).collect::<Vec<_>>());
            // Fresh cuts: another cut, dug anew (it asks again), also without it.
            // (Asked as the page asks: in this test's own run, see `opening_key`.)
            let (_, cuts) = counted(run, "crates", || {
                let before = cut(cr.name);
                fresh_cut(cr.name);
                (before, cut(cr.name))
            });
            assert_eq!(cuts, (0, 1));
            let (fresh_asked, (fresh, _)) = counted(run, "crates", open);
            assert!(used() - spent <= CHECKS_A_CRATE);
            assert!(!fresh.is_empty() && !fresh.iter().any(|t| t.uri == gone.uri), "{:?} after {fresh_asked:?}", uris(&fresh));
            assert_ne!(uris(&fresh), uris(&kept), "the same cut again");
            unpass(Some(gone.uri.trim_start_matches("youtube:")));
            // How long it is kept.
            assert_eq!(CRATE_KEPT, 900);
            assert!(opening_fresh(1_000, 1_000) && opening_fresh(1_000, 1_899) && !opening_fresh(1_000, 1_900));
        });
    }

    /// A crate's rows are those of an opening still fresh. One kept longer than a quarter
    /// of an hour, which stays when the crate dug anew found no songs to take its place,
    /// no longer has its rows shown: they are asked for anew.
    #[test]
    fn a_crate_s_rows_are_not_those_of_an_opening_gone_stale() {
        with_fixtures(|| {
            let cr = Crate { name: "Stale Rows 840", place: "Nowhere, 1970s", region: 0, family: 0, eras: E70, query: "stale rows 840 crate", now: false };
            let stale = |name: &str| Card { id: format!("stale-{name}"), name: name.to_owned(), sub: String::new(), art: None, date: String::new(), by: Vec::new(), added: 0, explicit: false };
            let kept = |made: u64| Opening { cut: 0, made, left: 0, rows_made: true, lists: vec![stale("old list")], sets: vec![stale("old set")], ..Default::default() };
            let rows_of = || {
                let mut ids: Vec<String> = Vec::new();
                crate_rows(&cr, &|| true, &mut |_, _, cards| ids.extend(cards.into_iter().map(|c| c.id)));
                ids
            };
            let now = crate::now_secs();
            // Still fresh: as it was found, nothing asked.
            let (asked, ids) = counted(new_run(), "crates", || {
                keep_opening(&cr, kept(now - CRATE_KEPT + 60));
                rows_of()
            });
            assert_eq!((total(&asked), ids), (0, vec!["stale-old list".to_owned(), "stale-old set".to_owned()]), "{asked:?}");
            // Gone stale: asked for anew, none of the old ones shown, and kept as of now.
            let (asked, (ids, made)) = counted(new_run(), "crates", || {
                keep_opening(&cr, kept(now - CRATE_KEPT - 1));
                (rows_of(), opened(&cr).map(|o| o.made))
            });
            assert!(total(&asked) > 0, "{asked:?}");
            assert!(!ids.iter().any(|id| id.starts_with("stale-")), "{ids:?}");
            assert!(made.is_some_and(|made| made >= now), "{made:?}");
        });
    }

    /// A crate that comes by its fourth cover only when looked further into ("Check
    /// more") has its collage from then on, not only when it is next opened.
    #[test]
    fn a_crate_looked_further_into_leaves_its_collage_at_once() {
        with_fixtures(|| {
            let cr = Crate { name: "More Collage 840", place: "Nowhere, 1970s", region: 0, family: 0, eras: E70, query: "more collage 840 crate", now: false };
            let song = |uri: String, art: &str| Track { uri, art: Some(art.to_owned()), ..Default::default() };
            let songs: Vec<Track> = (0..3).map(|n| song(format!("youtube:MoreCollag{n:02}"), &format!("shown-{n}"))).collect();
            let waiting: Vec<Track> = (0..12).map(|n| song(format!("youtube:{}", video("more collage 840 waiting", n)), &format!("waited-{n}"))).collect();
            let (_, (before, more, after)) = counted(new_run(), "crates", || {
                keep_opening(&cr, Opening { cut: 0, made: crate::now_secs(), left: 0, songs: songs.clone(), waiting, rows_made: true, ..Default::default() });
                assert!(!note_collage(&cr, &songs), "three covers make no collage");
                (collage(cr.name), crate_more(&cr, &|| true), collage(cr.name))
            });
            assert_eq!(before, None);
            assert!(!more.songs.is_empty(), "the fixtures file some of what waited as music");
            let covers: Vec<String> = songs.iter().chain(&more.songs).filter_map(|t| t.art.clone()).take(COLLAGE).collect();
            assert_eq!(after.map(Vec::from), Some(covers));
        });
    }

    /// What the listener's taste says of songs found has its say in a crate, the Dig and
    /// a Discogs dig: with nothing learned of any of them the order stays as found, and
    /// a song cooling off after being skipped again and again goes behind the rest.
    #[test]
    fn songs_dug_are_ordered_by_taste_and_cooling_ones_go_last() {
        let run = new_run();
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let _ = std::fs::create_dir_all(crate::config::dir());
            let song = |n: usize| Track { uri: format!("youtube:TasteOrd{n:03}"), name: format!("Taste Order Song {n}"), artists: format!("Taste Order Band {n}"), duration_ms: 200_000, ..Default::default() };
            let found: Vec<Track> = (0..6).map(song).collect();
            let uris = |songs: &[Track]| songs.iter().map(|t| t.uri.clone()).collect::<Vec<_>>();
            assert_eq!(uris(&by_taste(found.clone())), uris(&found));
            for _ in 0..3 {
                heard_out(&found[1], true);
            }
            assert!(crate::taste::cooling(&found[1], crate::now_secs()));
            let ordered = by_taste(found.clone());
            assert_eq!(ordered.last().map(|t| &t.uri), Some(&found[1].uri));
            assert_eq!(uris(&ordered[..5]), [0, 2, 3, 4, 5].map(|n| found[n].uri.clone()));
            crate::taste::forgive(crate::taste::CooledKind::Track, &song_key(&found[1]));
            // (Each of the three goes through it.)
            let (dig, discogs) = (include_str!("dig.rs"), include_str!("discogs.rs"));
            let ranked = &dig[dig.find("\nfn ranked_at(").unwrap()..];
            assert!(ranked[..ranked.find("\n}\n").unwrap()].contains("by_taste("));
            let pick = &dig[dig.find("\nfn pick_at(").unwrap()..];
            assert!(pick[..pick.find("\n}\n").unwrap()].contains("ranked_at("));
            let draw = &discogs[discogs.find("\nfn draw(").unwrap()..];
            assert!(draw[..draw.find("\n}\n").unwrap()].contains("look_inside("));
            let inside = &discogs[discogs.find("\nfn look_inside(").unwrap()..];
            assert!(inside[..inside.find("\n}\n").unwrap()].contains("each(crate::dig::by_taste(out))"));
        });
    }

    /// A crate's page looks further into it by itself only as its end is scrolled to, and
    /// not again until that brought more songs; and what waits is said plainly.
    #[test]
    fn a_crate_looks_further_only_when_scrolled_to_its_end() {
        assert!(looks_further(true, true, 9, None));
        assert!(!looks_further(false, true, 9, None), "a short page, its end in view as it opens");
        assert!(!looks_further(true, false, 9, None));
        assert!(!looks_further(true, true, 9, Some(9)), "the last look brought nothing");
        assert!(looks_further(true, true, 17, Some(9)));
        assert_eq!(waits_said(Waits::default(), 9), None);
        let said = |songs, rows, spent, shown| waits_said(Waits { songs, rows, spent }, shown).unwrap();
        assert_eq!(said(1, 0, false, 9), ("1 more song here is not checked for being music yet, so not shown.".to_owned(), Some("Check more")));
        assert_eq!(said(31, 12, false, 9).0, "31 more songs and 12 playlists and long sets here are not checked for being music yet, so not shown.");
        assert_eq!(said(0, 1, false, 9).0, "1 playlist or long set here is not checked for being music yet, so not shown.");
        assert!(said(31, 0, false, 0).0.starts_with("None of this crate is known to be music yet: 31 more songs"));
        assert_eq!(said(31, 0, true, 9), ("31 more songs here are not checked for being music yet. This hour's checks are used up, so they are asked about later.".to_owned(), None));
    }

    /// A crate's own page and its card's play button hand over songs that carry their
    /// crate, as the Dig's do: taste learns the crate from them, and the album column
    /// names it.
    #[test]
    fn a_crate_s_own_songs_carry_their_crate() {
        with_fixtures(|| {
            let cr = by_name("Afrobeat").unwrap();
            let (_, songs) = counted(new_run(), "crates", || crate_songs(cr, 40, &|| true));
            assert!(!songs.is_empty());
            for t in &songs {
                assert_eq!(t.album, "Afrobeat · Nigeria, 1970s", "{}", t.name);
                assert_eq!(crate::taste::crate_of(t).map(|c| c.name), Some("Afrobeat"));
            }
        });
    }

    /// The listener's kinds of music are told from what noobify already knows of them,
    /// asking nobody: the genres kept of the artists they play (by how much each is
    /// played), the crates they saved and played through, what the taste learned of a
    /// family, and a little the titles heard. Artists no English playlist name says
    /// anything of are told by their genres: Burna Boy, Tems and Rema came to all
    /// zeros, and the Crates had no lane for whoever plays them.
    #[test]
    fn the_taste_is_told_from_what_is_known_of_the_listener() {
        let genres = |styles: &[(&str, f32)], genres: &[(&str, f32)]| crate::genres::Genres { styles: styles.iter().map(|(n, s)| (n.to_string(), *s)).collect(), genres: genres.iter().map(|(n, s)| (n.to_string(), *s)).collect(), ..Default::default() };
        // Genres and styles as Discogs names them, to families.
        let afro = kinds_of_genres(&genres(&[("Afrobeats", 0.7), ("Dancehall", 0.3)], &[("Hip Hop", 0.5), ("Funk / Soul", 0.5)])).unwrap();
        assert!(afro[6] > 0.6 && afro[4] > 0.0 && afro[0] > 0.0 && (afro.iter().sum::<f32>() - 1.0).abs() < 1e-5, "{afro:?}");
        assert_eq!(kinds_of_genres(&genres(&[("Hard Bop", 1.0)], &[])), Some([0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        assert_eq!(kinds_of_genres(&genres(&[], &[("Folk, World, & Country", 1.0)])), Some([0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]));
        assert_eq!(kinds_of_genres(&genres(&[("Amapiano", 1.0)], &[])).map(|k| k[3]), Some(1.0));
        assert_eq!(kinds_of_genres(&genres(&[("Soundtrack", 1.0)], &[("Stage & Screen", 1.0)])), None);
        assert_eq!(kinds_of_genres(&genres(&[], &[])), None);
        // Nothing known: no taste, so no lane.
        assert_eq!(taste_from(&Signals::default()), [0.0; 7]);
        // Three artists with their genres kept: pop leads, by a listener who never
        // played a song with "pop" in its title.
        let heard = Signals { artists: vec![("Burna Boy".into(), 3.0, Some(afro)), ("Tems".into(), 2.0, kinds_of_genres(&genres(&[("Contemporary R&B", 0.6), ("Afrobeats", 0.4)], &[]))), ("Rema".into(), 1.0, None)], ..Default::default() };
        let taste = taste_from(&heard);
        assert_eq!(taste[6], 1.0, "{taste:?}");
        assert!(taste[0] > 0.2 && taste[0] < 1.0 && taste[1] == 0.0 && taste[2] == 0.0, "{taste:?}");
        // The artist played most has the most say; one nothing is kept of has none,
        // unless their own name names a kind.
        let jazz = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let rock = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
        let two = taste_from(&Signals { artists: vec![("A".into(), 3.0, Some(jazz)), ("B".into(), 1.0, Some(rock)), ("C".into(), 9.0, None)], ..Default::default() });
        assert_eq!((two[1], two[2]), (1.0, 1.0 / 3.0));
        let named = taste_from(&Signals { artists: vec![("The Jazz Messengers".into(), 1.0, None)], ..Default::default() });
        assert_eq!(named, jazz);
        // Crates saved and played through say their family; one skipped out of does
        // not count for it (nor against it here: that is `put_off`'s).
        let saved = taste_from(&Signals { liked: vec!["Ethio-jazz".into(), "Tishoumaren".into()], crates: vec![("Zamrock".into(), 0.8), ("City pop".into(), -0.9)], ..Default::default() });
        assert_eq!(saved[1], 1.0, "{saved:?}");
        assert!(saved[5] == 1.0 && saved[2] > 0.5 && saved[6] == 0.0, "{saved:?}");
        // What was learned of a family outright; and titles, a little: one title
        // naming a kind is no lane beside an artist listened to.
        let family = taste_from(&Signals { families: [0.0, 0.0, 0.0, 0.9, -0.5, 0.0, 0.0], ..Default::default() });
        assert_eq!(family, [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        let titled = taste_from(&Signals { artists: vec![("A".into(), 1.0, Some(jazz))], titles: vec!["deep house mix".into(), "untitled".into()], ..Default::default() });
        assert!(titled[1] == 1.0 && titled[3] > 0.0 && titled[3] < 0.55, "{titled:?}");
        // Nowhere in working the taste out is YouTube asked.
        let dig = include_str!("dig.rs");
        let from = dig.find("\nfn listened() ->").unwrap();
        let listened = &dig[from..from + dig[from..].find("\n}\n").unwrap()];
        let from = dig.find("\nfn signals() ->").unwrap();
        let signals = &dig[from..from + dig[from..].find("\n}\n").unwrap()];
        for asking in ["youtube::", "artist_families(", "pool::scope"] {
            assert!(!listened.contains(asking) && !signals.contains(asking), "{asking}");
        }
    }

    /// "Your crates" before anything is known of the listener is a storefront: ten
    /// crates to start with under "Start digging", from around the world and of every
    /// kind, then the rest; no pile called "Somewhere else entirely" with nothing for it
    /// to be else than. With a lane, the three shelves as ever. Every crate is on one
    /// shelf, once; a saved one on none (it has its own, above).
    #[test]
    fn your_crates_start_as_a_storefront() {
        let all: Vec<&'static Crate> = CRATES.iter().collect();
        let starters: Vec<&Crate> = STARTERS.iter().map(|n| CRATES.iter().find(|c| c.name == *n).unwrap_or_else(|| panic!("{n} is no crate"))).collect();
        let distinct = |of: &dyn Fn(&Crate) -> u8| starters.iter().map(|c| of(c)).collect::<std::collections::HashSet<u8>>().len();
        assert_eq!((starters.len(), distinct(&|c| c.family)), (10, 7));
        assert!(distinct(&|c| c.region) >= 7 && starters.iter().any(|c| c.now) && starters.iter().filter(|c| !c.now).count() >= 8);
        let cold = storefront_of(Vec::new(), Vec::new(), all.clone(), &[]);
        assert!(cold.cold);
        assert_eq!(cold.shelves.iter().map(|(t, pile)| (*t, pile.len())).collect::<Vec<_>>(), [(START_DIGGING, 10), ("Round the world", CRATES.len() - 10)]);
        assert_eq!(cold.shelves[0].1.iter().map(|c| c.name).collect::<Vec<_>>(), STARTERS);
        let mut names: Vec<&str> = cold.shelves.iter().flat_map(|(_, pile)| pile.iter().map(|c| c.name)).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), CRATES.len());
        // One saved, one turned down (so in no pile): on no shelf.
        let fewer: Vec<&'static Crate> = all.iter().copied().filter(|c| c.name != "City pop").collect();
        let cold = storefront_of(Vec::new(), Vec::new(), fewer, &["Afrobeat".to_owned()]);
        assert_eq!(cold.shelves[0].1.len(), 8);
        assert!(!cold.shelves.iter().any(|(_, pile)| pile.iter().any(|c| c.name == "Afrobeat" || c.name == "City pop")));
        // A lane: the shelves as ever.
        let (lane, rest): (Vec<&'static Crate>, Vec<&'static Crate>) = all.iter().copied().partition(|c| c.family == 1);
        let (door, rest): (Vec<&'static Crate>, Vec<&'static Crate>) = rest.into_iter().partition(|c| c.family == 0);
        let warm = storefront_of(lane, door, rest, &[]);
        assert!(!warm.cold);
        assert_eq!(warm.shelves.iter().map(|(t, _)| *t).collect::<Vec<_>>(), ["In your lane", "Next door to what you play", "Somewhere else entirely"]);
        assert_eq!(warm.shelves.iter().map(|(_, pile)| pile.len()).sum::<usize>(), CRATES.len());
    }

    /// One song put up by two channels is dug up once: the same artist and title
    /// boiled down (`song_key`), whoever uploaded it.
    #[test]
    fn a_song_put_up_twice_is_dug_up_once() {
        let run = new_run();
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let up = |id: &str, name: &str, by: &str| (Track { uri: format!("youtube:{id}"), name: name.into(), artists: by.into(), duration_ms: 200_000, ..Default::default() }, 9_000u64);
            let found = vec![up("TwiceUp0001", "Orchestre Deux - Soleil 840", "Label Channel"), up("TwiceUp0002", "Orchestre Deux - Soleil 840 (Official Audio)", "Some Fan"), up("TwiceUp0003", "Orchestre Deux - Lune 840", "Another Fan"), up("TwiceUp0004", "Sans Tiret 840", "Uploader Four"), up("TwiceUp0005", "Sans Tiret 840", "Uploader Five")];
            let keys: Vec<String> = found.iter().map(|(t, _)| song_key(t)).collect();
            assert_eq!(keys[0], keys[1], "the fixture's two uploads are one song");
            let ranked = ranked_at(found, 0.6, 0);
            let ids: Vec<&str> = ranked.iter().map(|t| t.uri.trim_start_matches("youtube:")).collect();
            assert!(ids.contains(&"TwiceUp0001") && !ids.contains(&"TwiceUp0002"), "{ids:?}");
            assert!(ids.contains(&"TwiceUp0003"), "another song of theirs stays: {ids:?}");
            // Two uploads with the same bare title by different channels are two songs
            // as far as anyone can tell (their artists differ): both stay.
            assert_eq!(keys[3] == keys[4], !(ids.contains(&"TwiceUp0004") && ids.contains(&"TwiceUp0005")), "{ids:?} {keys:?}");
        });
    }

    /// The filters folded away say in a line what the dig is kept to, each row as it
    /// stands, and how many of them are set: the mode alone when none is.
    #[test]
    fn a_dig_s_filters_are_said_in_a_line() {
        let none = crate::discogs::Wanted::default();
        let f = Filter::default();
        assert_eq!(filter_said(&f, &none), "For You \u{b7} All sounds \u{b7} Everywhere \u{b7} Any time \u{b7} Anything");
        assert_eq!(filters_on(&f, &none), 0);
        let kept = Filter { mode: 0, sounds: 1 << 1, places: 1 << 5 | 1 << 8, eras: E70 | E80 | E90, depth: 1 };
        assert_eq!(filter_said(&kept, &none), "Shuffle \u{b7} Jazz \u{b7} Europe, North America \u{b7} 1970s, 1980s +1 \u{b7} Under 250K plays");
        assert_eq!(filters_on(&kept, &none), 4);
        // Trending is of today whatever time is chosen: it is neither said nor counted.
        let trending = Filter { mode: 2, eras: E70, ..kept };
        assert_eq!(filter_said(&trending, &none), "Trending \u{b7} Jazz \u{b7} Europe, North America \u{b7} Under 250K plays");
        assert_eq!(filters_on(&trending, &none), 3);
        let saved = Filter { mode: 3, ..kept };
        assert_eq!((filter_said(&saved, &none).as_str(), filters_on(&saved, &none)), ("Favorites \u{b7} What you saved while digging", 0));
        // Discogs has rows of its own.
        let discogs = Filter { mode: 4, ..kept };
        assert_eq!(filter_said(&discogs, &none), "Discogs \u{b7} Any genre \u{b7} Any country \u{b7} Any years \u{b7} Anything");
        let wanted = crate::discogs::Wanted { genre: "Jazz".into(), style: "Hard Bop".into(), country: " Japan ".into(), eras: E60, rarity: 2 };
        assert_eq!(filter_said(&discogs, &wanted), "Discogs \u{b7} Jazz: Hard Bop \u{b7} Japan \u{b7} Before 1970 \u{b7} Under 50 owners");
        assert_eq!((filters_on(&discogs, &none), filters_on(&discogs, &wanted)), (0, 5));
    }

    /// The place is called "Crates" wherever the listener reads its name: the top
    /// bar's pill, its shortcut, the tour. Its endless shuffle is the "Crate shuffle",
    /// on the tab "Shuffle". Nowhere is it "Dig" or "the Dig" any more (to dig is still
    /// what one does: "Dig again", "Keep digging", "Start digging").
    /// What it is called inside stays: the page `crates:dig`, the label "dig".
    #[test]
    fn the_place_is_called_crates_wherever_it_is_read() {
        assert_eq!((PLACE, SHUFFLE, SHUFFLE_TAB.0), ("Crates", "Crate shuffle", "Shuffle"));
        assert!(PLACE_HINT.starts_with("Crates: ") && all_card().name == PLACE);
        let views = include_str!("views.rs");
        let (main, keys, tour) = (include_str!("main.rs"), include_str!("keys.rs"), include_str!("tour.rs"));
        assert!(views.contains("(3, crate::dig::PLACE, crate::dig::PLACE_HINT)"), "the top bar's pill");
        assert!(views.contains("\"dig\" => crate::dig::PLACE.to_owned(),"), "the line over the shuffle's title");
        assert!(views.contains("crate::dig::SHUFFLE_TAB.0, crate::dig::SHUFFLE_TAB.1, crate::dig::SHUFFLE_TAB.2, \"crates:dig\""), "the first tab");
        assert_eq!(main.matches("label: \"dig\", title: dig::SHUFFLE.into()").count(), 3, "the shuffle's page, each way it is made");
        assert!(keys.contains("s(Act::Dig, Key::D, Held::Nothing, \"D\", crate::dig::PLACE,"));
        assert!(tour.contains("\"Crates are scenes of lesser-known music"));
        // No name of it as "Dig" is left in what is shown. (Built here so that this
        // test's own words are not what it finds.)
        for (name, src) in [("views.rs", views), ("main.rs", main), ("keys.rs", keys), ("tour.rs", tour), ("settings.rs", include_str!("settings.rs")), ("dig.rs", &include_str!("dig.rs")[..include_str!("dig.rs").find("\n#[cfg(test)]").unwrap()])] {
            for said in [format!("\"{}\"", "Dig"), format!("\"{}:", "Dig"), format!("\"{} is", "Dig"), format!("{} Dig's", "The"), format!("title: \"{}\"", "Dig")] {
                assert!(!src.contains(&said), "{name} still says {said}");
            }
        }
        for (label, online) in [("dig", true), ("dig", false), ("crate", true), ("crate", false)] {
            let (head, line, _) = nothing_dug(label, 0, online).unwrap();
            assert!(!head.contains("Dig") && !line.contains("Dig"), "{head} {line}");
        }
    }

    /// Every crate and scene has a name of its own: a crate is found by its name
    /// (`by_name`), so a scene named as an old crate opened that crate instead.
    #[test]
    fn crates_and_scenes_have_names_of_their_own() {
        let mut names: Vec<&str> = CRATES.iter().map(|c| c.name).collect();
        names.sort();
        let twice: Vec<&&str> = names.windows(2).filter(|w| w[0] == w[1]).map(|w| &w[0]).collect();
        assert!(twice.is_empty(), "{twice:?}");
        // Two scenes were there twice, as an old crate and as a scene of today asking
        // YouTube for the same records: each is one now, and found by the name it had.
        for (was, is) in RENAMED {
            assert!(!names.contains(&was) && names.contains(&is), "{was} -> {is}");
            assert_eq!(by_name(was).map(|c| c.name), Some(is));
        }
        assert!(by_name("Amapiano").is_some_and(|c| c.now) && by_name("Desert blues").is_some_and(|c| c.now && c.query.contains("tishoumaren")));
        let mut asks: Vec<&str> = CRATES.iter().map(|c| c.query).collect();
        asks.sort();
        let twice: Vec<&&str> = asks.windows(2).filter(|w| w[0] == w[1]).map(|w| &w[0]).collect();
        assert!(twice.is_empty(), "asked for twice: {twice:?}");
    }

    /// A playlist with a cover of its own whose browse fails (its first video unknown)
    /// is unchecked, so shown: only one YouTube said isn't music is left out.
    #[test]
    fn a_list_that_could_not_be_browsed_is_shown() {
        fn no_browse(url: &str, body: Option<&Value>) -> Option<Value> {
            if url.contains("/browse") { None } else { fixture(url, body) }
        }
        with_fixtures(|| {
            *crate::youtube::ANSWERS.lock().unwrap() = Some(no_browse);
            let q = "unbrowsable lists test";
            let (_, lists) = counted(new_run(), "home", || crate::youtube::playlists(q));
            let music = |id: &str| !id.ends_with(['d', 'e', 'f']);
            // Bare topics have no list with a video's cover: pick one that has.
            let bare = hash(q) % 5 == 0;
            let wanted: Vec<String> = (0..14).filter(|&i| i % 2 == 1 || bare || music(&video(q, i))).map(|i| format!("{q} list {i}")).collect();
            assert_eq!(lists.iter().map(|l| l.name.clone()).collect::<Vec<_>>(), wanted);
        });
    }

    /// A returning listener's profile, for run `run`: 30 minutes and more of each of
    /// three artists heard lately (as `heard_artists` wants), where they are from
    /// already worked out today (MusicBrainz is never asked here), and the taste worked
    /// out `taste_days_ago` days ago.
    fn returning(run: u64, taste_days_ago: u64) {
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let mut log = String::new();
            for (i, artist) in ["Burna Boy", "Tems", "Rema"].iter().enumerate() {
                for n in 0..10 {
                    let play = crate::stats::Play { at: 1_700_000_000 + (i * 10 + n) as u64 * 300, ms: 200_000, uri: format!("youtube:{}", video(artist, n)), name: format!("{artist} song {n}"), artist: artist.to_string(), album: String::new(), art: None, dur: 200_000, ..Default::default() };
                    log.push_str(&serde_json::to_string(&play).unwrap());
                    log.push('\n');
                }
            }
            std::fs::write(crate::stats::file_for_tests(), log).unwrap();
            std::fs::write(profile_file("places.json"), serde_json::to_vec(&(day(), 2u8, [0.0f32; 10])).unwrap()).unwrap();
            let _ = std::fs::remove_file(profile_file("taste.json"));
            let _ = std::fs::remove_file(crate::taste::taste_file());
            if taste_days_ago > 0 {
                let mut was = [0.0f32; 7];
                was[1] = 1.0;
                std::fs::write(profile_file("taste.json"), serde_json::to_vec(&(day() - taste_days_ago, 2u8, was)).unwrap()).unwrap();
            }
            crate::taste::invalidate_cache();
        });
    }

    /// Home on a returning listener's profile, with history: working out their taste
    /// asks nobody anything (it asked YouTube one playlist search per artist heard, once
    /// a day; it is told from the profile alone now, see `listened`), so choosing Home's
    /// crates asks nothing either, shown or not, and whatever day the taste kept is of.
    #[test]
    fn a_returning_listener_s_home_asks_for_their_taste_once_a_day_and_only_when_shown() {
        with_fixtures(|| {
            let run = new_run();
            returning(run, 0);
            let (asked, weights) = counted(run, "home", taste);
            let (fresh, _) = counted(run, "home", home_opens);
            let (again, _) = counted(run, "home", home_opens);
            println!("taste {asked:?} {weights:?}\nfresh {} {fresh:?}\nagain {again:?}", total(&fresh));
            assert_eq!(total(&asked), 0, "{asked:?}");
            let [scene, a_crate] = rows_ask_at_most(run);
            assert!(total(&fresh) <= HOME_ASKS_FIRST + scene + a_crate, "{fresh:?}");
            assert_eq!(total(&again), 0, "{again:?}");
            // Yesterday's taste kept: nothing asked to choose Home's crates, made in the
            // background or opened; and with nothing in the profile saying a kind of
            // music (three artists no genre is kept of), what was kept stands.
            let stale = new_run();
            returning(stale, 1);
            let (quiet, _) = counted(stale, "home", || (home_cards_now(true), home_cards_now(false), home_crates(true)));
            assert_eq!(total(&quiet), 0, "{quiet:?}");
            let (shown, kept) = counted(stale, "home", || {
                (home_cards_now(true), home_cards_now(false));
                taste()
            });
            assert_eq!(total(&shown), 0, "{shown:?}");
            assert_eq!(kept, [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        });
    }

    /// A returning listener (history, and their taste worked out today) opening Home,
    /// its shelves from the artists heard, the Dig, and then a long list of songs not
    /// known yet (a radio's or a search's): everything that isn't the song playing asks
    /// the hour's player checks from the first forty only, and lets what they don't
    /// reach through (beta.8's rule). The last twenty stay whole for the songs played,
    /// four a song, so five songs still get theirs; and the hour is never overspent.
    #[test]
    fn a_returning_listener_s_home_dig_and_radio_leave_the_songs_checks() {
        use crate::youtube::{CHECKS_A_SONG, CHECKS_KEPT_FOR_SONGS, Spend, checks_left_for, checks_used, player_check_for};
        const HOUR: usize = 60;
        with_fixtures(|| {
            let run = new_run();
            returning(run, 0);
            // Home's shelves start from songs heard: the profile's own plays.
            let seeds: Vec<Track> = ["Burna Boy", "Tems", "Rema"].iter().flat_map(|a| (0..2).map(move |n| Track { uri: format!("youtube:{}", video(a, n)), name: format!("{a} song {n}"), artists: a.to_string(), ..Default::default() })).collect();
            counted(run, "home", || {
                taste();
                home_opens();
                crate::youtube::home_shelves(&seeds);
            });
            counted(run, "dig.ahead", || from_crates(&Filter::default(), &[], &|| true, &mut |_| {}));
            let after_home = checks_used();
            assert!(after_home <= HOUR - CHECKS_KEPT_FOR_SONGS, "Home and the Dig took {after_home}");
            // A radio's worth of songs never asked about: more than the checks left.
            let fresh: Vec<Track> = (0..HOUR).map(|i| Track { uri: format!("youtube:{}", video("returning radio", i)), ..Default::default() }).collect();
            let wanted = fresh.iter().filter(|t| !t.uri.ends_with(['d', 'e', 'f'])).count();
            let (_, shown) = counted(run, "radio", || crate::youtube::music_only(fresh.clone()));
            let asked = checks_used() - after_home;
            assert_eq!(checks_used(), HOUR - CHECKS_KEPT_FOR_SONGS, "the filter stops at the songs' twenty");
            assert_eq!(checks_left_for(Spend::Listed), 0);
            // Only what was asked and said not to be music is left out.
            let said_no = fresh[..asked].iter().filter(|t| t.uri.ends_with(['d', 'e', 'f'])).count();
            assert_eq!(shown.len(), fresh.len() - said_no);
            assert!(shown.len() >= wanted);
            // Every song played after still has its four, and no more.
            for n in 0..CHECKS_KEPT_FOR_SONGS / CHECKS_A_SONG {
                let song = format!("youtube:{}", video("returning played", n));
                assert_eq!(checks_left_for(Spend::Playing(&song)), CHECKS_A_SONG, "song {n}");
                for _ in 0..CHECKS_A_SONG {
                    assert!(player_check_for(Spend::Playing(&song)).is_some(), "song {n}");
                }
                assert!(player_check_for(Spend::Playing(&song)).is_none(), "song {n} past its four");
            }
            assert_eq!(checks_used(), HOUR);
            let one_more = format!("youtube:{}", video("returning played", 99));
            assert!(player_check_for(Spend::Playing(&one_more)).is_none(), "the hour is spent");
            assert_eq!(checks_used(), HOUR);
        });
    }

    /// What the music filter lets through is the same whoever asks and however often:
    /// a crate's playlists are those whose cover (or, with a cover of their own, first)
    /// video YouTube files as music, as in beta.8; and a crate's songs and cards come
    /// out the same asked again (from what was kept) as asked the first time.
    #[test]
    fn the_lists_and_songs_shown_are_the_fixtures_music_asked_once_or_again() {
        with_fixtures(|| {
            let run = new_run();
            let cr = &CRATES[3];
            let (_, first) = counted(run, "home", || (crate::youtube::playlists(cr.query), gems(cr, 16), covered(vec![cr])));
            let (_, again) = counted(run, "home", || (crate::youtube::playlists(cr.query), gems(cr, 16), covered(vec![cr])));
            let music = |id: &str| !id.ends_with(['d', 'e', 'f']);
            let wanted: Vec<String> = (0..14)
                .filter(|&i| {
                    let list = format!("PL{:016x}", hash(&format!("{}#{i}", cr.query)));
                    music(&if i % 2 == 0 { video(cr.query, i) } else { video(&format!("VL{list}"), 0) })
                })
                .map(|i| format!("{} list {i}", cr.query))
                .collect();
            let names = |lists: &[crate::api::Card]| lists.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
            assert_eq!(names(&first.0), wanted);
            assert_eq!(names(&again.0), wanted);
            let uris = |songs: &[Track]| songs.iter().map(|t| t.uri.clone()).collect::<Vec<_>>();
            assert!(!first.1.is_empty());
            assert_eq!(uris(&first.1), uris(&again.1));
            assert_eq!(first.2.iter().map(|c| c.art.clone()).collect::<Vec<_>>(), again.2.iter().map(|c| c.art.clone()).collect::<Vec<_>>());
        });
    }

    /// An hour of listening with Home not showing (minimised, the mini player, another
    /// page): a song every four minutes makes Home again from what is on this PC, but
    /// its rows that ask YouTube stand as made when Home was opened. Showing, they are
    /// made again once the half hour is up, not for every song.
    #[test]
    fn an_hour_of_listening_asks_youtube_nothing_for_home_unless_it_shows() {
        with_fixtures(|| {
            let run = new_run();
            let rows: Asked<()> = Asked::new();
            let start = crate::now_secs();
            let (opened, _) = counted(run, "home", || rows.get_at(start, true, |_| false, home_opens));
            assert!(total(&opened) > 0);
            let mut made = 0;
            let (hour, _) = counted(new_run(), "home", || {
                for song in 1..=15 {
                    rows.get_at(start + song * 240, false, |_| false, || {
                        made += 1;
                        home_opens()
                    });
                }
            });
            assert_eq!((made, total(&hour)), (0, 0), "{hour:?}");
            // Showing the whole hour: made again once, when the half hour was up.
            let mut made = Vec::new();
            for song in 1..=15 {
                rows.get_at(start + song * 240, true, |_| false, || made.push(song));
            }
            assert_eq!(made, [8]);
            // Rows that came back empty (offline) are made again at the next chance.
            let empty: Asked<()> = Asked::new();
            let mut tries = 0;
            for song in 0..3 {
                empty.get_at(start + song * 240, true, |_| true, || tries += 1);
            }
            assert_eq!(tries, 3);
            assert!(empty.get_at(start, false, |_| true, || unreachable!()).is_some());
        });
    }
}
