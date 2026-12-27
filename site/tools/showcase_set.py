# showcase_set.py: the showcase set the site's clips are filmed with (see
# capture_clips.py): well-known public songs with their covers, a few artists'
# pictures, the first song's synced lyrics, and made-up party friends with generated
# pictures (no real people). What `NOOBIFY_DEMO_ART` names (see the README).
#
#   python showcase_set.py <set dir> <network log>
#
# The songs and covers are found by real queries to Deezer's public catalogue and the
# lyrics by one to LRCLIB (no sign-in for either), at most one request a second, each
# written to the log with its time. Run again, it asks only for what it doesn't have.
# The set holds other people's covers and lyrics: it is never committed.
import json, math, os, re, sys, time, urllib.parse, urllib.request
from PIL import Image, ImageDraw, ImageFilter

OUT, LOG = sys.argv[1], sys.argv[2]
os.makedirs(OUT, exist_ok=True)
last = [0.0]


def get(url, service, binary=False):
    wait = 1.05 - (time.time() - last[0])
    if wait > 0:
        time.sleep(wait)
    last[0] = time.time()
    with open(LOG, 'a', encoding='utf-8') as f:
        f.write(f"{time.strftime('%Y-%m-%dT%H:%M:%S%z')} {service} {url}\n")
    req = urllib.request.Request(url, headers={'User-Agent': 'showcase-set/1.0'})
    with urllib.request.urlopen(req, timeout=30) as r:
        body = r.read()
    return body if binary else json.loads(body)


# The first is the song playing in the clips: its lyrics are the set's.
SONGS = [
    ('The Less I Know The Better', 'Tame Impala'), ('Redbone', 'Childish Gambino'), ('Instant Crush', 'Daft Punk'),
    ('Dreams', 'Fleetwood Mac'), ('Feel Good Inc.', 'Gorillaz'), ('Blinding Lights', 'The Weeknd'), ('Pink + White', 'Frank Ocean'),
    ('See You Again', 'Tyler, The Creator'), ('Bad Habit', 'Steve Lacy'), ('Electric Feel', 'MGMT'), ('Do I Wanna Know?', 'Arctic Monkeys'),
    ('Kill Bill', 'SZA'), ('Get Lucky', 'Daft Punk'), ('Money Trees', 'Kendrick Lamar'), ('Sweater Weather', 'The Neighbourhood'),
    ('Levitating', 'Dua Lipa'), ('Heat Waves', 'Glass Animals'), ('Nights', 'Frank Ocean'), ('Let It Happen', 'Tame Impala'),
    ('Superstition', 'Stevie Wonder'), ('Smooth Operator', 'Sade'), ('September', 'Earth, Wind & Fire'), ('Weird Fishes / Arpeggi', 'Radiohead'),
    ('Come Together', 'The Beatles'), ('Billie Jean', 'Michael Jackson'), ('On Melancholy Hill', 'Gorillaz'), ('EARFQUAKE', 'Tyler, The Creator'),
    ('Good Days', 'SZA'), ('Time to Pretend', 'MGMT'),
    # What the search clip's words find ("travis scott"): after the rest, whose places and covers' names stay as they were.
    ('goosebumps', 'Travis Scott'), ('SICKO MODE', 'Travis Scott'), ('HIGHEST IN THE ROOM', 'Travis Scott'), ('BUTTERFLY EFFECT', 'Travis Scott'),
    ('YOSEMITE', 'Travis Scott'), ('STARGAZING', 'Travis Scott'), ('Antidote', 'Travis Scott'), ('MY EYES', 'Travis Scott'),
    ('90210', 'Travis Scott'), ('TELEKINESIS', 'Travis Scott'),
]
ARTISTS = ['Tame Impala', 'Daft Punk', 'Frank Ocean', 'Gorillaz', 'SZA', 'Tyler, The Creator', 'Fleetwood Mac', 'The Weeknd', 'Travis Scott']
# Each playlist's cover is one of the songs' (by its place in SONGS).
PLAYLISTS = [('on repeat', 0), ('rap rotation', 13), ('late night drive', 5), ('sunday morning', 3), ('soundcloud finds', 8), ('mixes', 12)]
# Made-up friends: (name, colours, how the song plays for them).
PARTY = [('jas', (255, 138, 120), (122, 60, 220), 'playing'), ('tobiii', (70, 210, 180), (24, 70, 150), 'soundcloud'),
         ('Wren', (250, 196, 90), (226, 92, 60), 'playing'), ('M1LO', (130, 170, 255), (40, 40, 110), 'playing')]
KNOCK = 'noodle'
# No line with one of these is kept in the lyrics, and no song with one in its name.
RUDE = re.compile(r'fuck|shit|bitch|damn|pussy|n[i1]gg|\b(ass(hole)?|hell|dick|hoe?s?|sex\w*|drug\w*)\b', re.I)

path = os.path.join(OUT, 'found.json')
found = json.load(open(path, encoding='utf-8')) if os.path.exists(path) else {}


def fetch(url, file, service='deezer'):
    out = os.path.join(OUT, file)
    if not os.path.exists(out):
        open(out, 'wb').write(get(url, service, binary=True))
    return file


for name, artist in SONGS:
    key = f'{artist} - {name}'
    if key in found:
        continue
    q = urllib.parse.urlencode({'q': f'artist:"{artist}" track:"{name}"', 'limit': 5})
    hits = get('https://api.deezer.com/search?' + q, 'deezer').get('data') or []
    hit = next((h for h in hits if h['title'].lower().startswith(name.lower()[:8])), hits[0] if hits else None)
    if not hit:
        print('not found', key)
        continue
    found[key] = {'secs': hit['duration'], 'album': hit['album']['title'], 'cover': hit['album']['cover_big'], 'picture': hit['artist'].get('picture_big')}
    json.dump(found, open(path, 'w', encoding='utf-8'), ensure_ascii=False)

songs = []
for i, (name, artist) in enumerate(SONGS):
    f = found.get(f'{artist} - {name}')
    if f and not RUDE.search(name):
        songs.append({'name': name, 'artist': artist, 'album': f['album'], 'secs': f['secs'], 'cover': fetch(f['cover'], f'{i + 1:02}.jpg')})
by_name = {s['name']: s for s in songs}
artists = []
for a in ARTISTS:
    pic = next((f['picture'] for k, f in found.items() if k.startswith(a + ' - ') and f.get('picture')), None)
    if pic:
        artists.append({'name': a, 'cover': fetch(pic, 'artist-' + re.sub(r'\W+', '-', a.lower()).strip('-') + '.jpg')})
playlists = [{'name': n, 'cover': by_name[SONGS[i][0]]['cover']} for n, i in PLAYLISTS if SONGS[i][0] in by_name]

# The first song's lyrics, timed: [mm:ss.xx] lines, as LRCLIB keeps them.
lpath = os.path.join(OUT, 'lyrics.lrc')
if not os.path.exists(lpath):
    q = urllib.parse.urlencode({'track_name': SONGS[0][0], 'artist_name': SONGS[0][1]})
    open(lpath, 'w', encoding='utf-8').write(get('https://lrclib.net/api/get?' + q, 'lrclib').get('syncedLyrics') or '')
lyrics = []
for line in open(lpath, encoding='utf-8'):
    m = re.match(r'\[(\d+):(\d+(?:\.\d+)?)\]\s*(.*)', line.strip())
    if m and m.group(3):
        lyrics.append([int((int(m.group(1)) * 60 + float(m.group(2))) * 1000), m.group(3)])
# The lyrics stop before the first line not for the site (a clip is filmed well before it).
rude = next((i for i, (_, l) in enumerate(lyrics) if RUDE.search(l)), None)
if rude is not None:
    print('lyrics kept to', lyrics[rude][0] // 1000, 's: a line after it is not for the site')
    lyrics = lyrics[:rude]


def avatar(file, a, b, turn, size=256):
    """A picture of no one: two colours across, rings over them."""
    img = Image.new('RGB', (size, size))
    px = img.load()
    for y in range(size):
        for x in range(size):
            t = (x + y) / (2 * size - 2)
            px[x, y] = tuple(int(a[i] * (1 - t) + b[i] * t) for i in range(3))
    d = ImageDraw.Draw(img, 'RGBA')
    c = size / 2
    for k in range(4):
        r = 34 + k * 24
        cx, cy = c + 30 * math.cos(turn + k), c + 30 * math.sin(turn + k)
        d.ellipse([cx - r, cy - r, cx + r, cy + r], outline=(255, 255, 255, 110 - k * 22), width=7)
    img.filter(ImageFilter.SMOOTH).save(os.path.join(OUT, file), quality=90)
    return file


party = [{'name': n, 'picture': avatar(f'friend-{i + 1}.jpg', a, b, i * 1.7), 'status': st} for i, (n, a, b, st) in enumerate(PARTY)]
# The host's own picture: capture_clips.py puts it in the run's profile.
avatar('me.jpg', (255, 170, 90), (200, 60, 120), 0.6, 128)
json.dump({'songs': songs, 'artists': artists, 'playlists': playlists, 'lyrics': lyrics, 'party': party, 'knock': KNOCK},
          open(os.path.join(OUT, 'set.json'), 'w', encoding='utf-8'), indent=1, ensure_ascii=False)
print('ok', len(songs), 'songs,', len(artists), 'artists,', len(lyrics), 'lyric lines,', len(party), 'friends')
