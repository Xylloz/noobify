# speed_profile.py: the lived-in profile the site's speed and video clips are filmed in
# ("rae", a long-time listener, signed out of Spotify as most are): Liked Songs in the
# thousands, about twenty playlists, followed artists, a play history over a year
# and a half, songs saved for offline in the song bank, long mixes from YouTube and
# SoundCloud with their chapters, and three albums of music files on the PC.
#
#   python3 speed_profile.py <a noobify profile to borrow from> <meta dir> <out dir>
#
# Every song, video and mix is real and well known. Their names, ids and covers come
# from a noobify profile that has them (read only; only songs picked here and, out of
# sight, enough others for the counts are taken), and the mixes' and videos' names and
# chapters from <meta dir>, what yt-dlp said of them once (lofi.json, fred.json,
# bc.json, cox.json, yt-videos.tsv). No recordings are copied: the saved songs and the music
# files are made here, a soft tone of each song's length (the clips are silent), the
# files tagged with their albums' names and covers.
#
# <out dir>/seed is the profile (Roaming, Local); <out dir>/music the albums; print()
# says what the run that drops the albums in needs (see the clips' scripts).
import json, os, random, re, shutil, subprocess, sys, time

SRC, META, OUT = sys.argv[1], sys.argv[2], sys.argv[3]
PROF = f'{OUT}/seed/Roaming/noobify'
MUSIC = f'{OUT}/music'
NOW = int(time.time())
DAY = 86400
r = random.Random(7)


def fnv(s):
    h = 0xcbf29ce484222325
    for b in s.encode():
        h = ((h ^ b) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return f'{h:016x}'


def load(name, default):
    try:
        return json.load(open(f'{SRC}/{name}', encoding='utf-8'))
    except FileNotFoundError:
        return default


# Every song the borrowed profile knows, by uri.
known = {}


def walk(o):
    if isinstance(o, dict):
        u = o.get('uri')
        if isinstance(u, str) and 'name' in o and 'artists' in o and o.get('name'):
            if u not in known or (o.get('art_big') and not known[u].get('art_big')):
                known[u] = o
        for v in o.values():
            walk(v)
    elif isinstance(o, list):
        for v in o:
            walk(v)


for f in ['spotify-songs.json', 'playlist-extras.json', 'history.json', 'youtube.json']:
    walk(load(f, {}))

ART = set(os.listdir(f'{SRC}/art'))  # the covers the borrowed profile has, read once
SP = [('ab67616d0000b273', 640), ('ab67616d00001e02', 300), ('ab67616d00004851', 64)]


def cover(t):
    """The song's cover as the borrowed profile has it on disk: the address, biggest first."""
    urls = [u for u in (t.get('art_big'), t.get('art')) if u]
    for u in list(urls):
        for mark, _ in SP:
            if mark in u:
                urls = [u.replace(mark, m) for m, _ in SP] + urls
    for u in urls:
        if fnv(u) in ART:
            return u
    return None


def record(t):
    return t['uri'].startswith('spotify:track:') or t['uri'].startswith('deezer:')


pool = [t for t in known.values() if record(t) and t.get('duration_ms', 0) > 30000]


def find(name, artist):
    """A record by its title and lead artist (the start of each), with its cover."""
    name, artist = name.lower(), artist.lower()
    hits = [t for t in pool if t['name'].lower().startswith(name) and t['artists'].lower().startswith(artist)]
    # The catalogue's record first: a Spotify song needs a Spotify sign-in to play.
    hits.sort(key=lambda t: (cover(t) is None, not t['uri'].startswith('deezer:'), len(t['name'])))
    return hits[0] if hits else None


def song(t, added=0):
    art = cover(t)
    keys = ['uri', 'name', 'artists', 'artist_id', 'credits', 'uploader', 'channel', 'album', 'album_id', 'duration_ms']
    out = {k: t.get(k, '' if k != 'credits' else []) for k in keys}
    out['credits'] = t.get('credits') or []
    out.update(art=art, art_big=art, added_at=added)
    return out


missing = []


def picks(rows):
    out = []
    for name, artist in rows:
        t = find(name, artist)
        if t is None:
            missing.append(f'{name} / {artist}')
        elif not any(o['uri'] == t['uri'] for o in out):
            out.append(t)
    return out


# --- What rae plays most: the songs seen in the clips. ----------------------------
FAVOURITES = picks([
    ('Nights', 'Frank Ocean'), ('Flashing Lights', 'Kanye West'), ('Passionfruit', 'Drake'), ('HIGHEST IN THE ROOM', 'Travis Scott'),
    ('Bad Habit', 'Steve Lacy'), ('EARFQUAKE', 'Tyler'), ('Money Trees', 'Kendrick Lamar'), ('See You Again (feat. Kali', 'Tyler'),
    ('Pink + White', 'Frank Ocean'), ('Feel Good Inc', 'Gorillaz'), ('Say So', 'Doja Cat'), ('Life Is Good', 'Future'),
    ('Ivy', 'Frank Ocean'), ('Self Care', 'Mac Miller'), ('Good News', 'Mac Miller'), ('Electric Relaxation', 'A Tribe Called Quest'),
    ('Ms. Jackson', 'Outkast'), ('Hey Ya', 'Outkast'), ('Juicy', 'The Notorious'), ('Alright', 'Kendrick Lamar'),
    ('Antidote', 'Travis Scott'), ('White Ferrari', 'Frank Ocean'), ('Superstition', 'Stevie Wonder'), ('Sir Duke', 'Stevie Wonder'),
    ('Come Together', 'The Beatles'), ('All Of The Lights', 'Kanye West'), ('Better Things', 'A$AP Rocky'), ('Static', 'Steve Lacy'),
    ('ATM', 'Don Toliver'), ('Fair Trade', 'Drake'), ('Japanese Denim', 'Daniel Caesar'), ('On & On', 'Erykah Badu'),
    ('Sunflower', 'Rex Orange County'), ('Blue World', 'Mac Miller'), ('Thinkin Bout You', 'Frank Ocean'), ('HUMBLE.', 'Kendrick Lamar'),
    ('Seigfried', 'Frank Ocean'), ('Boredom', 'Tyler'), ('Champion', 'Kanye West'), ('Can I Kick It', 'A Tribe Called Quest'),
    ('Mercury', 'Steve Lacy'), ('On Melancholy Hill', 'Gorillaz'), ('Pyramids', 'Frank Ocean'), ('family ties', 'Baby Keem'),
    ('Sunshine', 'Steve Lacy'), ('Novacane', 'Frank Ocean'), ('LVL', 'A$AP Rocky'), ('Swimming Pools', 'Kendrick Lamar'),
])

# Official videos, as YouTube has them (yt-dlp's names and lengths), and their channels.
VIDEOS = []
for line in open(f'{META}/yt-videos.tsv', encoding='utf-8'):
    vid, title, secs, channel = line.rstrip('\n').split('\t')
    art = f'https://i.ytimg.com/vi/{vid}/mqdefault.jpg'
    VIDEOS.append({'uri': f'youtube:{vid}', 'name': title, 'artists': channel, 'artist_id': '', 'credits': [], 'uploader': '', 'channel': '', 'album': 'YouTube', 'album_id': '', 'art': art, 'art_big': art, 'duration_ms': int(float(secs)) * 1000, 'added_at': 0})
humble = known.get('youtube:tvTRZJ-4EyI')
if humble:
    VIDEOS.append(song(humble))

# The long mixes: YouTube's Lofi Girl, and SoundCloud's.
lofi = json.load(open(f'{META}/lofi.json', encoding='utf-8'))
fred = json.load(open(f'{META}/fred.json', encoding='utf-8'))
sc = {e['id']: e for e in (json.load(open(f'{META}/{n}.json', encoding='utf-8')) for n in ('bc', 'cox'))}


def sc_art(url, size):
    return re.sub(r'-(original|large|t\d+x\d+)\.(jpg|png)$', f'-t{size}x{size}.jpg', url or '') or None


def sc_mix(e, title, artist):
    return {'uri': f"soundcloud:{e['id']}", 'name': title, 'artists': artist, 'artist_id': '', 'credits': [], 'uploader': '', 'channel': e.get('uploader_url') or '', 'album': 'SoundCloud', 'album_id': '',
            'art': sc_art(e.get('thumbnail'), 300), 'art_big': sc_art(e.get('thumbnail'), 500), 'duration_ms': int(e['duration'] * 1000), 'added_at': 0}


LOFI = {'uri': f"youtube:{lofi['id']}", 'name': lofi['title'], 'artists': lofi.get('channel') or 'Lofi Girl', 'artist_id': '', 'credits': [], 'uploader': '', 'channel': lofi.get('channel_url') or '', 'album': 'YouTube', 'album_id': '',
        'art': f"https://i.ytimg.com/vi/{lofi['id']}/mqdefault.jpg", 'art_big': f"https://i.ytimg.com/vi/{lofi['id']}/mqdefault.jpg", 'duration_ms': int(lofi['duration']) * 1000, 'added_at': 0}
FRED = sc_mix(fred, fred['title'], fred.get('uploader') or 'Boiler Room')
BLACK_COFFEE = sc_mix(sc['2115880308'], sc['2115880308']['title'], sc['2115880308'].get('uploader') or '')
CARL_COX = sc_mix(sc['2183375479'], sc['2183375479']['title'], sc['2183375479'].get('uploader') or '')
MIXES = [BLACK_COFFEE, LOFI, FRED, CARL_COX]


def chapters_in(desc):
    """Chapters from a description's "00:00:00 Artist - Title" lines, as noobify reads them."""
    out = []
    for line in desc.splitlines():
        m = re.match(r'\s*(?:(\d+):)?(\d{1,2}):(\d{2})\s+(.*\S)?', line)
        if m:
            ms = ((int(m.group(1) or 0) * 60 + int(m.group(2))) * 60 + int(m.group(3))) * 1000
            title = re.sub(r'^\d+\.\s*', '', (m.group(4) or '').strip())
            out.append([ms, title or 'Intro'])
    return out


CHAPTERS = {
    LOFI['uri']: [[int(c['start_time'] * 1000), c['title']] for c in lofi.get('chapters') or []],
    BLACK_COFFEE['uri']: chapters_in(sc['2115880308'].get('description') or ''),
    CARL_COX['uri']: chapters_in(sc['2183375479'].get('description') or ''),
}

# --- Playlists, by name: what each holds. ------------------------------------------
by_artist = {}
for t in pool:
    by_artist.setdefault(t['artists'].split(',')[0].strip().lower(), []).append(t)


def of(*artists, n=999):
    out = []
    for a in artists:
        out += [t for t in by_artist.get(a.lower(), []) if cover(t)]
    seen, uniq = set(), []
    for t in out:
        k = (t['name'].lower(), t['artists'].split(',')[0].lower())
        if k not in seen:
            seen.add(k)
            uniq.append(t)
    r.shuffle(uniq)
    return uniq[:n]


everything = [t for t in pool if cover(t)]
r.shuffle(everything)
LISTS = [
    ('on repeat', sorted(FAVOURITES, key=lambda t: not t['uri'].startswith('deezer:'))),
    ('everything', everything[:1264]),
    ('late night drives', of('Frank Ocean', 'Daniel Caesar', 'Steve Lacy', 'Brent Faiyaz', 'PARTYNEXTDOOR', 'The Weeknd', 'Kali Uchis', 'Drake', n=74)),
    ('gym', of('Travis Scott', 'Playboi Carti', 'Kanye West', 'Future', 'Lil Uzi Vert', 'Metro Boomin', 'Don Toliver', 'Gunna', n=118)),
    ('sunday morning', of('Stevie Wonder', 'Erykah Badu', 'The Beatles', 'Earth, Wind & Fire', 'Rex Orange County', 'Gorillaz', n=61)),
    ('throwbacks', of('Outkast', 'The Notorious B.I.G.', 'Nas', 'A Tribe Called Quest', 'Wu-Tang Clan', 'De La Soul', 'Gang Starr', 'Ms. Lauryn Hill', n=97)),
    ('mixes', MIXES),
    # The record the video clip opens (not saved: its audio and video come as it plays).
    ('videos', [song(find('See You Again', 'Wiz Khalifa'))] + VIDEOS),
    ('rainy days', of('Frank Ocean', 'Mac Miller', 'Rex Orange County', 'Steve Lacy', 'Joji', 'Daniel Caesar', n=42)),
    ('kendrick', of('Kendrick Lamar', n=49)),
    ('frank', of('Frank Ocean', n=17)),
    ('ye', of('Kanye West', n=88)),
    ("summer '24", of('Don Toliver', 'Travis Scott', 'Baby Keem', 'Future', 'Drake', 'A$AP Rocky', n=55)),
    ('focus', [LOFI] + of('MF DOOM', 'Madvillain', 'J Dilla', 'Flying Lotus', 'DOMi & JD BECK', n=38)),
    ('pregame', of('Travis Scott', 'Drake', 'Kanye West', 'A$AP Rocky', '21 Savage', n=64)),
    ('beatles for mum', of('The Beatles', n=50)),
    ('2016', of('Kanye West', 'Frank Ocean', 'Travis Scott', 'Drake', 'Childish Gambino', n=46)),
    ('car', of('Tyler', 'A$AP Rocky', 'Denzel Curry', 'JID', 'Baby Keem', n=83)),
    ('flower boy era', of('Tyler', n=60)),
]

# --- Liked Songs: newest first, what's seen at the top, then years of them. -------------
top = FAVOURITES[:14] + VIDEOS[:3] + [BLACK_COFFEE, FRED] + FAVOURITES[14:30]
r.shuffle(top)
# The catalogue's records liked lately on top: what's played in the clips (a song from
# Spotify's catalogue needs a Spotify sign-in to play, and rae is signed out).
top.sort(key=lambda t: not t['uri'].startswith('deezer:'))
liked = []
seen = set()
for t in top + everything:
    if t['uri'] not in seen:
        seen.add(t['uri'])
        liked.append(t)
liked_at = []
at = NOW - 3 * 3600
for i, t in enumerate(liked):
    liked_at.append(at)
    at -= int(3600 * (2 + r.random() * 9 if i < 40 else 4 + r.random() * 14))

# --- The profile's files. -----------------------------------------------------------
if os.path.exists(f'{OUT}/seed'):
    shutil.rmtree(f'{OUT}/seed')
os.makedirs(f'{PROF}/songbank')
os.makedirs(f'{PROF}/art')
os.makedirs(f'{OUT}/seed/Local')


def dump(name, value):
    with open(f'{PROF}/{name}', 'w', encoding='utf-8') as f:
        json.dump(value, f, ensure_ascii=False)


version = re.search(r'^version\s*=\s*"([^"]+)"', open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'Cargo.toml')).read(), re.M).group(1)
dump('config.json', {'youtube_only': True, 'tour_seen': True, 'seen_version': version, 'profile_name': 'rae', 'theme': 5, 'volume': 0.7,
                     'lyrics': True, 'video': True, 'update_auto': False, 'discord': False, 'scrobble': False, 'reactions': True, 'autoplay': True})
open(f'{PROF}/tools-checked', 'w').close()

saved = [song(t, liked_at[i]) for i, t in enumerate(liked)]
dump('youtube.json', saved)
dump('liked-times.json', {s['uri']: s['added_at'] for s in saved})

lists, extras = [], {}
made = NOW - 540 * DAY
for i, (name, songs) in enumerate(LISTS):
    pid = f'own:{(made + i * 23 * DAY) * 1000 + r.randint(0, 999)}'
    lists.append([pid, name])
    start = made + i * 23 * DAY
    span = max(1, NOW - start)
    extras[pid] = [song(t, start + int(span * k / max(1, len(songs)))) if 'added_at' in t and t is not None and not t['uri'].startswith(('youtube:', 'soundcloud:')) else dict(t, added_at=start + int(span * k / max(1, len(songs)))) for k, t in enumerate(songs)]
lists.reverse()  # newest first
ids = {name: pid for pid, name in lists}

# Followed artists: their pages' pictures, as the borrowed profile kept them.
artists = []
for f in sorted(os.listdir(f'{SRC}/pages')):
    if not f.startswith('artist-'):
        continue
    page = json.load(open(f'{SRC}/pages/{f}', encoding='utf-8'))
    want = ['Frank Ocean', 'Kendrick Lamar', 'Outkast', 'A$AP Rocky', 'Don Toliver', 'Kanye West', 'Gorillaz', 'A Tribe Called Quest', 'Daniel Caesar', 'Baby Keem', 'The Notorious B.I.G.', 'Wu-Tang Clan', '21 Savage', 'Mos Def', 'Freddie Gibbs']
    a = page.get('art')
    if page.get('title') in want and a and fnv(a) in ART and not any(c['name'] == page['title'] for c in artists):
        aid = f[len('artist-'):-5]
        aid = aid.replace('deezer', 'deezer:') if aid.startswith('deezer') else aid
        artists.append({'id': aid, 'name': page['title'], 'sub': 'Artist', 'art': a, 'date': '', 'by': [], 'added': NOW - r.randint(20, 500) * DAY})
artists.sort(key=lambda c: -c['added'])
dump('library.json', {'lists': lists, 'names': {}, 'dropped': {}, 'unliked': [], 'artists': artists, 'covers': {}})
dump('playlist-extras.json', extras)

# Played from: when each list was last played from (Your Library's Recently played).
played = {ids['on repeat']: NOW - 600, 'liked': NOW - 3 * 3600, ids['mixes']: NOW - DAY, ids['late night drives']: NOW - 2 * DAY, ids['gym']: NOW - 3 * DAY,
          ids['everything']: NOW - 4 * DAY, ids['focus']: NOW - 5 * DAY, ids['videos']: NOW - 6 * DAY, ids['throwbacks']: NOW - 8 * DAY}
dump('library-played.json', played)

# --- A year and a half of listening: the play log (stats) and the history (Recent). -
weights = [(t, 9) for t in FAVOURITES[:16]] + [(t, 4) for t in FAVOURITES[16:]] + [(t, 2) for t in VIDEOS] + [(t, 1) for t in MIXES] + [(t, 1) for t in everything[:400]]
bag = [t for t, w in weights for _ in range(w)]
plays = []
day = NOW - 540 * DAY
while day < NOW - DAY:
    n = int(r.gauss(26, 10))
    hour = day - day % DAY + int(DAY * (0.35 + r.random() * 0.25))
    for _ in range(max(0, n)):
        t = r.choice(bag)
        dur = t.get('duration_ms') or 200000
        ms = dur if r.random() < 0.8 else int(dur * r.uniform(0.15, 0.7))
        if dur > 1800000:
            ms = int(dur * r.uniform(0.2, 0.6))
        hour += ms // 1000 + r.randint(0, 40)
        art = t.get('art_big') if not record(t) else cover(t)
        plays.append({'at': hour, 'ms': ms, 'uri': t['uri'], 'name': t['name'], 'artist': t['artists'], 'album': t.get('album', ''), 'art': art, 'dur': dur})
    day += DAY
with open(f'{PROF}/plays.jsonl', 'w', encoding='utf-8') as f:
    for p in plays:
        f.write(json.dumps(p, ensure_ascii=False) + '\n')

# The history: the last 600 songs, newest first, each from the list it was played from.
def card(pid, name):
    first = next((x.get('art') for x in extras[pid] if x.get('art')), None)
    return {'id': pid, 'name': name, 'sub': 'Playlist', 'art': first, 'date': '', 'by': [], 'added': 0}


history = []
for p in reversed(plays[-600:]):
    t = next((s for s in FAVOURITES + VIDEOS + MIXES if s['uri'] == p['uri']), None) or next((s for s in everything if s['uri'] == p['uri']), None)
    if not t:
        continue
    heard = song(t) if record(t) else dict(t)
    src = 'on repeat' if t in FAVOURITES else 'mixes' if t in MIXES else 'videos' if t in VIDEOS else 'everything'
    heard['from'] = {'kind': 'Playlist', 'card': card(ids[src], src)}
    history.append([p['at'], heard])
dump('history.json', history)

# --- Covers: each the borrowed profile has, under the same address. ---------------
copied = 0
urls = set()
for s in saved + [x for l in extras.values() for x in l] + [h[1] for h in history]:
    for k in ('art', 'art_big'):
        if s.get(k):
            urls.add(s[k])
urls |= {a['art'] for a in artists}
for u in urls:
    src = f'{SRC}/art/{fnv(u)}'
    if fnv(u) in ART:
        shutil.copy(src, f'{PROF}/art/{fnv(u)}')
        copied += 1

# --- Saved for offline: the songs of "on repeat" and the mixes, made here. ---------
loops = {}


def tone(path, secs, f0, fmt):
    """A soft chord of the song's length: what a saved song or music file plays here. Made
    as a loop of a few bars once per chord and tempo, then repeated to length."""
    b = 60 / r.choice([84, 92, 98, 104])
    if (f0, b) not in loops:
        expr = (f"0.07*sin(2*PI*{f0}*t)*(0.6+0.4*sin(2*PI*t/{b * 8:.4f}))+0.05*sin(2*PI*{f0 * 1.25:.2f}*t)"
                f"+0.05*sin(2*PI*{f0 * 1.5:.2f}*t)*(0.5+0.5*sin(2*PI*t/{b * 4:.4f}))+0.12*exp(-mod(t,{b:.4f})*9)*sin(2*PI*55*t)")
        os.makedirs(f'{OUT}/loops', exist_ok=True)
        loops[(f0, b)] = f'{OUT}/loops/{len(loops)}.wav'
        subprocess.run(['ffmpeg', '-nostdin', '-v', 'error', '-y', '-f', 'lavfi', '-i', f"aevalsrc='{expr}|{expr}':s=48000:d={b * 16:.4f}", '-c:a', 'pcm_s16le', loops[(f0, b)]], check=True)
    args = ['ffmpeg', '-nostdin', '-v', 'error', '-y', '-stream_loop', '-1', '-i', loops[(f0, b)], '-t', f'{secs:.3f}'] + fmt + [path]
    subprocess.run(args, check=True)


bank = f'{PROF}/songbank'
banked = []
for t in FAVOURITES:
    key = ('sp-' if t['uri'].startswith('spotify:') else 'dz-') + t['uri'].split(':')[-1]
    tone(f'{bank}/{key}.audio', t['duration_ms'] / 1000, r.choice([196, 220, 246.9, 174.6, 261.6]), ['-c:a', 'libopus', '-b:a', '24k', '-f', 'webm'])
    open(f'{bank}/{key}.ok', 'w').close()
    # Which upload its audio came from, as noobify matched it (lyrics are kept by it).
    for ext in ('id', 'q'):
        if os.path.exists(f'{SRC}/songbank/{key}.{ext}'):
            shutil.copy(f'{SRC}/songbank/{key}.{ext}', f'{bank}/{key}.{ext}')
    mid = open(f'{bank}/{key}.id').read().split()[0] if os.path.exists(f'{bank}/{key}.id') else ''
    lyr = f"{SRC}/lyrics/{fnv(t['uri'] + ' ' + mid)}.json"
    if os.path.exists(lyr):
        os.makedirs(f'{PROF}/lyrics', exist_ok=True)
        shutil.copy(lyr, f"{PROF}/lyrics/{fnv(t['uri'] + ' ' + mid)}.json")
    banked.append(t['name'])
for m in MIXES[:2]:
    key = re.sub(r'[^A-Za-z0-9_-]', '', m['uri'].replace('youtube:', ''))
    tone(f'{bank}/{key}.audio', m['duration_ms'] / 1000, 196, ['-c:a', 'libopus', '-b:a', '12k', '-ac', '1', '-f', 'webm'])
    open(f'{bank}/{key}.ok', 'w').close()
    banked.append(m['name'])
for uri, ch in CHAPTERS.items():
    key = re.sub(r'[^A-Za-z0-9_-]', '', uri.replace('youtube:', ''))
    if len(ch) > 1:
        json.dump(ch, open(f'{bank}/{key}.chapters', 'w', encoding='utf-8'), ensure_ascii=False)
# SoundCloud's tracks by their pages, as noobify keeps them (a mix's chapters need it).
dump('soundcloud.json', {m['uri'].split(':')[1]: e['webpage_url'] for m, e in [(FRED, fred), (BLACK_COFFEE, sc['2115880308']), (CARL_COX, sc['2183375479'])]})

# --- Three albums of music files: FLAC and MP3, tagged, with their covers. -------
ALBUMS = [
    ('Tyler, The Creator', 'Flower Boy', '2017', 'mp3', ['Foreword', 'Where This Flower Blooms', 'Sometimes...', 'See You Again', "Who Dat Boy", 'Pothole', 'Garden Shed', 'Boredom', "I Ain't Got Time!", '911 / Mr. Lonely', "Droppin' Seeds", 'November', 'Glitter', 'Enjoy Right Now, Today'],
     [194, 194, 36, 180, 205, 236, 223, 320, 206, 255, 60, 225, 224, 234]),
    ('Frank Ocean', 'Blonde', '2016', 'flac', ['Nikes', 'Ivy', 'Pink + White', 'Be Yourself', 'Solo', 'Skyline To', 'Self Control', 'Good Guy', 'Nights', 'Solo (Reprise)', 'Pretty Sweet', 'Facebook Story', 'Close To You', 'White Ferrari', 'Seigfried', 'Godspeed', 'Futura Free'],
     [314, 249, 184, 86, 257, 184, 249, 66, 307, 78, 158, 68, 85, 248, 334, 177, 564]),
    ('Steve Lacy', 'Gemini Rights', '2022', 'flac', ['Static', 'Helmet', 'Mercury', 'Buttons', 'Bad Habit', '2Damn', 'Sunshine', 'Amber', 'Cody Freestyle', 'Give You The World'],
     [249, 179, 258, 191, 232, 118, 291, 197, 105, 281]),
]
album_cover = {'Blonde': find('Nights', 'Frank Ocean'), 'Flower Boy': find('See You Again (feat. Kali', 'Tyler'), 'Gemini Rights': find('Bad Habit', 'Steve Lacy')}
if os.path.exists(MUSIC):
    shutil.rmtree(MUSIC)
files = []
for artist, album, year, kind, titles, secs in ALBUMS:
    folder = f'{MUSIC}/{artist}/{album}'
    os.makedirs(folder)
    art = cover(album_cover[album])
    shutil.copy(f'{SRC}/art/{fnv(art)}', f'{folder}/cover.jpg')
    for n, (title, s) in enumerate(zip(titles, secs), 1):
        raw = f'{folder}/.tone.wav'
        tone(raw, s, r.choice([196, 220, 246.9, 174.6]), ['-c:a', 'pcm_s16le', '-ar', '44100'])
        safe = re.sub(r'[\\/:*?"<>|]', '', title)
        out = f'{folder}/{n:02d} {safe}.{kind}'
        codec = ['-c:a', 'flac', '-compression_level', '8'] if kind == 'flac' else ['-c:a', 'libmp3lame', '-b:a', '320k', '-id3v2_version', '3']
        tags = ['-metadata', f'title={title}', '-metadata', f'artist={artist}', '-metadata', f'album_artist={artist}', '-metadata', f'album={album}',
                '-metadata', f'date={year}', '-metadata', f'track={n}/{len(titles)}']
        subprocess.run(['ffmpeg', '-nostdin', '-v', 'error', '-y', '-i', raw, '-i', f'{folder}/cover.jpg', '-map', '0:a', '-map', '1:v', '-c:v', 'mjpeg' if kind == 'mp3' else 'copy',
                        '-disposition:v', 'attached_pic', '-metadata:s:v', 'title=Album cover', '-metadata:s:v', 'comment=Cover (front)'] + codec + tags + [out], check=True)
        os.remove(raw)
        files.append(out)

print(json.dumps({'liked': len(saved), 'lists': {n: len(s) for n, s in LISTS}, 'artists': [a['name'] for a in artists], 'plays': len(plays), 'history': len(history),
                  'covers': copied, 'banked': len(banked), 'chapters': {u: len(c) for u, c in CHAPTERS.items()}, 'files': len(files), 'missing': missing}, indent=1))
with open(f'{OUT}/files.txt', 'w', encoding='utf-8') as f:
    f.write('\n'.join(files))
