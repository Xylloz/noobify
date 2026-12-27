#!/usr/bin/env python3
"""Record and blindly label a 300-song real YouTube / YouTube Music corpus for matcher testing.

NOT RUN AUTOMATICALLY. The owner decides whether and when to run `--run`.

Workflow:
  1. Inspect the 300-song manifest (no network):
       python3 scripts/record-match-corpus.py status
  2. Record raw YouTube web + YouTube Music "Songs" lists slowly and resumable
     (approx. 600 search requests total; default ~10s between requests + jitter):
       python3 scripts/record-match-corpus.py record --run --out tests/fixtures/match-corpus-300.json
     Use `--max-songs 50` to record in smaller sessions across days.
  3. Blindly label the right answer for each recorded song BEFORE running any matcher:
       python3 scripts/record-match-corpus.py label --corpus tests/fixtures/match-corpus-300.json
     The labeler shows candidates in YouTube's raw order with no matcher scores or
     rankings, records `should` (and optional `acceptable` IDs) and stamps
     `labeled_before_match: true`.

Safety / refusal stops:
  - Stops immediately on HTTP 401/403/429/503 or body signals ("Sign in to confirm",
    "not a bot", "Too Many Requests", "consent.youtube.com", "UNAUTHENTICATED",
    "CAPTCHA").
  - Stops after 3 consecutive empty or network-error responses.
  - Saves progress atomically after every song so interrupted runs resume cleanly.
  - Never uses the app's 60/hr player-check budget (search endpoints only).
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import random
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

WEB_SEARCH_URL = "https://www.youtube.com/youtubei/v1/search?prettyPrint=false"
YTM_SEARCH_URL = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false"
WEB_PARAMS = "EgIQAQ%3D%3D"
YTM_SONGS_PARAMS = "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D"

REFUSAL_STATUSES = {401, 403, 429, 503}
REFUSAL_MARKERS = (
    "sign in to confirm",
    "not a bot",
    "too many requests",
    "consent.youtube.com",
    "unauthenticated",
    "captcha",
)

# 300 songs across 7 groups: (group, query, duration_secs, mark)
# Group targets:
#   no_official_upload: 60
#   classic_rock_editions: 50
#   current_pop: 45
#   short_or_common_artist: 40
#   explicit_and_clean: 35
#   not_english: 35
#   own_channel_live_and_clips: 35
EXPECTED_COUNTS = {
    "no_official_upload": 60,
    "classic_rock_editions": 50,
    "current_pop": 45,
    "short_or_common_artist": 40,
    "explicit_and_clean": 35,
    "not_english": 35,
    "own_channel_live_and_clips": 35,
}

# (query, secs, mark) per group. Durations are standard catalogue track lengths in seconds.
MANIFEST: dict[str, list[tuple[str, int, str]]] = {
    "no_official_upload": [
        ("Boards of Canada - Olson", 91, "unknown"),
        ("Burial - Archangel", 238, "unknown"),
        ("Sweet Trip - Dsco", 191, "unknown"),
        ("Panchiko - D>E>A>T>H>M>E>T>A>L", 261, "unknown"),
        ("Duster - Inside Out", 141, "unknown"),
        ("Duster - Gold Dust", 126, "unknown"),
        ("Have a Nice Life - Bloodhail", 340, "unknown"),
        ("Grouper - Heavy Water/I'd Rather Be Sleeping", 174, "unknown"),
        ("Fishmans - Long Season", 2116, "unknown"),
        ("Cortex - Huit Octobre 1971", 262, "unknown"),
        ("Nujabes - Feather", 175, "unknown"),
        ("Nujabes - Luv(sic) pt3", 336, "unknown"),
        ("J Dilla - Don't Cry", 119, "unknown"),
        ("Madvillain - Accordion", 118, "unknown"),
        ("MF DOOM - Doomsday", 298, "unknown"),
        ("Quasimoto - Low Class Conspiracy", 146, "unknown"),
        ("DJ Shadow - Midnight in a Perfect World", 302, "unknown"),
        ("RJD2 - Ghostwriter", 317, "unknown"),
        ("Bonobo - Kiara", 230, "unknown"),
        ("Four Tet - She Just Likes to Fight", 270, "unknown"),
        ("Floating Points - Silhouettes (I, II & III)", 642, "unknown"),
        ("Aphex Twin - Rhubarb", 464, "unknown"),
        ("Aphex Twin - Alberto Balsalm", 311, "unknown"),
        ("Autechre - Bike", 477, "unknown"),
        ("Squarepusher - Beep Street", 436, "unknown"),
        ("Bicep - Glue", 269, "unknown"),
        ("Ross from Friends - Talk to Me You'll Understand", 392, "unknown"),
        ("DJ Seinfeld - U", 358, "unknown"),
        ("Mall Grab - Liverpool Street in the Rain", 374, "unknown"),
        ("Overmono - So U Kno", 282, "unknown"),
        ("American Football - Never Meant", 268, "unknown"),
        ("Cap'n Jazz - Little League", 237, "unknown"),
        ("Mineral - Parking Lot", 231, "unknown"),
        ("Sunny Day Real Estate - In Circles", 298, "unknown"),
        ("Hum - Stars", 309, "unknown"),
        ("Failure - Another Space Song", 310, "unknown"),
        ("Swervedriver - Duel", 391, "unknown"),
        ("Chapterhouse - Pearl", 292, "unknown"),
        ("Lush - Sweetness and Light", 317, "unknown"),
        ("Drop Nineteens - Winona", 206, "unknown"),
        ("Galaxie 500 - Tugboat", 234, "unknown"),
        ("Codeine - Pea", 252, "unknown"),
        ("Bedhead - Bedside Table", 256, "unknown"),
        ("Red House Painters - Katy Song", 504, "unknown"),
        ("Songs: Ohia - Farewell Transmission", 442, "unknown"),
        ("Sparklehorse - Saint Mary", 238, "unknown"),
        ("Silver Jews - Random Rules", 240, "unknown"),
        ("Pavement - Harness Your Hopes - B-side", 207, "unknown"),
        ("Built to Spill - Carry the Zero", 344, "unknown"),
        ("Unwound - Corpse Pose", 263, "unknown"),
        ("Slint - Breadcrumb Trail", 355, "unknown"),
        ("Talk Talk - Ascension Day", 360, "unknown"),
        ("Bark Psychosis - Absent Friend", 500, "unknown"),
        ("Disco Inferno - Even the Sea Sides Against Us", 227, "unknown"),
        ("Stereolab - French Disko", 214, "unknown"),
        ("Broadcast - Come On Let's Go", 197, "unknown"),
        ("Pram - Penny Arcade", 233, "unknown"),
        ("The Microphones - I Want Wind to Blow", 332, "unknown"),
        ("Neutral Milk Hotel - Two-Headed Boy", 266, "unknown"),
        ("Elliott Smith - Between the Bars", 141, "unknown"),
    ],
    "classic_rock_editions": [
        ("Queen - Bohemian Rhapsody - Remastered 2011", 354, "unknown"),
        ("Queen - Don't Stop Me Now - Remastered 2011", 209, "unknown"),
        ("Queen - Somebody To Love - Remastered 2011", 296, "unknown"),
        ("The Beatles - Here Comes The Sun - Remastered 2009", 185, "unknown"),
        ("The Beatles - Come Together - Remastered 2009", 259, "unknown"),
        ("The Beatles - Strawberry Fields Forever - Remastered 2009", 247, "unknown"),
        ("The Beatles - Tomorrow Never Knows - Mono", 177, "unknown"),
        ("The Beatles - Penny Lane - Stereo", 180, "unknown"),
        ("The Beach Boys - Wouldn't It Be Nice - Mono", 153, "unknown"),
        ("The Beach Boys - God Only Knows - Stereo", 175, "unknown"),
        ("The Beach Boys - Good Vibrations - Remastered 2001", 217, "unknown"),
        ("David Bowie - \"Heroes\" - 2017 Remaster", 371, "unknown"),
        ("David Bowie - \"Heroes\" - Single Version", 216, "unknown"),
        ("David Bowie - Starman - 2012 Remaster", 254, "unknown"),
        ("David Bowie - Life on Mars? - 2015 Remaster", 235, "unknown"),
        ("David Bowie - Space Oddity - 2015 Remaster", 318, "unknown"),
        ("David Bowie - Ziggy Stardust - 2012 Remaster", 193, "unknown"),
        ("The Rolling Stones - (I Can't Get No) Satisfaction - Mono Version", 222, "unknown"),
        ("The Rolling Stones - Paint It, Black - Mono", 202, "unknown"),
        ("The Rolling Stones - Gimme Shelter - Remastered 2019", 270, "unknown"),
        ("The Rolling Stones - Sympathy For The Devil - 50th Anniversary Edition", 378, "unknown"),
        ("Pink Floyd - Time - 2011 Remastered Version", 413, "unknown"),
        ("Pink Floyd - Comfortably Numb - 2011 Remastered Version", 382, "unknown"),
        ("Pink Floyd - Wish You Were Here - 2011 Remastered Version", 334, "unknown"),
        ("Led Zeppelin - Stairway to Heaven - Remaster", 482, "unknown"),
        ("Led Zeppelin - Kashmir - Remaster", 517, "unknown"),
        ("Led Zeppelin - Immigrant Song - Remaster", 146, "unknown"),
        ("Fleetwood Mac - Dreams - 2004 Remaster", 257, "unknown"),
        ("Fleetwood Mac - The Chain - 2004 Remaster", 270, "unknown"),
        ("Fleetwood Mac - Landslide - 2004 Remaster", 199, "unknown"),
        ("Journey - Don't Stop Believin' - 2022 Remaster", 250, "unknown"),
        ("Journey - Separate Ways (Worlds Apart) - 2024 Remaster", 325, "unknown"),
        ("Bob Dylan - Like a Rolling Stone - Mono", 373, "unknown"),
        ("Bob Dylan - Tangled Up in Blue - Original Version", 342, "unknown"),
        ("The Doors - Light My Fire - Single Version", 172, "unknown"),
        ("The Doors - Light My Fire - Album Version", 426, "unknown"),
        ("The Doors - Riders on the Storm - 2017 Remaster", 434, "unknown"),
        ("Jimi Hendrix - Purple Haze - Stereo Mix", 170, "unknown"),
        ("Jimi Hendrix - All Along the Watchtower - 2010 Remaster", 240, "unknown"),
        ("The Who - Baba O'Riley - Original Album Version", 300, "unknown"),
        ("The Who - Won't Get Fooled Again - Single Edit", 218, "unknown"),
        ("The Kinks - Waterloo Sunset - Mono", 195, "unknown"),
        ("The Velvet Underground - Sunday Morning - Stereo", 174, "unknown"),
        ("Cream - Sunshine Of Your Love - Mono", 250, "unknown"),
        ("Eagles - Hotel California - 2013 Remaster", 391, "unknown"),
        ("Talking Heads - Once in a Lifetime - 2005 Remaster", 259, "unknown"),
        ("Talking Heads - Psycho Killer - Live - 2023 Remaster", 264, "unknown"),
        ("Queen - We Will Rock You - Live - Remastered 2011", 195, "unknown"),
        ("The Rolling Stones - Midnight Rambler - Live - Remastered", 545, "unknown"),
        ("The Beatles - Let It Be - 2021 Mix", 243, "unknown"),
    ],
    "current_pop": [
        ("The Weeknd - Blinding Lights", 200, "unknown"),
        ("The Weeknd - Save Your Tears", 215, "unknown"),
        ("Dua Lipa - Levitating", 203, "unknown"),
        ("Dua Lipa - Don't Start Now", 183, "unknown"),
        ("Taylor Swift - Anti-Hero", 200, "unknown"),
        ("Taylor Swift - Cruel Summer", 178, "unknown"),
        ("Taylor Swift - Love Story (Taylor's Version)", 235, "unknown"),
        ("Olivia Rodrigo - drivers license", 242, "unknown"),
        ("Olivia Rodrigo - vampire", 219, "unknown"),
        ("Billie Eilish - Birds of a Feather", 210, "unknown"),
        ("Billie Eilish - bad guy", 194, "unknown"),
        ("Sabrina Carpenter - Espresso", 175, "unknown"),
        ("Sabrina Carpenter - Please Please Please", 186, "unknown"),
        ("Chappell Roan - Good Luck, Babe!", 218, "unknown"),
        ("Chappell Roan - Pink Pony Club", 258, "unknown"),
        ("Charli xcx - 360", 133, "unknown"),
        ("Charli xcx - Apple", 151, "unknown"),
        ("Harry Styles - As It Was", 167, "unknown"),
        ("Harry Styles - Watermelon Sugar", 174, "unknown"),
        ("Ariana Grande - we can't be friends (wait for your love)", 228, "unknown"),
        ("Ariana Grande - 7 rings", 178, "unknown"),
        ("SZA - Kill Bill", 153, "unknown"),
        ("SZA - Snooze", 201, "unknown"),
        ("Doja Cat - Paint The Town Red", 230, "unknown"),
        ("Doja Cat - Say So", 237, "unknown"),
        ("Miley Cyrus - Flowers", 200, "unknown"),
        ("Tate McRae - greedy", 131, "unknown"),
        ("Benson Boone - Beautiful Things", 180, "unknown"),
        ("Teddy Swims - Lose Control", 210, "unknown"),
        ("Hozier - Too Sweet", 251, "unknown"),
        ("Gracie Abrams - That's So True", 166, "unknown"),
        ("Lana Del Rey - Summertime Sadness", 265, "unknown"),
        ("Post Malone - Circles", 215, "unknown"),
        ("Bruno Mars - Locked out of Heaven", 233, "unknown"),
        ("Lady Gaga, Bruno Mars - Die With A Smile", 251, "unknown"),
        ("Beyoncé - TEXAS HOLD 'EM", 233, "unknown"),
        ("Rihanna - Umbrella", 275, "unknown"),
        ("Adele - Easy On Me", 224, "unknown"),
        ("Ed Sheeran - Shape of You", 233, "unknown"),
        ("Coldplay - Viva La Vida", 242, "unknown"),
        ("Imagine Dragons - Believer", 204, "unknown"),
        ("Glass Animals - Heat Waves", 238, "unknown"),
        ("Steve Lacy - Bad Habit", 232, "unknown"),
        ("Tame Impala - The Less I Know The Better", 216, "unknown"),
        ("Arctic Monkeys - Do I Wanna Know?", 272, "unknown"),
    ],
    "short_or_common_artist": [
        ("Air - La Femme d'Argent", 430, "unknown"),
        ("Air - Sexy Boy", 298, "unknown"),
        ("Low - Lullaby", 585, "unknown"),
        ("Low - Sunflower", 277, "unknown"),
        ("Yes - Roundabout", 513, "unknown"),
        ("Yes - Owner of a Lonely Heart", 269, "unknown"),
        ("Live - Lightning Crashes", 325, "unknown"),
        ("Live - I Alone", 231, "unknown"),
        ("Tool - Schism", 406, "unknown"),
        ("Tool - Sober", 306, "unknown"),
        ("Fuel - Hemorrhage (In My Hands)", 236, "unknown"),
        ("Blur - Song 2", 122, "unknown"),
        ("Cake - The Distance", 180, "unknown"),
        ("Beck - Loser", 235, "unknown"),
        ("Sade - Smooth Operator", 298, "unknown"),
        ("Cher - Believe", 239, "unknown"),
        ("Seal - Kiss from a Rose", 288, "unknown"),
        ("Moby - Porcelain", 241, "unknown"),
        ("P!nk - So What", 215, "unknown"),
        ("Mø - Final Song", 235, "unknown"),
        ("Ren - Hi Ren", 522, "unknown"),
        ("U2 - With Or Without You", 296, "unknown"),
        ("a-ha - Take on Me", 225, "unknown"),
        ("Bush - Glycerine", 266, "unknown"),
        ("Hole - Celebrity Skin", 162, "unknown"),
        ("Korn - Freak On a Leash", 255, "unknown"),
        ("Muse - Supermassive Black Hole", 209, "unknown"),
        ("Dido - Thank You", 217, "unknown"),
        ("Lorde - Royals", 190, "unknown"),
        ("Asia - Heat Of The Moment", 230, "unknown"),
        ("Heart - Barracuda", 262, "unknown"),
        ("Spoon - The Underdog", 222, "unknown"),
        ("Free - All Right Now", 332, "unknown"),
        ("Rush - Tom Sawyer", 274, "unknown"),
        ("KISS - I Was Made For Lovin' You", 271, "unknown"),
        ("The Cars - Just What I Needed", 225, "unknown"),
        ("Ride - Vapour Trail", 258, "unknown"),
        ("Clean Bandit - Rather Be", 227, "unknown"),
        ("The The - This Is the Day", 301, "unknown"),
        ("H.E.R. - Best Part", 209, "unknown"),
    ],
    "explicit_and_clean": [
        ("Kendrick Lamar - HUMBLE.", 177, "explicit"),
        ("Kendrick Lamar - HUMBLE.", 177, "clean"),
        ("Kendrick Lamar - Not Like Us", 274, "explicit"),
        ("Kendrick Lamar - Not Like Us", 274, "clean"),
        ("Kendrick Lamar - DNA.", 185, "explicit"),
        ("Kendrick Lamar - DNA.", 185, "clean"),
        ("Travis Scott - SICKO MODE", 312, "explicit"),
        ("Travis Scott - SICKO MODE", 312, "clean"),
        ("Travis Scott - goosebumps", 243, "explicit"),
        ("Travis Scott - goosebumps", 243, "clean"),
        ("Drake - God's Plan", 198, "explicit"),
        ("Drake - God's Plan", 198, "clean"),
        ("Drake - Rich Flex", 239, "explicit"),
        ("Drake - Rich Flex", 239, "clean"),
        ("Eminem - Lose Yourself", 326, "explicit"),
        ("Eminem - Lose Yourself", 326, "clean"),
        ("Eminem - Without Me", 290, "explicit"),
        ("Eminem - Without Me", 290, "clean"),
        ("Kanye West - Stronger", 311, "explicit"),
        ("Kanye West - Stronger", 311, "clean"),
        ("Kanye West - Gold Digger", 207, "explicit"),
        ("Kanye West - Gold Digger", 207, "clean"),
        ("Playboi Carti - Magnolia", 181, "explicit"),
        ("Playboi Carti - Magnolia", 181, "clean"),
        ("Future - Mask Off", 204, "explicit"),
        ("Future - Mask Off", 204, "clean"),
        ("Cardi B - Bodak Yellow", 223, "explicit"),
        ("Cardi B - Bodak Yellow", 223, "clean"),
        ("Megan Thee Stallion - Savage", 155, "explicit"),
        ("Megan Thee Stallion - Savage", 155, "clean"),
        ("CeeLo Green - Fuck You", 223, "explicit"),
        ("CeeLo Green - Forget You", 223, "clean"),
        ("Olivia Rodrigo - good 4 u", 178, "explicit"),
        ("Sabrina Carpenter - Please Please Please", 186, "explicit"),
        ("Sabrina Carpenter - Please Please Please", 186, "clean"),
    ],
    "not_english": [
        ("YOASOBI - アイドル", 213, "unknown"),
        ("YOASOBI - 夜に駆ける", 261, "unknown"),
        ("Kenshi Yonezu - Lemon", 255, "unknown"),
        ("Ado - うっせぇわ", 206, "unknown"),
        ("King Gnu - 白日", 276, "unknown"),
        ("Official HIGE DANdism - Pretender", 326, "unknown"),
        ("Utada Hikaru - First Love", 257, "unknown"),
        ("RADWIMPS - 前前前世", 285, "unknown"),
        ("BTS - 봄날", 274, "unknown"),
        ("IU - 밤편지", 253, "unknown"),
        ("NewJeans - Hype Boy", 179, "unknown"),
        ("BLACKPINK - 뚜두뚜두 (DDU-DU DDU-DU)", 209, "unknown"),
        ("AKMU - 어떻게 이별까지 사랑하겠어, 널 사랑하는 거지", 290, "unknown"),
        ("Bad Bunny - Tití Me Preguntó", 243, "unknown"),
        ("Bad Bunny, Jhayco - DÁKITI", 205, "unknown"),
        ("ROSALÍA - DESPECHÁ", 157, "unknown"),
        ("ROSALÍA - MALAMENTE", 150, "unknown"),
        ("Karol G - PROVENZA", 210, "unknown"),
        ("Peso Pluma - Ella Baila Sola", 165, "unknown"),
        ("Soda Stereo - De Música Ligera", 212, "unknown"),
        ("Stromae - Papaoutai", 232, "unknown"),
        ("Stromae - Alors on danse", 206, "unknown"),
        ("Indila - Dernière danse", 213, "unknown"),
        ("Édith Piaf - La Vie en rose", 187, "unknown"),
        ("Angèle - Balance ton quoi", 189, "unknown"),
        ("Rammstein - Du hast", 235, "unknown"),
        ("Nena - 99 Luftballons", 231, "unknown"),
        ("Peter Fox - Haus am See", 216, "unknown"),
        ("Кино - Группа крови", 285, "unknown"),
        ("Молчат Дома - Судно (Борис Рыжий)", 141, "unknown"),
        ("Sigur Rós - Hoppípolla", 268, "unknown"),
        ("A.R. Rahman - Chaiyya Chaiyya", 414, "unknown"),
        ("Arijit Singh - Tum Hi Ho", 262, "unknown"),
        ("Tom Jobim, Elis Regina - Águas de Março", 213, "unknown"),
        ("Amr Diab - Tamally Maak", 269, "unknown"),
    ],
    "own_channel_live_and_clips": [
        ("Michael Jackson - Billie Jean", 294, "unknown"),
        ("Michael Jackson - Thriller", 357, "unknown"),
        ("Queen - Radio Ga Ga", 348, "unknown"),
        ("Radiohead - Creep", 238, "unknown"),
        ("Radiohead - Weird Fishes/Arpeggi", 318, "unknown"),
        ("Nirvana - Smells Like Teen Spirit", 301, "unknown"),
        ("Nirvana - The Man Who Sold The World", 261, "unknown"),
        ("Pearl Jam - Black", 343, "unknown"),
        ("Metallica - Nothing Else Matters", 388, "unknown"),
        ("Metallica - Master of Puppets", 515, "unknown"),
        ("AC/DC - Thunderstruck", 292, "unknown"),
        ("Guns N' Roses - November Rain", 537, "unknown"),
        ("Red Hot Chili Peppers - Californication", 329, "unknown"),
        ("Linkin Park - Numb", 185, "unknown"),
        ("Linkin Park - In the End", 216, "unknown"),
        ("Green Day - Boulevard of Broken Dreams", 262, "unknown"),
        ("Foo Fighters - Everlong", 250, "unknown"),
        ("Adele - Someone Like You", 285, "unknown"),
        ("Adele - Rolling in the Deep", 228, "unknown"),
        ("Amy Winehouse - Back to Black", 241, "unknown"),
        ("John Mayer - Slow Dancing in a Burning Room", 242, "unknown"),
        ("Daft Punk - Get Lucky", 369, "unknown"),
        ("Daft Punk - One More Time", 320, "unknown"),
        ("Fred again.. - Delilah (pull me out of this)", 250, "unknown"),
        ("Khruangbin - Time (You and I)", 342, "unknown"),
        ("Anderson .Paak - Come Down", 176, "unknown"),
        ("Mac Miller - 2009", 347, "unknown"),
        ("Tiny Moving Parts - Caution", 192, "unknown"),
        ("Paramore - Misery Business", 211, "unknown"),
        ("The Killers - Mr. Brightside", 222, "unknown"),
        ("Oasis - Wonderwall", 258, "unknown"),
        ("Coldplay - Fix You", 295, "unknown"),
        ("Toto - Africa", 295, "unknown"),
        ("Prince - Purple Rain", 521, "unknown"),
        ("Whitney Houston - I Will Always Love You", 271, "unknown"),
    ],
}


class RefusalError(RuntimeError):
    """Raised immediately when YouTube refuses or throttles requests."""


def check_manifest() -> list[tuple[str, str, int, str]]:
    rows: list[tuple[str, str, int, str]] = []
    for group, expected in EXPECTED_COUNTS.items():
        items = MANIFEST.get(group, [])
        if len(items) != expected:
            raise ValueError(f"Group {group}: expected {expected} songs, found {len(items)}")
        for query, secs, mark in items:
            rows.append((group, query, secs, mark))
    return rows


def post_json(url: str, body: dict[str, Any], timeout: float = 15.0) -> dict[str, Any]:
    data = json.dumps(body).encode("utf-8")
    req = urllib.request.Request(
        url,
        data=data,
        headers={
            "Content-Type": "application/json",
            "User-Agent": "Mozilla/5.0",
            "Accept-Language": "en-US,en;q=0.9",
        },
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            status = resp.status
            raw = resp.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as exc:
        raw = exc.read().decode("utf-8", errors="replace") if exc.fp else ""
        if exc.code in REFUSAL_STATUSES:
            raise RefusalError(f"HTTP {exc.code} from {url}") from exc
        raise RuntimeError(f"HTTP {exc.code} from {url}: {raw[:200]}") from exc
    if status in REFUSAL_STATUSES:
        raise RefusalError(f"HTTP {status} from {url}")
    low = raw.lower()
    for marker in REFUSAL_MARKERS:
        if marker in low:
            raise RefusalError(f"Refusal marker {marker!r} in response from {url}")
    return json.loads(raw)


def find_key(node: Any, key: str, out: list[Any]) -> None:
    if isinstance(node, dict):
        if key in node:
            out.append(node[key])
        for v in node.values():
            find_key(v, key, out)
    elif isinstance(node, list):
        for item in node:
            find_key(item, key, out)


def runs_text(obj: Any) -> str:
    if not isinstance(obj, dict):
        return ""
    if "simpleText" in obj and isinstance(obj["simpleText"], str):
        return obj["simpleText"]
    runs = obj.get("runs")
    if isinstance(runs, list):
        return "".join(r.get("text", "") for r in runs if isinstance(r, dict))
    return ""


def parse_web(payload: dict[str, Any], limit: int = 12) -> list[list[str]]:
    renderers: list[Any] = []
    find_key(payload, "videoRenderer", renderers)
    out: list[list[str]] = []
    for r in renderers:
        if not isinstance(r, dict):
            continue
        vid = r.get("videoId")
        if not isinstance(vid, str) or len(vid) != 11:
            continue
        title = runs_text(r.get("title"))
        by = runs_text(r.get("ownerText")) or runs_text(r.get("longBylineText"))
        length = runs_text(r.get("lengthText"))
        views = runs_text(r.get("viewCountText"))
        if not length:
            continue
        out.append([vid, title, by, length, views])
        if len(out) >= limit:
            break
    return out


def parse_ytm_songs(payload: dict[str, Any], limit: int = 20) -> list[list[Any]]:
    renderers: list[Any] = []
    find_key(payload, "musicResponsiveListItemRenderer", renderers)
    out: list[list[Any]] = []
    for r in renderers:
        if not isinstance(r, dict):
            continue
        vid = r.get("playlistItemData", {}).get("videoId")
        if not isinstance(vid, str) or len(vid) != 11:
            continue
        cols = r.get("flexColumns") or []
        col = lambda i: runs_text(cols[i].get("musicResponsiveListItemFlexColumnRenderer", {}).get("text")) if i < len(cols) else ""
        badges = r.get("badges") or []
        explicit = any(
            isinstance(b, dict)
            and b.get("musicInlineBadgeRenderer", {}).get("icon", {}).get("iconType") == "MUSIC_EXPLICIT_BADGE"
            for b in badges
        )
        out.append([vid, col(0), col(1), col(2), explicit])
        if len(out) >= limit:
            break
    return out


def query_web(query: str) -> list[list[str]]:
    body = {
        "query": query,
        "params": WEB_PARAMS,
        "context": {"client": {"clientName": "WEB", "clientVersion": "2.20250101.01.00", "hl": "en", "gl": "US"}},
    }
    return parse_web(post_json(WEB_SEARCH_URL, body))


def query_ytm_songs(query: str) -> list[list[Any]]:
    body = {
        "query": query,
        "params": YTM_SONGS_PARAMS,
        "context": {"client": {"clientName": "WEB_REMIX", "clientVersion": "1.20250101.01.00", "hl": "en", "gl": "US"}},
    }
    return parse_ytm_songs(post_json(YTM_SEARCH_URL, body))


def load_corpus(path: Path) -> list[dict[str, Any]]:
    if not path.exists():
        return []
    return json.loads(path.read_text(encoding="utf-8"))


def save_corpus_atomic(path: Path, entries: list[dict[str, Any]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + ".tmp")
    tmp.write_text(json.dumps(entries, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    os.replace(tmp, path)


def pace(delay: float, jitter: float) -> None:
    wait = max(1.0, delay) + random.uniform(0.0, max(0.0, jitter))
    time.sleep(wait)


def cmd_status(corpus_path: Path | None) -> int:
    rows = check_manifest()
    recorded = load_corpus(corpus_path) if corpus_path else []
    by_key = {(e["group"], e["query"], e["secs"], e["mark"]): e for e in recorded}
    print(f"Manifest: {len(rows)} songs across {len(EXPECTED_COUNTS)} groups")
    for group, expected in EXPECTED_COUNTS.items():
        rec_n = sum(1 for r in rows if r[0] == group and r in by_key)
        lbl_n = sum(1 for r in rows if r[0] == group and r in by_key and by_key[r].get("should") is not None)
        print(f"  {group:28s}: {expected:3d} planned | {rec_n:3d} recorded | {lbl_n:3d} labeled")
    return 0


def cmd_record(args: argparse.Namespace) -> int:
    if not args.run:
        print("Refusing to hit YouTube without --run. Inspect with `status` first, then pass `--run` when ready.", file=sys.stderr)
        return 2
    rows = check_manifest()
    out_path = Path(args.out)
    entries = load_corpus(out_path)
    done = {(e["group"], e["query"], e["secs"], e["mark"]) for e in entries}
    pending = [r for r in rows if r not in done]
    if args.max_songs > 0:
        pending = pending[: args.max_songs]
    print(f"Recording {len(pending)} songs (already have {len(done)}/{len(rows)}), delay={args.delay}s + 0..{args.jitter}s jitter")

    consecutive_failures = 0
    for idx, (group, query, secs, mark) in enumerate(pending, 1):
        try:
            web = query_web(query)
            pace(args.delay, args.jitter)
            songs = query_ytm_songs(query)
        except RefusalError as exc:
            print(f"STOPPED on refusal at {idx}/{len(pending)} ({query}): {exc}", file=sys.stderr)
            save_corpus_atomic(out_path, entries)
            return 3
        except Exception as exc:
            consecutive_failures += 1
            print(f"Warning ({consecutive_failures}/3) on {query}: {exc}", file=sys.stderr)
            if consecutive_failures >= 3:
                print("STOPPED after 3 consecutive errors to avoid hammering YouTube.", file=sys.stderr)
                save_corpus_atomic(out_path, entries)
                return 4
            pace(args.delay * 2, args.jitter)
            continue

        if not web and not songs:
            consecutive_failures += 1
            print(f"Warning ({consecutive_failures}/3): empty answer for {query}", file=sys.stderr)
            if consecutive_failures >= 3:
                print("STOPPED after 3 consecutive empty answers (possible soft throttle).", file=sys.stderr)
                save_corpus_atomic(out_path, entries)
                return 4
        else:
            consecutive_failures = 0
            entries.append(
                {
                    "group": group,
                    "query": query,
                    "secs": secs,
                    "mark": mark,
                    "recorded_at": dt.datetime.now(dt.timezone.utc).isoformat(),
                    "web": web,
                    "songs": songs,
                    # Filled by `label` BEFORE any matcher sees this list.
                    "should": None,
                    "acceptable": [],
                    "labeled_before_match": False,
                    "labeled_at": None,
                }
            )
            save_corpus_atomic(out_path, entries)
            print(f"[{len(entries)}/{len(rows)}] recorded {group}: {query} (web={len(web)}, songs={len(songs)})")

        if idx < len(pending):
            pace(args.delay, args.jitter)

    print(f"Done: {len(entries)}/{len(rows)} recorded in {out_path}")
    return 0


def cmd_label(args: argparse.Namespace) -> int:
    corpus_path = Path(args.corpus)
    entries = load_corpus(corpus_path)
    if not entries:
        print(f"No entries in {corpus_path}", file=sys.stderr)
        return 1
    for i, entry in enumerate(entries):
        if entry.get("should") is not None and not args.relabel:
            continue
        print("\n" + "=" * 72)
        print(f"[{i + 1}/{len(entries)}] group={entry['group']} | mark={entry['mark']} | length={entry['secs']}s")
        print(f"Query: {entry['query']}")
        print("-- YouTube Music Songs (raw order, no matcher scores) --")
        for idx, row in enumerate(entry.get("songs", [])):
            badge = " [E]" if row[4] else ""
            print(f"  s{idx:<2d} {row[0]} | {row[1]}{badge} | {row[2]} | {row[3]}")
        print("-- YouTube Web Search (raw order, no matcher scores) --")
        for idx, row in enumerate(entry.get("web", [])):
            print(f"  w{idx:<2d} {row[0]} | {row[1]} | {row[2]} | {row[3]} | {row[4]}")
        ans = input("Best choice (sN / wN / '-' for none / 'q' to save & quit): ").strip()
        if ans.lower() == "q":
            break
        resolved = resolve_pick(entry, ans)
        if resolved is None:
            print("Unrecognised choice; skipping.")
            continue
        extra = input("Other acceptable studio IDs (comma-separated sN/wN, or Enter for none): ").strip()
        acceptable = []
        if extra:
            for part in extra.split(","):
                rid = resolve_pick(entry, part.strip())
                if rid and rid != "-" and rid != resolved:
                    acceptable.append(rid)
        entry["should"] = resolved
        entry["acceptable"] = acceptable
        entry["labeled_before_match"] = True
        entry["labeled_at"] = dt.datetime.now(dt.timezone.utc).isoformat()
        save_corpus_atomic(corpus_path, entries)
    print(f"Saved labels to {corpus_path}")
    return 0


def resolve_pick(entry: dict[str, Any], pick: str) -> str | None:
    if pick == "-":
        return "-"
    if len(pick) >= 2 and pick[0] in ("s", "w") and pick[1:].isdigit():
        idx = int(pick[1:])
        rows = entry["songs"] if pick[0] == "s" else entry["web"]
        if 0 <= idx < len(rows):
            return rows[idx][0]
    return None


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Record and blindly label a 300-song real matcher corpus.")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_status = sub.add_parser("status", help="Validate the 300-song manifest and show recorded/labeled counts (offline).")
    p_status.add_argument("--corpus", type=Path, default=None, help="Optional corpus JSON to inspect progress.")

    p_record = sub.add_parser("record", help="Slowly record YouTube web + YouTube Music lists (requires --run).")
    p_record.add_argument("--run", action="store_true", help="Explicit confirmation to perform live network lookups.")
    p_record.add_argument("--out", default="tests/fixtures/match-corpus-300.json", help="Output JSON path.")
    p_record.add_argument("--delay", type=float, default=8.0, help="Base seconds between requests (default: 8.0).")
    p_record.add_argument("--jitter", type=float, default=3.0, help="Random extra seconds per request (default: 3.0).")
    p_record.add_argument("--max-songs", type=int, default=0, help="Stop after recording N songs (0 = all remaining).")

    p_label = sub.add_parser("label", help="Blinded interactive labeling before running any matcher.")
    p_label.add_argument("--corpus", required=True, help="Recorded corpus JSON path.")
    p_label.add_argument("--relabel", action="store_true", help="Re-prompt songs that already have a label.")

    args = parser.parse_args(argv)
    if args.cmd == "status":
        return cmd_status(args.corpus)
    if args.cmd == "record":
        return cmd_record(args)
    if args.cmd == "label":
        return cmd_label(args)
    return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
