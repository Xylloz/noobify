#!/usr/bin/env python3
"""Writes the lyrics-sync regression corpus (tests/fixtures/lyrics-corpus/*.json).

Each case is a song's lyrics as a lyrics site times them (to the record), the
captions of the video or upload it is heard from (YouTube's json3, as `captions::read`
takes them), what the video's sound says of where the song lies in it (`prior`, the
waveform pieces of `video::line_up`, when there is a record to compare with), and when
each line is truly sung there (`truth`; null for a line the video cuts out).

The words are made up for the corpus (no song's own), built the way songs are: verses,
a chorus heard three times, a bridge. What is hard about real videos is put in on
purpose: skits and scenes that stop the song mid-way, a verse cut, an intro, YouTube's
speech recognition mishearing and dropping words (the first word of a line too),
captions without accents for words written with them, Japanese and Chinese captions
in pieces of a few characters, and line-timed captions written by the uploader.

Deterministic: run it again and the files come out the same. `cargo test corpus`
reads them (see `captions::tests::the_regression_corpus`).

    python3 scripts/gen-lyrics-corpus.py
"""

import json
import os
import random
import unicodedata

OUT = os.path.join(os.path.dirname(__file__), "..", "tests", "fixtures", "lyrics-corpus")

VOCAB = {
    "en": "money city night light heart cold road dream fire street block corner flow verse beat crown gold real fake trust bridge river summer winter mirror shadow silver engine rhythm thunder pocket window promise ticket kitchen hustle grind pressure motion ocean rocket velvet diamond paper chain rain pain gain game name frame flame came same time line mind grind shine sign rise skies eyes lies ride side pride wide stay play pay way day say".split(),
    "en_small": "i you we they my your the a to in on of and but so we're it's i'm".split(),
    "es": "corazón canción mañana sueño pasión noche luna fuego camino ciudad tiempo vida amor también allá aquí después mirada dolor calor besos piel olvidar bailar cantar volver quiero siento nunca siempre más cómo dónde está será sería todavía".split(),
    "es_small": "yo tú mi tu el la de en que y no se me te".split(),
    "pt": "coração saudade você então não lá mar céu noite sonho cidade caminho tempo vida amor também depois olhar dor calor beijo pele esquecer dançar cantar voltar quero sinto nunca sempre mais estrela canção ninguém".split(),
    "pt_small": "eu tu meu teu o a de em que e se me te um".split(),
    "ko": "사랑 너를 기억해 하늘 별 꿈 오늘 밤 우리 함께 눈물 마음 영원히 다시 바람 거리 노래 시간 약속 손을 잡고 걸어가 빛나는 너의 나의 그날 처럼 계속 춤을 추고 싶어".split(),
    "ja": "夜 空 君 僕 夢 光 心 風 ずっと いつも 歩いて 消えて 届け 笑顔 涙 明日 世界 季節 花 星 声 走る 見つけた 抱きしめて 忘れない 遠く 近く 未来 記憶 青い 白い".split(),
    "ja_small": "の に を が は で と も".split(),
    "zh": "爱 你 我 夜空 梦想 风 回忆 永远 城市 眼泪 温柔 等待 时间 远方 月亮 星星 天空 心跳 微笑 离开 拥抱 晚安 世界 故事 青春".split(),
    "zh_small": "的 了 在 是 和 也 就".split(),
}
SKIT = "yo what's up man listen hold on wait no way come here look at this okay alright let's go where you at who's that".split()
JOINED = {"ja", "zh"}


def strip_accents(s):
    return "".join(c for c in unicodedata.normalize("NFD", s) if unicodedata.category(c) != "Mn")


def make_line(rng, lang, words):
    big, small = VOCAB[lang], VOCAB.get(lang + "_small", [])
    out = []
    for k in range(words):
        out.append(rng.choice(small) if small and rng.random() < 0.35 and k > 0 else rng.choice(big))
    return ("" if lang in JOINED else " ").join(out)


def song_lines(rng, lang, rap):
    """Verse, chorus, verse, chorus, bridge, chorus: (text, length on the record in ms)."""
    words = (8, 12) if rap else (4, 7)
    if lang in JOINED:
        words = (3, 5)
    if lang == "ko":
        words = (3, 5)
    verse = lambda n: [make_line(rng, lang, rng.randint(*words)) for _ in range(n)]
    chorus = verse(4)
    parts = verse(8) + chorus + verse(8) + chorus + verse(4) + chorus
    lines = []
    for text in parts:
        n = len(text) if lang in JOINED else len(text.split())
        each = (210 if rap else 330) if lang not in JOINED else 260
        lines.append((text, max(1600, n * each + rng.randint(200, 900))))
    return lines


def captions(rng, lang, sung, auto, mishear, drop, extra):
    """json3 events for the lines `sung` [(truth ms, text, length)] plus `extra` talk
    [(ms, words)] that is no line of the song."""
    events = []
    for at, text, length in sung:
        if lang in ("es", "pt") and rng.random() < 0.7:
            text = strip_accents(text)
        if not auto:
            events.append({"tStartMs": at + rng.randint(-40, 40), "dDurationMs": length, "segs": [{"utf8": text}]})
            continue
        if lang in JOINED:
            chars = list(text)
            pieces, i = [], 0
            while i < len(chars):
                k = rng.randint(2, 4)
                pieces.append("".join(chars[i:i + k]))
                i += k
            per = length // max(1, len(pieces))
            segs = []
            for k, piece in enumerate(pieces):
                if rng.random() < mishear:
                    piece = "".join(rng.choice(VOCAB[lang])[0] if rng.random() < 0.5 else c for c in piece)
                if rng.random() < drop:
                    continue
                segs.append({"utf8": piece, "tOffsetMs": max(0, k * per + rng.randint(-60, 60))})
        else:
            ws = text.split()
            per = length // max(1, len(ws))
            segs = []
            for k, w in enumerate(ws):
                first = k == 0
                if rng.random() < (mishear * 1.6 if first else mishear):
                    w = rng.choice(VOCAB[lang])
                if rng.random() < (drop * 1.5 if first else drop):
                    continue
                segs.append({"utf8": ("" if k == 0 else " ") + w, "tOffsetMs": max(0, k * per + rng.randint(-70, 70))})
        if segs:
            base = segs[0]["tOffsetMs"]
            for s in segs:
                s["tOffsetMs"] -= base
            events.append({"tStartMs": at + base, "dDurationMs": length, "segs": segs})
    for at, words in extra:
        segs = [{"utf8": (" " if k else "") + w, "tOffsetMs": k * 300} for k, w in enumerate(words)]
        events.append({"tStartMs": at, "dDurationMs": 300 * len(words), "segs": segs})
    events.sort(key=lambda e: e["tStartMs"])
    return {"events": events}


def case(seed, name, lang, kind, rap=False, auto=True, mishear=0.15, drop=0.08, intro=0, skits=(), cut=None, prior=True, untimed=False, lrc_noise=80):
    rng = random.Random(seed)
    lines = song_lines(rng, lang, rap)
    # On the record: one line after another, with breaths between.
    real, t = [], 8000 + rng.randint(0, 6000)
    for text, length in lines:
        real.append(t)
        t += length + rng.randint(150, 1400)
    # In the video: an intro, skits that stop the song at a line (song resumes after),
    # and a verse the video leaves out.
    shift, pieces = intro, [(0, intro)]
    truth, sung, extra = [], [], []
    for i, (text, length) in enumerate(lines):
        for at_line, secs in skits:
            if i == at_line:
                # The talk of the skit, between the line before and this one.
                start = real[i] + shift - 300
                extra.extend((start + 500 + k * 2000, [rng.choice(SKIT) for _ in range(4)]) for k in range(max(1, secs // 2 - 1)))
                shift += secs * 1000
                pieces.append((real[i] - 300, shift))
        if cut and cut[0] <= i < cut[1]:
            truth.append(None)
            if i == cut[1] - 1:
                gone = real[cut[1]] - real[cut[0]]
                shift -= gone
                pieces.append((real[cut[1]] - 300, shift))
            continue
        at = real[i] + shift
        truth.append(at)
        sung.append((at, text, length))
    caps = captions(rng, lang, sung, auto, mishear, drop, extra)
    written_times = [None if untimed else max(0, r + rng.randint(-lrc_noise, lrc_noise)) for r in real]
    return {
        "name": name,
        "lang": lang,
        "kind": kind,
        "mode": "place" if untimed else "align",
        "written": not auto,
        "lyrics": [[w, text] for w, (text, _) in zip(written_times, lines)],
        "captions": caps,
        "prior": [list(p) for p in pieces] if prior and not untimed else [],
        "truth": truth,
    }


def record_case():
    """A SoundCloud reupload: the uploader isn't the artist, the title names both; the
    lyrics site's entries for the song, of which the one as long as the upload keeps
    its times (and so is the record's own clock, no drift)."""
    rng = random.Random(77)
    lines = song_lines(rng, "en", False)
    real, t = [], 6000
    for text, length in lines:
        real.append(t)
        t += length + 500
    lrc = "\n".join(f"[{r // 60000:02d}:{r % 60000 / 1000:05.2f}] {text}" for r, (text, _) in zip(real, lines))
    entries = [
        {"trackName": "Paper Lanterns", "artistName": "Juniper Vale", "duration": 214.0, "syncedLyrics": lrc, "plainLyrics": "\n".join(x for x, _ in lines)},
        {"trackName": "Paper Lanterns (Live)", "artistName": "Juniper Vale", "duration": 251.0, "syncedLyrics": lrc, "plainLyrics": "x"},
        {"trackName": "Paper Lanterns", "artistName": "Someone Else", "duration": 214.0, "syncedLyrics": "[00:01.00] not it", "plainLyrics": "not it"},
    ]
    return {
        "name": "sc-reupload-artist-title",
        "lang": "en",
        "kind": "soundcloud",
        "mode": "record",
        "upload": {"name": "Juniper Vale - Paper Lanterns (free download)", "uploader": "lofi archive 24/7", "secs": 215.5},
        "entries": entries,
        "lyrics": [[None, x] for x, _ in lines],
        "truth": [round(r / 10) * 10 for r in real],
    }


CASES = [
    lambda: case(101, "en-rap-skit-and-intro", "en", "mv", rap=True, intro=14000, skits=[(12, 22)]),
    lambda: case(102, "en-rap-two-skits", "en", "mv", rap=True, intro=6000, skits=[(9, 12), (25, 18)]),
    lambda: case(103, "en-rap-cut-verse", "en", "mv", rap=True, intro=9000, cut=(12, 20)),
    lambda: case(104, "en-rap-skit-no-record", "en", "mv", rap=True, intro=21000, skits=[(16, 15)], prior=False),
    lambda: case(105, "en-rap-heavy-mishearing", "en", "mv", rap=True, intro=4000, skits=[(20, 10)], mishear=0.25, drop=0.12),
    lambda: case(201, "ja-mv-scene", "ja", "mv", intro=11000, skits=[(14, 16)]),
    lambda: case(202, "ja-upload-auto", "ja", "upload", intro=3000, prior=False),
    lambda: case(203, "ja-written-captions", "ja", "mv", auto=False, intro=8000, skits=[(18, 9)]),
    lambda: case(301, "ko-mv-scene", "ko", "mv", intro=7000, skits=[(13, 14)]),
    lambda: case(302, "ko-upload-auto", "ko", "upload", intro=2000, prior=False),
    lambda: case(303, "ko-untimed-placed", "ko", "upload", intro=5000, untimed=True),
    lambda: case(401, "zh-mv-scene", "zh", "mv", intro=12000, skits=[(10, 20)]),
    lambda: case(402, "zh-upload-auto", "zh", "upload", intro=1000, prior=False),
    lambda: case(501, "es-mv-accents", "es", "mv", intro=10000, skits=[(15, 12)]),
    lambda: case(502, "es-upload-auto", "es", "upload", intro=4000, prior=False),
    lambda: case(503, "es-written-captions", "es", "mv", auto=False, intro=6000, cut=(20, 24)),
    lambda: case(601, "pt-mv-accents", "pt", "mv", intro=9000, skits=[(12, 15)]),
    lambda: case(602, "pt-upload-auto", "pt", "upload", intro=2500, prior=False),
    lambda: case(701, "en-yt-reupload-intro", "en", "upload", intro=12000, prior=False, untimed=True),
    record_case,
]


def main():
    os.makedirs(OUT, exist_ok=True)
    for old in os.listdir(OUT):
        if old.endswith(".json"):
            os.remove(os.path.join(OUT, old))
    for n, make in enumerate(CASES, 1):
        c = make()
        with open(os.path.join(OUT, f"{n:02d}-{c['name']}.json"), "w", encoding="utf-8", newline="\n") as f:
            json.dump(c, f, ensure_ascii=False, separators=(",", ":"))
            f.write("\n")
    print(f"{len(CASES)} cases in {os.path.normpath(OUT)}")


if __name__ == "__main__":
    main()
