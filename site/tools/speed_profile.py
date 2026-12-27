# speed_profile.py: the lived-in profile the site's speed and video clips are filmed in
# ("rae", a long-time listener, signed out of Spotify as most are): Liked Songs in the
# thousands, about twenty playlists, followed artists, a play history over a year
# and a half, songs saved for offline in the song bank, long mixes from YouTube and
# SoundCloud with their chapters, and three albums of music files on the PC.
#
#   python3 speed_profile.py <meta dir> <out dir>
#
# Every song, video and mix is real and well known, and every one comes from public
# queries saved in <meta dir>, never from anyone's noobify profile:
#   catalog.json, albums.json, covers/  Deezer's public catalogue (demo_catalog.py):
#                                       artists' 50 most played songs, three albums, covers
#   yt-search.json                      one YouTube search for "official music video"
#   yt-<id>.json, sc-<id>.json          two YouTube and two SoundCloud mixes, with chapters
#   thumbs/                             their pictures
# No recordings are copied: the saved songs and the music files are made here, a soft
# tone of each song's length (the clips are silent), the files tagged with their
# albums' names and covers.
#
# <out dir>/seed is the profile (Roaming, Local); <out dir>/music the albums, and
# <out dir>/files.txt the files the run that drops them in is given.
import json, os, random, re, shutil, subprocess, sys, time

# ffmpeg run with no console window of its own on Windows (as capture_clips.py runs its tools).
HIDDEN = getattr(subprocess, 'CREATE_NO_WINDOW', 0)

META, OUT = sys.argv[1], sys.argv[2]
PROF = f'{OUT}/seed/Roaming/noobify'
MUSIC = os.path.abspath(f'{OUT}/music')
NOW = int(time.time())
DAY = 86400
r = random.Random(7)


def fnv(s):
    h = 0xcbf29ce484222325
    for b in s.encode():
        h = ((h ^ b) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return f'{h:016x}'


def meta(name):
    return json.load(open(f'{META}/{name}', encoding='utf-8'))


# --- The catalogue: every artist's most played songs, as Deezer has them. ---------
catalog = meta('catalog.json')
# The covers to put in the profile: address -> the picture saved by demo_catalog.py.
COVERS = {}


def dz_art(md5, size):
    return f'https://cdn-images.dzcdn.net/images/cover/{md5}/{size}x{size}-000000-80-0-0.jpg'


def record(t):
    al = t.get('album') or {}
    md5 = al.get('md5_image') or ''
    art, big = (dz_art(md5, 250), dz_art(md5, 1000)) if md5 else (None, None)
    if md5 and os.path.exists(f'{META}/covers/{md5}.jpg'):
        COVERS[art] = COVERS[big] = f'{META}/covers/{md5}.jpg'
    credits = [[c['name'], f"deezer:{c['id']}"] for c in t.get('contributors') or []] or [[t['artist']['name'], f"deezer:{t['artist']['id']}"]]
    return {'uri': f"deezer:{t['id']}", 'name': t['title'], 'artists': ', '.join(c[0] for c in credits), 'artist_id': f"deezer:{t['artist']['id']}",
            'credits': credits, 'uploader': '', 'album': al.get('title', ''), 'album_id': f"deezer:{al['id']}" if al.get('id') else '',
            'art': art, 'art_big': big, 'duration_ms': int(t.get('duration') or 0) * 1000, 'added_at': 0}


pool, seen_key = [], set()
by_artist = {}
for name, a in catalog.items():
    for t in a['top']:
        if not t.get('readable', True) or not t.get('duration'):
            continue
        s = record(t)
        # (One of each song: the same title by the same lead artist on two albums is one.)
        key = (re.sub(r'\s*[\(\[].*', '', s['name']).lower(), t['artist']['name'].lower())
        if key in seen_key or not s['art']:
            continue
        seen_key.add(key)
        pool.append(s)
        by_artist.setdefault(name.lower(), []).append(s)


def find(name, artist):
    """A song by the start of its title and its artist's name, as the catalogue has it."""
    for s in by_artist.get(artist.lower(), []):
        if s['name'].lower().startswith(name.lower()):
            return s
    return None


missing = []


def picks(rows):
    out = []
    for name, artist in rows:
        s = find(name, artist)
        if s is None:
            missing.append(f'{name} / {artist}')
        elif s not in out:
            out.append(s)
    return out


# --- What rae plays most: the songs seen in the clips. ----------------------------
FAVOURITES = picks([
    ('Nights', 'Frank Ocean'), ('Flashing Lights', 'Kanye West'), ('Passionfruit', 'Drake'), ('Kill Bill', 'SZA'),
    ('Bad Habit', 'Steve Lacy'), ('EARFQUAKE', 'Tyler, The Creator'), ('Money Trees', 'Kendrick Lamar'), ('See You Again', 'Tyler, The Creator'),
    ('Pink + White', 'Frank Ocean'), ('Feel Good Inc', 'Gorillaz'), ('Say So', 'Doja Cat'), ('The Less I Know', 'Tame Impala'),
    ('Ivy', 'Frank Ocean'), ('Self Care', 'Mac Miller'), ('Good News', 'Mac Miller'), ('Electric Relaxation', 'A Tribe Called Quest'),
    ('Ms. Jackson', 'Outkast'), ('Hey Ya', 'Outkast'), ('Juicy', 'The Notorious B.I.G.'), ('Alright', 'Kendrick Lamar'),
    ('Do I Wanna Know', 'Arctic Monkeys'), ('White Ferrari', 'Frank Ocean'), ('Superstition', 'Stevie Wonder'), ('Get Lucky', 'Daft Punk'),
    ('Come Together', 'The Beatles'), ('Snooze', 'SZA'), ('Dreams', 'Fleetwood Mac'), ('Redbone', 'Childish Gambino'),
    ('After Hours', 'Kali Uchis'), ('Blinding Lights', 'The Weeknd'), ('Japanese Denim', 'Daniel Caesar'), ('On & On', 'Erykah Badu'),
    ('Sunflower', 'Rex Orange County'), ('Blue World', 'Mac Miller'), ('Thinkin Bout You', 'Frank Ocean'), ('HUMBLE.', 'Kendrick Lamar'),
    ('Seigfried', 'Frank Ocean'), ('Space Song', 'Beach House'), ('Champion', 'Kanye West'), ('Can I Kick It', 'A Tribe Called Quest'),
    ('Marea', 'Fred again..'), ('On Melancholy Hill', 'Gorillaz'), ('Pyramids', 'Frank Ocean'), ('family ties', 'Baby Keem'),
    ('Let It Happen', 'Tame Impala'), ('Novacane', 'Frank Ocean'), ('Motion Sickness', 'Phoebe Bridgers'), ('Swimming Pools', 'Kendrick Lamar'),
])

# Official videos, as one YouTube search listed them, and their channels.
search = meta('yt-search.json')['entries']
WANT_VIDEOS = ['Sh4pJYJOT7M', 'mrV8kK5t0V8', 'yT_AfrHbAyA', 'KFMYx1TibeQ', 'KePvp0-hcn0', 'ko70cExuzZM', '82-jTNka3uc', 'LB72Mbd88mU']
VIDEOS = []
for e in search:
    if e['id'] not in WANT_VIDEOS:
        continue
    art = f"https://i.ytimg.com/vi/{e['id']}/mqdefault.jpg"
    COVERS[art] = f"{META}/thumbs/{e['id']}.jpg"
    channel = re.sub(r' and \d+ more$| Official\s*$', '', e.get('channel') or '').strip()
    VIDEOS.append({'uri': f"youtube:{e['id']}", 'name': e['title'], 'artists': channel, 'artist_id': '', 'credits': [], 'uploader': '',
                   'channel': e.get('channel_url') or '', 'album': 'YouTube', 'album_id': '', 'art': art, 'art_big': art,
                   'duration_ms': int(e.get('duration') or 0) * 1000, 'added_at': 0})
VIDEOS.sort(key=lambda v: WANT_VIDEOS.index(v['uri'][8:]))


# --- The long mixes: Lofi Girl's on YouTube, and two Essential Mixes on SoundCloud. --
def yt_mix(vid):
    e = meta(f'yt-{vid}.json')
    art = f'https://i.ytimg.com/vi/{vid}/mqdefault.jpg'
    COVERS[art] = f'{META}/thumbs/{vid}.jpg'
    mix = {'uri': f'youtube:{vid}', 'name': e['title'], 'artists': e.get('channel') or '', 'artist_id': '', 'credits': [], 'uploader': '',
           'channel': e.get('channel_url') or '', 'album': 'YouTube', 'album_id': '', 'art': art, 'art_big': art, 'duration_ms': int(e['duration']) * 1000, 'added_at': 0}
    return mix, [[int(c['start_time'] * 1000), c['title']] for c in e.get('chapters') or []]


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


def sc_mix(tid):
    e = meta(f'sc-{tid}.json')
    small, big = (re.sub(r'-original\.(jpg|png)$', f'-t{s}x{s}.jpg', e['thumbnail']) for s in (300, 500))
    COVERS[small], COVERS[big] = f'{META}/thumbs/sc-{tid}-t300x300.jpg', f'{META}/thumbs/sc-{tid}-t500x500.jpg'
    mix = {'uri': f'soundcloud:{tid}', 'name': e['title'], 'artists': e.get('uploader') or '', 'artist_id': '', 'credits': [], 'uploader': '',
           'channel': e.get('uploader_url') or '', 'album': 'SoundCloud', 'album_id': '', 'art': small, 'art_big': big, 'duration_ms': int(e['duration'] * 1000), 'added_at': 0}
    return mix, chapters_in(e.get('description') or ''), e['webpage_url']


LOFI, lofi_ch = yt_mix('7ccH8u8fj8Y')
LOFI5, lofi5_ch = yt_mix('Z_8f5IWuTFg')
BLACK_COFFEE, bc_ch, bc_page = sc_mix('2115880308')
CARL_COX, cc_ch, cc_page = sc_mix('2183375479')
MIXES = [BLACK_COFFEE, LOFI, CARL_COX, LOFI5]
CHAPTERS = {LOFI['uri']: lofi_ch, LOFI5['uri']: lofi5_ch, BLACK_COFFEE['uri']: bc_ch, CARL_COX['uri']: cc_ch}


# --- Playlists, by name: what each holds. ------------------------------------------
def of(*artists, n=999):
    out = [s for a in artists for s in by_artist.get(a.lower(), [])]
    r.shuffle(out)
    return out[:n]


everything = list(pool)
r.shuffle(everything)
LISTS = [
    ('on repeat', FAVOURITES),
    ('everything', everything[:2000]),
    ('late night drives', of('Frank Ocean', 'Daniel Caesar', 'Steve Lacy', 'Brent Faiyaz', 'The Weeknd', 'Kali Uchis', 'SZA', 'Sade', n=74)),
    ('gym', of('Travis Scott', 'Playboi Carti', 'Kanye West', 'Future', 'Metro Boomin', 'Don Toliver', '21 Savage', 'Denzel Curry', n=118)),
    ('sunday morning', of('Stevie Wonder', 'Erykah Badu', 'The Beatles', 'Earth, Wind & Fire', 'Fleetwood Mac', 'Marvin Gaye', 'Khruangbin', n=61)),
    ('throwbacks', of('Outkast', 'The Notorious B.I.G.', 'Nas', 'A Tribe Called Quest', 'Wu-Tang Clan', 'De La Soul', 'Gang Starr', 'Ms. Lauryn Hill', n=97)),
    ('mixes', MIXES),
    ('videos', VIDEOS),
    ('rainy days', of('Bon Iver', 'Phoebe Bridgers', 'Mitski', 'Beach House', 'Clairo', 'Joji', 'Radiohead', n=52)),
    ('kendrick', of('Kendrick Lamar', n=49)),
    ('frank', of('Frank Ocean', n=31)),
    ('ye', of('Kanye West', n=48)),
    ("summer '24", of('Don Toliver', 'Travis Scott', 'Baby Keem', 'Dua Lipa', 'Doja Cat', 'KAYTRANADA', 'Fred again..', n=55)),
    ('focus', [LOFI, LOFI5] + of('MF DOOM', 'Madvillain', 'J Dilla', 'Flying Lotus', 'Thundercat', n=38)),
    ('pregame', of('Travis Scott', 'Drake', 'Kanye West', 'A$AP Rocky', '21 Savage', 'Future', n=64)),
    ('beatles for mum', of('The Beatles', n=44)),
    ('house & garage', of('Disclosure', 'Fred again..', 'Jamie xx', 'KAYTRANADA', 'Daft Punk', n=71)),
    ('indie sleaze', of('Arctic Monkeys', 'Tame Impala', 'Mac DeMarco', 'Gorillaz', 'Radiohead', n=66)),
    ('car', of('Tyler, The Creator', 'A$AP Rocky', 'Denzel Curry', 'JID', 'Baby Keem', 'Little Simz', n=83)),
    ('slow jams', of("D'Angelo", 'Sade', 'Erykah Badu', 'Brent Faiyaz', 'Prince', 'Amy Winehouse', 'Solange', n=58)),
]

# --- Liked Songs: newest first, what's seen at the top, then years of them. -------------
top = FAVOURITES[:14] + VIDEOS[:3] + [BLACK_COFFEE, LOFI] + FAVOURITES[14:30]
r.shuffle(top)
liked, seen = [], set()
for t in top + everything[:2400]:
    if t['uri'] not in seen:
        seen.add(t['uri'])
        liked.append(t)
liked_at = []
at = NOW - 3 * 3600
for i, t in enumerate(liked):
    liked_at.append(at)
    at -= int(3600 * (2 + r.random() * 9 if i < 40 else 3 + r.random() * 6))

# --- The profile's files. -----------------------------------------------------------
if os.path.exists(f'{OUT}/seed'):
    shutil.rmtree(f'{OUT}/seed')
os.makedirs(f'{PROF}/songbank')
os.makedirs(f'{PROF}/art')
os.makedirs(f'{OUT}/seed/Local')


def dump(name, value):
    with open(f'{PROF}/{name}', 'w', encoding='utf-8') as f:
        json.dump(value, f, ensure_ascii=False)


def dated(t, when):
    return dict(t, added_at=when)


version = re.search(r'^version\s*=\s*"([^"]+)"', open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'Cargo.toml')).read(), re.M).group(1)
dump('config.json', {'youtube_only': True, 'tour_seen': True, 'seen_version': version, 'profile_name': 'rae', 'theme': 5, 'volume': 0.7,
                     'lyrics': True, 'video': True, 'update_auto': False, 'discord': False, 'scrobble': False, 'reactions': True, 'autoplay': True})
open(f'{PROF}/tools-checked', 'w').close()

saved = [dated(t, liked_at[i]) for i, t in enumerate(liked)]
dump('youtube.json', saved)
dump('liked-times.json', {s['uri']: s['added_at'] for s in saved})

lists, extras = [], {}
made = NOW - 540 * DAY
for i, (name, songs) in enumerate(LISTS):
    start = made + i * 23 * DAY
    pid = f'own:{start * 1000 + r.randint(0, 999)}'
    lists.append([pid, name])
    span = max(1, NOW - start)
    extras[pid] = [dated(t, start + int(span * k / max(1, len(songs)))) for k, t in enumerate(songs)]
lists.reverse()  # newest first
ids = {name: pid for pid, name in lists}

# Followed artists: their pictures, as the catalogue gave them.
FOLLOWED = ['Frank Ocean', 'Kendrick Lamar', 'Outkast', 'SZA', 'Steve Lacy', 'Kanye West', 'Gorillaz', 'A Tribe Called Quest', 'Daniel Caesar',
            'Tame Impala', 'The Notorious B.I.G.', 'Fred again..', 'Erykah Badu', 'Mac Miller', 'Tyler, The Creator', 'Little Simz']
artists = []
for name in FOLLOWED:
    a = catalog.get(name)
    pic = f"{META}/covers/artist-{a['id']}.jpg" if a else None
    if a and a.get('picture') and os.path.exists(pic):
        COVERS[a['picture']] = pic
        artists.append({'id': f"deezer:{a['id']}", 'name': a['name'], 'sub': 'Artist', 'art': a['picture'], 'date': '', 'by': [], 'added': NOW - r.randint(20, 500) * DAY})
artists.sort(key=lambda c: -c['added'])
dump('library.json', {'lists': lists, 'names': {}, 'dropped': {}, 'unliked': [], 'artists': artists, 'covers': {}})
dump('playlist-extras.json', extras)

# Played from: when each list was last played from (Your Library's Recently played).
played = {ids['on repeat']: NOW - 600, 'liked': NOW - 3 * 3600, ids['mixes']: NOW - DAY, ids['late night drives']: NOW - 2 * DAY, ids['gym']: NOW - 3 * DAY,
          ids['everything']: NOW - 4 * DAY, ids['focus']: NOW - 5 * DAY, ids['videos']: NOW - 6 * DAY, ids['throwbacks']: NOW - 8 * DAY}
dump('library-played.json', played)

# --- A year and a half of listening: the play log (stats) and the history (Recent). -
weights = [(t, 9) for t in FAVOURITES[:16]] + [(t, 4) for t in FAVOURITES[16:]] + [(t, 2) for t in VIDEOS] + [(t, 1) for t in MIXES] + [(t, 1) for t in everything[:500]]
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
        plays.append({'at': hour, 'ms': ms, 'uri': t['uri'], 'name': t['name'], 'artist': t['artists'], 'album': t.get('album', ''), 'art': t.get('art'), 'dur': dur})
    day += DAY
with open(f'{PROF}/plays.jsonl', 'w', encoding='utf-8') as f:
    for p in plays:
        f.write(json.dumps(p, ensure_ascii=False) + '\n')


# The history: the last 600 songs, newest first, each from the list it was played from.
def card(pid, name):
    first = next((x.get('art') for x in extras[pid] if x.get('art')), None)
    return {'id': pid, 'name': name, 'sub': 'Playlist', 'art': first, 'date': '', 'by': [], 'added': 0}


known = {t['uri']: t for t in everything + FAVOURITES + VIDEOS + MIXES}
history = []
for p in reversed(plays[-600:]):
    t = known.get(p['uri'])
    if not t:
        continue
    heard = dict(t)
    src = 'on repeat' if t in FAVOURITES else 'mixes' if t in MIXES else 'videos' if t in VIDEOS else 'everything'
    heard['from'] = {'kind': 'Playlist', 'card': card(ids[src], src)}
    history.append([p['at'], heard])
dump('history.json', history)

# --- Covers, under the addresses the songs give. ---------------------------------
copied = 0
for url, src in COVERS.items():
    if os.path.exists(src):
        shutil.copy(src, f'{PROF}/art/{fnv(url)}')
        copied += 1

# --- Saved for offline: the songs of "on repeat" and two mixes, made here. ---------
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
        subprocess.run(['ffmpeg', '-nostdin', '-v', 'error', '-y', '-f', 'lavfi', '-i', f"aevalsrc='{expr}|{expr}':s=48000:d={b * 16:.4f}", '-c:a', 'pcm_s16le', loops[(f0, b)]], check=True, creationflags=HIDDEN)
    args = ['ffmpeg', '-nostdin', '-v', 'error', '-y', '-stream_loop', '-1', '-i', loops[(f0, b)], '-t', f'{secs:.3f}'] + fmt + [path]
    subprocess.run(args, check=True, creationflags=HIDDEN)


bank = f'{PROF}/songbank'
banked = []
for t in FAVOURITES:
    key = 'dz-' + t['uri'].split(':')[-1]
    tone(f'{bank}/{key}.audio', t['duration_ms'] / 1000, r.choice([196, 220, 246.9, 174.6, 261.6]), ['-c:a', 'libopus', '-b:a', '24k', '-f', 'webm'])
    open(f'{bank}/{key}.ok', 'w').close()
    # As matched by this noobify's matcher (youtube::MATCHER, "m2"), so a run doesn't
    # search YouTube again for each one as it comes up in the queue (see `recheck`).
    artist = ', '.join(c[0] for c in t['credits'][:3]) or t['artists']
    open(f'{bank}/{key}.q', 'w', encoding='utf-8').write(f"m2 {artist} - {t['name']}")
    banked.append(t['name'])
for m in [LOFI, LOFI5]:
    key = m['uri'].replace('youtube:', '')
    tone(f'{bank}/{key}.audio', m['duration_ms'] / 1000, 196, ['-c:a', 'libopus', '-b:a', '12k', '-ac', '1', '-f', 'webm'])
    open(f'{bank}/{key}.ok', 'w').close()
    banked.append(m['name'])
for uri, ch in CHAPTERS.items():
    key = re.sub(r'[^A-Za-z0-9_-]', '', uri.replace('youtube:', ''))
    if len(ch) > 1:
        json.dump(ch, open(f'{bank}/{key}.chapters', 'w', encoding='utf-8'), ensure_ascii=False)
# SoundCloud's tracks by their pages, as noobify keeps them (a mix's chapters need it).
dump('soundcloud.json', {BLACK_COFFEE['uri'].split(':')[1]: bc_page, CARL_COX['uri'].split(':')[1]: cc_page})

# --- Three albums of music files: FLAC and MP3, tagged, with their covers. -------
albums = meta('albums.json')
KINDS = {'Flower Boy': 'mp3', 'Blonde': 'flac', 'Gemini Rights': 'flac'}
if os.path.exists(MUSIC):
    shutil.rmtree(MUSIC)
files = []
for title, kind in KINDS.items():
    al = albums.get(title)
    if not al:
        missing.append(f'album {title}')
        continue
    artist, year = al['artist']['name'], (al.get('release_date') or '')[:4]
    tracks = al['tracks']['data']
    folder = f'{MUSIC}/{artist}/{title}'
    os.makedirs(folder)
    shutil.copy(f"{META}/covers/{al['md5_image']}.jpg", f'{folder}/cover.jpg')
    for n, t in enumerate(tracks, 1):
        raw = f'{folder}/.tone.wav'
        tone(raw, t['duration'], r.choice([196, 220, 246.9, 174.6]), ['-c:a', 'pcm_s16le', '-ar', '44100'])
        name = re.sub(r'\s*\((feat|with)\.? [^)]*\)', '', t['title'])
        safe = re.sub(r'[\\/:*?"<>|]', '', name)
        out = f'{folder}/{n:02d} {safe}.{kind}'
        codec = ['-c:a', 'flac', '-compression_level', '8'] if kind == 'flac' else ['-c:a', 'libmp3lame', '-b:a', '320k', '-id3v2_version', '3']
        tags = ['-metadata', f"title={t['title']}", '-metadata', f"artist={t['artist']['name']}", '-metadata', f'album_artist={artist}', '-metadata', f'album={title}',
                '-metadata', f'date={year}', '-metadata', f'track={n}/{len(tracks)}']
        subprocess.run(['ffmpeg', '-nostdin', '-v', 'error', '-y', '-i', raw, '-i', f'{folder}/cover.jpg', '-map', '0:a', '-map', '1:v', '-c:v', 'mjpeg' if kind == 'mp3' else 'copy',
                        '-disposition:v', 'attached_pic', '-metadata:s:v', 'title=Album cover', '-metadata:s:v', 'comment=Cover (front)'] + codec + tags + [out], check=True, creationflags=HIDDEN)
        os.remove(raw)
        files.append(out)

print(json.dumps({'pool': len(pool), 'liked': len(saved), 'lists': {n: len(s) for n, s in LISTS}, 'artists': [a['name'] for a in artists], 'plays': len(plays),
                  'history': len(history), 'covers': copied, 'banked': len(banked), 'chapters': {u: len(c) for u, c in CHAPTERS.items()}, 'files': len(files),
                  'sources': {'deezer': sum(1 for s in saved if s['uri'].startswith('deezer:')), 'youtube': sum(1 for s in saved if s['uri'].startswith('youtube:')),
                              'soundcloud': sum(1 for s in saved if s['uri'].startswith('soundcloud:'))}, 'missing': missing}, indent=1))
with open(f'{OUT}/files.txt', 'w', encoding='utf-8') as f:
    f.write('\n'.join(files))
