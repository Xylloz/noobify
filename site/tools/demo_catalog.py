# demo_catalog.py: the public songs the site's clips are filmed with, found by real
# queries to Deezer's public catalogue (no sign-in), at most one request a second.
#
#   python3 demo_catalog.py <meta dir> <network log>
#
# For each artist below: its Deezer id and picture (a search), and its 50 most played
# songs (one request, with their albums and covers' addresses). Then every album
# cover those songs show, once each, at 500 pixels. Every request is written to the
# log with its time. Run again, it asks only for what it doesn't have yet.
import json, os, sys, time, urllib.parse, urllib.request

META, LOG = sys.argv[1], sys.argv[2]
os.makedirs(f'{META}/covers', exist_ok=True)
last = [0.0]


def get(url, binary=False):
    wait = 1.05 - (time.time() - last[0])
    if wait > 0:
        time.sleep(wait)
    last[0] = time.time()
    with open(LOG, 'a', encoding='utf-8') as f:
        f.write(f"{time.strftime('%Y-%m-%dT%H:%M:%S%z')} deezer {url}\n")
    req = urllib.request.Request(url, headers={'User-Agent': 'demo-catalog/1.0'})
    with urllib.request.urlopen(req, timeout=30) as r:
        body = r.read()
    return body if binary else json.loads(body)


ARTISTS = [
    'Frank Ocean', 'Kendrick Lamar', 'Tyler, The Creator', 'Kanye West', 'Steve Lacy', 'Mac Miller', 'Travis Scott', 'Drake', 'SZA',
    'Daniel Caesar', 'A Tribe Called Quest', 'Outkast', 'The Notorious B.I.G.', 'Nas', 'Erykah Badu', "D'Angelo", 'Ms. Lauryn Hill',
    'J Dilla', 'MF DOOM', 'Madvillain', 'Childish Gambino', 'Doja Cat', 'Baby Keem', 'A$AP Rocky', 'Don Toliver', 'JID', 'Denzel Curry',
    'Brent Faiyaz', 'Kali Uchis', 'The Weeknd', 'Anderson .Paak', 'Solange', 'Little Simz', 'Gorillaz', 'Tame Impala', 'Radiohead',
    'Arctic Monkeys', 'Daft Punk', 'Khruangbin', 'Mac DeMarco', 'Fleetwood Mac', 'The Beatles', 'Stevie Wonder', 'Earth, Wind & Fire',
    'Fred again..', 'Jamie xx', 'KAYTRANADA', 'Disclosure', 'Thundercat', 'Rex Orange County', 'Joji', 'Clairo', 'Phoebe Bridgers',
    'Mitski', 'Lana Del Rey', 'Beach House', 'Bon Iver', 'Billie Eilish', 'Dua Lipa', 'Michael Jackson', 'Prince', 'Sade', 'Marvin Gaye',
    'Amy Winehouse', 'Future', 'Metro Boomin', 'Playboi Carti', '21 Savage', 'Wu-Tang Clan', 'De La Soul', 'Gang Starr', 'Flying Lotus',
]

path = f'{META}/catalog.json'
cat = json.load(open(path, encoding='utf-8')) if os.path.exists(path) else {}
for name in ARTISTS:
    if name in cat:
        continue
    found = get('https://api.deezer.com/search/artist?' + urllib.parse.urlencode({'q': name, 'limit': 5})).get('data') or []
    a = next((x for x in found if x['name'].lower() == name.lower()), found[0] if found else None)
    if not a:
        print('no artist', name)
        continue
    top = get(f"https://api.deezer.com/artist/{a['id']}/top?limit=50").get('data') or []
    cat[name] = {'id': a['id'], 'name': a['name'], 'picture': a.get('picture_big'), 'fans': a.get('nb_fan'), 'top': top}
    json.dump(cat, open(path, 'w', encoding='utf-8'), ensure_ascii=False)
    print(name, len(top), flush=True)

# The albums the clips' local files are, as Deezer has them (their covers and order).
apath = f'{META}/albums.json'
albums = json.load(open(apath, encoding='utf-8')) if os.path.exists(apath) else {}
for artist, title in [('Tyler, The Creator', 'Flower Boy'), ('Frank Ocean', 'Blonde'), ('Steve Lacy', 'Gemini Rights')]:
    if title in albums:
        continue
    hits = get('https://api.deezer.com/search/album?' + urllib.parse.urlencode({'q': f'artist:"{artist}" album:"{title}"', 'limit': 5})).get('data') or []
    if hits:
        albums[title] = get(f"https://api.deezer.com/album/{hits[0]['id']}")
        json.dump(albums, open(apath, 'w', encoding='utf-8'), ensure_ascii=False)

# Covers: each album's once, and the artists' pictures.
want = {}
for a in cat.values():
    for t in a['top']:
        al = t.get('album') or {}
        if al.get('md5_image'):
            want[al['md5_image']] = f"https://cdn-images.dzcdn.net/images/cover/{al['md5_image']}/500x500-000000-80-0-0.jpg"
for al in albums.values():
    want[al['md5_image']] = f"https://cdn-images.dzcdn.net/images/cover/{al['md5_image']}/500x500-000000-80-0-0.jpg"
for a in cat.values():
    if a.get('picture'):
        want['artist-' + str(a['id'])] = a['picture']
n = 0
for key, url in want.items():
    out = f'{META}/covers/{key}.jpg'
    if os.path.exists(out):
        continue
    try:
        open(out, 'wb').write(get(url, binary=True))
        n += 1
    except Exception as e:
        print('cover failed', key, e)
print('artists', len(cat), 'songs', sum(len(a['top']) for a in cat.values()), 'covers fetched', n, 'of', len(want))
