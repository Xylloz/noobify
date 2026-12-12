// Public room moderation and queue engine:
// - Queue modes: host-dj, round-robin (fair last-played-round rotation), open.
// - Radio tier refuses listener queueing (radio_queue_disabled).
// - Duet tier rules: both strangers may set now (when idle/own track) and queue;
//   skipping own track passes alone; skipping partner's track requires both votes.
// - 10-minute track duration cap (unknown duration rejected) and per-user quota.
// - Vote-skip bound to current track; ceil(active * 0.5) unique voters in non-duet rooms
//   with shared-address dedup; broadcasts only when vote count changes.
// - Ephemeral salted HMAC IP bans & mutes (IPv4-mapped IPv6 normalized, IPv6 /64) in DO
//   storage (survive hibernation, wiped on closeRoom). Never logs/returns IPs or hashes.
// - Reports count IPv6 by /48, expire after 1 hour, require 30 s dwell time, and hide
//   rooms pending owner review; approval/expiry resets reviewPending cleanly. In a duet
//   one report from the partner ends the duet for both.
// - Separate slur filter (names, chat, room titles, AND track titles/artists) and
//   ordinary profanity filter (names and chat ONLY, not track titles/artists), using
//   exact or suffix-only matching with a clean-word allowlist.

import { clean } from "./clean.js";
import { SLUR_ROOTS, PROFANITY_ROOTS } from "./slurs.js";
import {
  normalizeIp,
  normalizeIpForReport,
  ipv6Slash64,
  ipv6Slash48,
  sha256Hex,
  hmacSha256Hex,
  randomToken,
  isPlainObject,
  safeString,
} from "./auth_utils.js";

export { normalizeIp, normalizeIpForReport, ipv6Slash64, ipv6Slash48 };

export const QUEUE_MODES = new Set(["host-dj", "round-robin", "open"]);
export const MAX_TRACK_DURATION_MS = 10 * 60 * 1000; // 10 minutes
export const MAX_QUEUE_PER_USER = 2;
export const MAX_QUEUE_TOTAL = 50;
export const REPORT_MIN_UNIQUE = 3;
export const REPORT_RATIO = 0.25;
export const REPORT_MIN_DWELL_MS = 30_000;
export const REPORT_EXPIRY_MS = 60 * 60_000; // 1 hour cool-off / expiry
export const MAX_BACKPRESSURE_PENDING = 200;
export const MAX_CHAT_CHARS = 240;

const STORAGE_SALT_KEY = "mod:salt";
const STORAGE_BAN_PREFIX = "ban:";
const STORAGE_MUTE_PREFIX = "mute:";

// Look-alike letters folded to the Latin letter they imitate. A few are ambiguous (the
// Cyrillic letter that looks like "y" is also typed for "u", and "v" stands in for "u"),
// so those get a second reading, and a text is blocked if either reading is.
const CONFUSABLES = new Map([
  ["а", "a"], ["е", "e"], ["о", "o"], ["р", "p"],
  ["с", "c"], ["у", "y"], ["х", "x"], ["і", "i"],
  ["ј", "j"], ["ѕ", "s"], ["һ", "h"], ["ԁ", "d"],
  ["в", "b"], ["к", "k"], ["м", "m"], ["н", "h"],
  ["т", "t"], ["и", "u"], ["г", "r"], ["ї", "i"],
  ["α", "a"], ["ε", "e"], ["ο", "o"], ["ρ", "p"],
  ["ι", "i"], ["κ", "k"], ["ν", "v"], ["τ", "t"],
  ["υ", "u"], ["η", "n"], ["χ", "x"], ["β", "b"],
  ["ω", "w"], ["γ", "y"],
  // Letters NFKC and accent stripping leave alone: dotless i, small capitals, stroked letters.
  ["ı", "i"], ["ɪ", "i"], ["ɩ", "i"], ["ɑ", "a"], ["ɡ", "g"], ["ʋ", "u"],
  ["ᴀ", "a"], ["ʙ", "b"], ["ᴄ", "c"], ["ᴅ", "d"], ["ᴇ", "e"], ["ғ", "f"], ["ɢ", "g"], ["ʜ", "h"],
  ["ᴊ", "j"], ["ᴋ", "k"], ["ʟ", "l"], ["ᴍ", "m"], ["ɴ", "n"], ["ᴏ", "o"], ["ᴘ", "p"], ["ʀ", "r"],
  ["ꜱ", "s"], ["ᴛ", "t"], ["ᴜ", "u"], ["ᴠ", "v"], ["ᴡ", "w"], ["ʏ", "y"], ["ᴢ", "z"],
  ["ø", "o"], ["ł", "l"], ["đ", "d"], ["ð", "d"], ["ħ", "h"], ["ŧ", "t"],
  // Cyrillic straight u (looks like "y") and palochka (looks like "l" or "I").
  ["ү", "y"], ["ӏ", "i"],
]);
const SECOND_READING = new Map([["у", "u"], ["v", "u"], ["ү", "u"], ["ӏ", "l"]]);
const LEET = [[/0/g, "o"], [/[1!|]/g, "i"], [/3/g, "e"], [/[4@]/g, "a"], [/[5$]/g, "s"], [/7/g, "t"]];
// Pictographs and other symbols typed inside a word to break it up ("w🔥rd").
const PICTO_IN_WORD = /(?<=[\p{L}\p{N}])[\p{Extended_Pictographic}\p{So}‍️⃣]+(?=[\p{L}\p{N}])/gu;
const PICTO = /[\p{Extended_Pictographic}\p{So}‍️⃣]+/gu;
// Three or more single characters split by spaces, dots or dashes ("s n a p", "f.u.c.k").
const SPACED_RUN = /(?<![a-z0-9])(?:[a-z0-9][\s._\-*\/:]+){2,}[a-z0-9](?![a-z0-9])/g;

function foldWith(nfkc, second) {
  let out = "";
  for (const ch of nfkc) {
    out += (second && SECOND_READING.get(ch)) || CONFUSABLES.get(ch) || ch;
  }
  return out.normalize("NFD").replace(/[̀-ͯ]/g, "");
}

export function leetFold(text) {
  let out = text;
  for (const [re, to] of LEET) out = out.replace(re, to);
  return out;
}

export function joinSpacedRuns(text) {
  return text.replace(SPACED_RUN, (m) => m.replace(/[^a-z0-9]/g, ""));
}

// The one place text is normalized before any matching: width and compatibility forms
// (NFKC), case, pictographs inside words removed, look-alike letters folded, accents
// dropped. Returns one or two readings (two when an ambiguous letter is present);
// callers add digit-for-letter folding (leetFold) and spaced-letter joining
// (joinSpacedRuns) where they need them.
export function normalizeForFilter(text) {
  const nfkc = safeString(text).normalize("NFKC").toLowerCase().replace(PICTO_IN_WORD, "").replace(PICTO, " ");
  const first = foldWith(nfkc, false);
  let hasSecond = false;
  for (const ch of nfkc) {
    if (SECOND_READING.has(ch)) {
      hasSecond = true;
      break;
    }
  }
  return hasSecond ? [first, foldWith(nfkc, true)] : [first];
}

const SLUR_SET = new Set(SLUR_ROOTS);
const ALL_BLOCKED_SET = new Set([...SLUR_ROOTS, ...PROFANITY_ROOTS]);
const SUFFIXES = ["ing", "ers", "ies", "ed", "er", "es", "ez", "ry", "s", "z", "y", "in"];

const CLEAN_PHRASES = [
  /\bcripple\s+creek\b/gi,
  /\bvan\s+dyke\b/gi,
  /\bdoo\s+wop\b/gi,
  /\bdago\s+red\b/gi,
];

const CLEAN_ALLOWLIST = new Set([
  "peacock", "peacocks", "cockpit", "cockpits", "cocktail", "cocktails",
  "hitchcock", "woodcock", "shuttlecock", "weathercock", "poppycock",
  "scunthorpe", "classic", "classics", "bass", "pass", "passes", "passing",
  "assassin", "assassins", "compass", "bypass", "harass", "brass", "grass",
  "glass", "mass", "class", "hit", "hits", "hitting", "this", "shitake",
  "shiitake", "dickens", "dickinson", "cocker", "pussycat", "predict",
  "verdict", "addict", "benedict", "snigger", "sniggers", "sniggered", "sniggering", "retardant",
  "raccoon", "raccoons", "tycoon", "tycoons", "cocoon", "cocoons",
  "spices", "spicy", "spiced", "spice", "chinks", // wait: keep ethnic slur blocked, allow "spice"/"spicy"
]);
CLEAN_ALLOWLIST.delete("chinks");

export function foldConfusables(text) {
  return leetFold(normalizeForFilter(text)[0]);
}

// Exact or suffix-only matching against `rootSet` (no blind prefix matching that
// false-positives on "Pussycat", "Cocker", "Dickinson", "Peacock", etc.).
function matchesRootSet(rawWord, rootSet) {
  if (!rawWord) return false;
  const alpha = rawWord.replace(/[0-9]+$/g, "");
  if (!alpha || CLEAN_ALLOWLIST.has(alpha)) return false;
  const dedup = alpha.replace(/(.)\1{2,}/g, "$1");
  if (rootSet.has(alpha) || rootSet.has(dedup)) return true;

  // Strip decorative x-padding (e.g. "xxx<word>xxx") when wrapped in x's.
  if (alpha.length >= 6 && (alpha.startsWith("x") || alpha.endsWith("x"))) {
    const unpadded = alpha.replace(/^x+|x+$/g, "");
    if (unpadded.length >= 3 && unpadded !== alpha && matchesRootSet(unpadded, rootSet)) return true;
  }

  for (const suf of SUFFIXES) {
    if (alpha.length > suf.length + 2 && alpha.endsWith(suf)) {
      const stem = alpha.slice(0, -suf.length);
      if (rootSet.has(stem)) return true;
      // Handle doubled final consonant (e.g. shitting -> shitt -> shit)
      if (stem.length >= 4 && stem[stem.length - 1] === stem[stem.length - 2]) {
        if (rootSet.has(stem.slice(0, -1))) return true;
      }
      // Handle silent-e drop (e.g. whoring -> whor -> whore)
      if (rootSet.has(stem + "e")) return true;
      // Handle y -> ies plural (e.g. trannies -> trann + y -> tranny)
      if (suf === "ies" && rootSet.has(stem + "y")) return true;
    }
  }

  // Doubled root (e.g. "fuckfuck", "shitshit")
  if (alpha.length >= 6 && alpha.length % 2 === 0) {
    const half = alpha.slice(0, alpha.length / 2);
    if (half === alpha.slice(alpha.length / 2) && rootSet.has(half)) return true;
  }
  return false;
}

// Roots long or distinctive enough to match inside a longer word in chat and names
// ("compound" evasions); short roots stay exact or suffix-only.
const COMPOUND_ROOTS = [...ALL_BLOCKED_SET].filter((r) => r.length >= 5 || r === PROFANITY_ROOTS[0]);
const COMPOUND_SLUR_ROOTS = COMPOUND_ROOTS.filter((r) => SLUR_SET.has(r));

function containsCompound(token, rootSet) {
  if (token.length < 6 || CLEAN_ALLOWLIST.has(token)) return false;
  const roots = rootSet === SLUR_SET ? COMPOUND_SLUR_ROOTS : COMPOUND_ROOTS;
  for (const r of roots) {
    if (token.length > r.length && token.includes(r)) return true;
  }
  return false;
}

// One character typed in place of a letter ("n*gger", "f-ggot", "sp*c"): inside a word of
// four or more characters, a single mask character stands for any one letter.
const MASK_CHARS = /[*_$#?!@\-]/g;
const ALPHABET = "abcdefghijklmnopqrstuvwxyz";
function matchesMasked(token, rootSet) {
  const word = token.replace(/^[^a-z0-9]+|[^a-z0-9]+$/g, "");
  if (word.length < 4 || /[^a-z0-9*_$#?!@\-]/.test(word)) return false;
  const masks = word.match(MASK_CHARS) || [];
  if (masks.length !== 1) return false;
  const at = word.search(MASK_CHARS);
  // Four or more characters before any trailing digits ("fa_2" is a name, not a hidden word).
  const core = word.replace(/[0-9]+$/, "");
  if (core.length < 4) return false;
  const before = leetFold(core.slice(0, at));
  const after = leetFold(core.slice(at + 1));
  for (const ch of ALPHABET) {
    if (matchesRootSet(before + ch + after, rootSet)) return true;
  }
  return false;
}

function checkReading(base, rootSet, { joinSpacedLetters, compounds }) {
  for (const st of base.split(/\s+/)) {
    if (matchesMasked(st, rootSet)) return true;
  }
  const folded = leetFold(base);
  const rawTokens = folded.split(/[^a-z0-9]+/).filter(Boolean);
  for (const w of rawTokens) {
    if (matchesRootSet(w, rootSet)) return true;
    if (compounds && containsCompound(w, rootSet)) return true;
  }
  // Also check tokens with trailing digits stripped BEFORE leet-folding (so e.g. "<word>1" or "<word>0"
  // isn't turned into "<word>i" / "<word>o" and missed).
  const preTokens = base.split(/[^a-z0-9]+/).filter(Boolean);
  for (const w of preTokens) {
    const stripped = w.replace(/[0-9]+$/g, "");
    if (stripped && stripped !== w && matchesRootSet(leetFold(stripped), rootSet)) return true;
  }
  if (joinSpacedLetters) {
    // Catch any punctuation typed inside a word next to the letters (e.g. "n.igger", "f_ag",
    // "n/igger", "f*uck", "sh'it", "f·uck") in names & chat. A mask standing in for a letter
    // ("f*ck", "n*gger") is caught by matchesMasked above.
    const spaceTokens = folded.split(/\s+/).filter(Boolean);
    for (const st of spaceTokens) {
      if (/[a-z0-9][^a-z0-9]+[a-z0-9]/.test(st)) {
        const joined = st.replace(/[^a-z0-9]/g, "");
        if (joined.length >= 4 && (matchesRootSet(joined, rootSet) || (compounds && containsCompound(joined, rootSet)))) return true;
      }
    }
    // Collapse runs of 3+ single-letter tokens separated by punctuation/spaces (e.g. "f.u.c.k").
    // Disabled for track titles/artists so e.g. "Prelude in F, A, G" is never false-positived!
    let run = "";
    for (let i = 0; i <= rawTokens.length; i++) {
      const tok = rawTokens[i];
      if (tok && tok.length === 1 && /^[a-z]$/.test(tok)) {
        run += tok;
      } else {
        if (run.length >= 3 && matchesRootSet(run, rootSet)) return true;
        run = "";
      }
    }
  }
  return false;
}

function checkTextAgainstSet(text, rootSet, { joinSpacedLetters = true, compounds = false } = {}) {
  let scrubbed = safeString(text);
  for (const re of CLEAN_PHRASES) {
    scrubbed = scrubbed.replace(re, " ");
  }
  for (const base of normalizeForFilter(scrubbed)) {
    if (checkReading(base, rootSet, { joinSpacedLetters, compounds })) return true;
  }
  return false;
}

// Slurs only (used for room titles, track titles, track artists, plus names & chat).
export function containsSlur(text, opts) {
  return checkTextAgainstSet(text, SLUR_SET, opts);
}

// Full filter: slurs + ordinary profanity (used for user names and chat), including
// compound words.
export function containsBlockedWord(text, opts = {}) {
  return checkTextAgainstSet(text, ALL_BLOCKED_SET, { compounds: true, ...opts });
}

// Rule Z: the relay carries song ids and metadata, never a media stream's address.
export const MEDIA_URL_RE = /googlevideo|videoplayback|mime=audio/i;

export function containsMediaUrl(text) {
  const raw = safeString(text);
  return MEDIA_URL_RE.test(raw) || MEDIA_URL_RE.test(raw.normalize("NFKC"));
}

// Off-platform contact: links, domains, @handles, platform ids, phone numbers, and
// invitations to move to another app. Run on chat and names, never on track titles.
const PLATFORMS = "discord|dc|snapchat|snap|sc|insta|instagram|ig|telegram|tele|tg|kik|whatsapp|wa|signal|wechat|skype|viber|messenger|fb|facebook|onlyfans|cashapp|venmo|paypal|tiktok|tt|twitter|threads|bsky";
// Shorthands too common as ordinary words for "my <x>" ("my gram" is a grandmother), still
// caught when they carry a handle or an invitation.
const PLATFORMS_WIDE = `${PLATFORMS}|gram|disc|snp|insta?gram`;
const CONTACT_DOMAINS = /(?:^|[^a-z0-9])(?:discord(?:app)?\.(?:gg|com)|dsc\.gg|t\.me|t\.co|telegram\.(?:me|org)|wa\.me|ig\.me|m\.me|kik\.me|signal\.me|paypal\.me|cash\.app|linktr\.ee|bit\.ly|carrd\.co|lnk\.bio|bio\.link|beacons\.ai|solo\.to|guns\.lol|(?:instagram|snapchat|tiktok|twitter|x|facebook|fb|onlyfans|venmo|whatsapp)\.com)/;
const TLDS = "com|co|net|org|io|gg|me|app|ly|link|xyz|tv|ru|info|biz|dev|gl|page|site|club|live|chat|ee|lol|fm|de|uk|ca|au|in|cn|jp|br|to|be|ai|us|cc|bio|gd|sh";
// A one-letter domain with a path ("x.co/abc").
const SHORT_DOMAIN_PATH = new RegExp(`(?:^|[^a-z0-9.])[a-z0-9]\\.(?:${TLDS})\\/[a-z0-9]`);
// A domain with a path after it ("x . gg/abc", typed with spaces around the dot).
const SPACED_DOT_PATH = new RegExp(`(?:^|[^a-z0-9.])[a-z0-9][a-z0-9-]{1,62}\\s*\\.\\s*(?:${TLDS})\\s*\\/\\s*[a-z0-9]`);
const DOMAIN_DOT = new RegExp(`(?:^|[^a-z0-9.])[a-z0-9][a-z0-9-]{1,62}\\.(?:${TLDS})(?![a-z0-9])(?!\\.?[0-9])`);
const DOMAIN_WORD_DOT = new RegExp(`(?:^|[^a-z0-9])[a-z0-9][a-z0-9-]{1,62}\\s*(?:\\(dot\\)|\\[dot\\]|\\bdot\\b)\\s*(?:${TLDS})(?![a-z0-9])`);
// A one-letter domain spelled with "dot" and a path ("t dot me/lilx", "x dot com/lilx").
const SHORT_WORD_DOT_PATH = new RegExp(`(?:^|[^a-z0-9])[a-z0-9]\\s*(?:\\(dot\\)|\\[dot\\]|\\bdot\\b)\\s*(?:${TLDS})\\s*\\/\\s*[a-z0-9]`);
// A known contact domain typed with a comma for the dot, with a path ("discord,gg/abc").
const COMMA_CONTACT_PATH = new RegExp(`(?:${CONTACT_DOMAINS.source})\\s*\\/\\s*[a-z0-9]`);
const URL_START = /(?:https?|ftp)\s*:\s*\/\s*\/|(?:^|[^a-z0-9])www\s*\.\s*[a-z0-9]/;
const AT_HANDLE = /(?:^|[^a-z0-9._%+-])@[a-z0-9_][a-z0-9_.]{1,}|[a-z0-9._%+-]@[a-z0-9-]+\.[a-z]{2,}/;
const DISCRIMINATOR = /[a-z0-9_.]#\d{4}(?![0-9])/;
const PLATFORM_ID = new RegExp(`(?:^|[^a-z0-9])(?:${PLATFORMS_WIDE})\\s*(?::|=|@|#|->|(?:\\bid\\b|\\bhandle\\b|\\buser(?:name)?\\b|\\btag\\b|\\bacc(?:ount)?\\b)\\s*[:=]?)\\s*@?[a-z0-9_.]{2,}`);
// "<platform> is <handle>": only when what follows looks like a handle (an @, a digit, an
// underscore or a dot inside it), so "snap is a fun word" stays harmless.
const PLATFORM_IS = new RegExp(`(?:^|[^a-z0-9])(?:${PLATFORMS_WIDE})\\s+(?:is|=)\\s+(?:@[a-z0-9_.]{2,}|[a-z0-9_.]*[0-9_.][a-z0-9_.]*[a-z0-9_]|[a-z0-9_.]*[a-z][0-9][a-z0-9_.]*)`);
// Platforms whose names are not everyday words; only these take an all-letter handle after
// "is" ("snap is rileybrown"), and only when that word is not ordinary English.
const PLATFORMS_STRONG = "discord|dc|snapchat|snap|sc|insta|instagram|ig|telegram|tg|kik|whatsapp|wechat|skype|viber|tiktok|tt|twitter|bsky|onlyfans|cashapp|venmo|paypal|fb|facebook";
const PLATFORM_IS_WORD = new RegExp(`(?:^|[^a-z0-9])(?:${PLATFORMS_STRONG})\\s+(?:is|=|iz|its)\\s+([a-z][a-z0-9_.]{2,29})(?![a-z0-9_])`, "g");
// "<platform> <handle>" with no word between, when the handle has a digit, "_" or "." in it.
const PLATFORM_HANDLE = new RegExp(`(?:^|[^a-z0-9])(?:${PLATFORMS_WIDE})(?:\\s*[^a-z0-9\\s]{1,3})?\\s+([@$]?)([a-z0-9_.]{3,30})(?![a-z0-9_])`, "g");
// "<verb> <handle> (up) on <platform>" ("add lilx99 on snap", "hit lilx99 up on ig").
const INVITE_HANDLE = new RegExp(`(?:^|[^a-z0-9])(?:add|hmu|dm|pm|msg|message|hit|follow|find|search|reach|contact|ping|text|sub|subscribe|look\\s*up|lookup)\\s+(?:me\\s+(?:at|as|is|its)\\s+)?@?([a-z0-9_.]{2,30})\\s+(?:up\\s+)?(?:on|at|in|via|thru|through|@)\\s+(?:${PLATFORMS_WIDE})(?![a-z0-9])`, "g");
// Ordinary words that may follow "<platform> is" or sit between a verb and "on <platform>".
const COMMON_WORDS = new Set((
  "a an the this that it its it's them him her he she they we you me us my our your their his these those there here " +
  "so in on at to of for by up out down off over back not no yes too very really just still also only even all any some " +
  "short fun good bad great cool nice dead down dumb dope fire mid lit trash boring broken buggy laggy slow fast free " +
  "better best worse worst bigger smaller faster slower louder easier harder weirder nicer safer newer older " +
  "new old big small huge tiny full empty open closed live online offline banned blocked gone back over done " +
  "weird wild crazy funny sad mad annoying cringe cringey cringy sketchy toxic messy crappy trashy glitchy " +
  "fine ok okay alright perfect amazing awesome terrible awful horrible overrated underrated popular famous " +
  "where what when why how who which because but and or if then than like as about more most less much many " +
  "for free mine yours ours theirs hers his same different better worse easy hard simple cheap expensive " +
  "music song songs track tracks beat beats band artist artists album playlist one ones everyone everybody someone " +
  "something nothing everything anything people friends friend fam family kids guys girls boys bro dude " +
  "app apps site thing things way place time day night today tonight tomorrow week year always never sometimes " +
  "literally basically honestly actually probably definitely totally kinda sorta pretty quite rather " +
  "home school work life love hate fake real true false lame weak strong loud quiet bright dark clean dirty " +
  "dying dead lagging loading working down glitching crashing ruined ruining killing taking making getting " +
  "about around after before between into onto through during without within against among " +
  "short-lived soundcloud spotify youtube apple music radio " +
  // Common adjectives and nouns of music and chat talk.
  "vibe vibes vibey valid evil goated goat peak elite legendary legend iconic classic timeless " +
  "chill calm hype hyped sick nasty insane unreal epic huge massive mental fresh clean smooth " +
  "catchy groovy funky jazzy moody dreamy spooky creepy cozy comfy lovely pretty cute ugly " +
  "beautiful gorgeous wonderful brilliant genius masterpiece banger bop slaps slap heat gem " +
  "garbage rubbish cringe mess joke meme memes scam spam bots bot dying dead alive " +
  "addictive addicting dangerous useless pointless worthless meaningless soulless " +
  "everywhere nowhere somewhere anywhere forever enough plenty " +
  "lowkey highkey deadass fr ngl tbh imo idk lol lmao omg wow yeah yep nope nah " +
  "back down up gone here there done over under " +
  "hard soft heavy light deep shallow high low long short wide narrow thick thin " +
  "hot cold warm cool wet dry sweet sour bitter salty spicy " +
  "rich poor young old early late quick rapid slow steady busy lazy " +
  "happy sad angry scared tired bored excited nervous proud lonely " +
  "different similar normal strange odd rare common special basic generic random " +
  "important serious silly stupid smart clever wise " +
  "better worse sorry glad sure certain likely unlikely possible impossible " +
  "private public social local global official legit sus shady " +
  "mainstream underground indie viral trending famous unknown " +
  "where everyone everything nothing anyone anybody nobody somebody " +
  "stuff thing things type kind sort part piece bit lot lots " +
  "game games gaming gamer gamers player players server servers chat chats call calls " +
  "story stories post posts feed reel reels video videos clip clips pic pics photo photos " +
  "account accounts profile profiles page pages link links filter filters streak streaks " +
  "full blast mode wild hell heaven trash fire gold"
).split(/\s+/));
function isOrdinaryWord(w) {
  const t = w.replace(/[._]+$/g, "");
  // A handle is 4+ characters; shorter words are too often ordinary ("ig is mid").
  if (!t || t.length < 4 || COMMON_WORDS.has(t)) return true;
  if (/s$/.test(t) && COMMON_WORDS.has(t.slice(0, -1))) return true;
  // Inflected English ("crashing", "banned", "honestly", "useless", "famous", "massive").
  return /^[a-z]+(?:ing|ed|ly|ful|less|ous|ive|able|ible|est|ness|ment|tion)$/.test(t);
}
// Times, sizes, versions and ordinals that can follow a platform name ("sc 10pm", "tt v2.0").
const NOT_A_HANDLE = /^(?:\d+(?:am|pm|bpm|k|kb|mb|gb|kbps|hz|khz|s|x|g|kg|mg|ml|st|nd|rd|th|min|mins|h|hr|hrs|yo|m)|[vu]?\d+(?:\.\d+)+|\d+)$/;
// `wordRules`: also the all-letter rules (an ordinary-word check), only on the first reading,
// since the second ("v" read as "u") turns ordinary words into non-words.
function handleAfterPlatform(text, wordRules) {
  for (const m of text.matchAll(PLATFORM_HANDLE)) {
    if (m[1] && /[a-z]/.test(m[2])) return true; // "cashapp $name", "venmo @name"
    const h = m[2].replace(/[.]+$/g, "");
    if (h.length >= 4 && /[a-z]/.test(h) && /[0-9_.]/.test(h) && !NOT_A_HANDLE.test(h)) return true;
  }
  if (wordRules) {
    for (const m of text.matchAll(PLATFORM_IS_WORD)) {
      if (!isOrdinaryWord(m[1])) return true;
    }
  }
  for (const m of text.matchAll(MINE_IS)) {
    const h = m[1].replace(/[.]+$/g, "");
    if (h.length >= 4 && /[a-z]/.test(h) && /[0-9_.]/.test(h) && !NOT_A_HANDLE.test(h)) return true;
  }
  for (const m of text.matchAll(INVITE_HANDLE)) {
    if (wordRules ? !isOrdinaryWord(m[1]) : /[0-9_.]/.test(m[1])) return true;
  }
  return false;
}
// "my snap" points somewhere else, except before a word about the app itself
// ("my snapchat streak died", "my ig feed").
const MY_PLATFORM = new RegExp(`(?:^|[^a-z0-9])my\\s+(?:${PLATFORMS})(?![a-z0-9])(?!\\s+(?:streaks?|feed|fyp|algorithm|filters?|notifications?|camera|memories|app\\s+(?:crashed|died|broke))(?![a-z0-9]))`);
// "<platform> ... mine is <handle>" in one line ("whats ur snap mine is wren.x").
const MINE_IS = new RegExp(`(?:^|[^a-z0-9])(?:${PLATFORMS_WIDE})(?![a-z0-9])[^.!?]{0,24}?(?:^|[^a-z0-9])(?:mine|mines|its|it's|is)\\s+@?([a-z0-9_.]{4,30})(?![a-z0-9_])`, "g");
const INVITE = new RegExp(`(?:^|[^a-z0-9])(?:add|hmu|dm|pm|msg|message|hit|follow|find|reach|contact|ping|sub|subscribe)\\s+(?:me\\s+|us\\s+)?(?:up\\s+)?(?:on|at|in|via|thru|through|@)\\s+(?:${PLATFORMS_WIDE})(?![a-z0-9])`);
const PLATFORM_ME = new RegExp(`(?:^|[^a-z0-9])(?:dm|pm|${PLATFORMS})\\s+me(?![a-z0-9])`);
const LOCAL_PHONE = /(?:^|[^0-9])\d{3}[.\-]\d{4}(?![0-9])/;
// "867 - 5309", "867/5309", "867_5309", "867*5309": three digits, any one separator (spaces
// around it allowed), four digits that are not a year.
const LOCAL_PHONE_ANY = /(?:^|[^0-9.:,])\d{3}\s*[.\-\/_*+~|;=]\s*(?!(?:19|20)\d\d(?![0-9]))\d{4}(?![0-9.:])/;
// "867 5309": three digits, a space, four digits that are not a year ("top 100 2024" passes).
const LOCAL_PHONE_SPACED = /(?:^|[^0-9.:,])\d{3}\s+(?!(?:19|20)\d\d(?![0-9]))\d{4}(?![0-9.:])/;
// Phone shapes typed with commas: "555, 867, 5309" or "867,5309".
const COMMA_PHONE = /(?:^|[^0-9])(?:\d{3}\s*,\s*)?\d{3}\s*,\s*\d{4}(?![0-9])/;
const DIGIT_RUN = /\+?\d(?:[\s().\-\/_*+~|;=]{0,3}\d){6,}/g;
const SPACED_DIGITS = /(?:^|[^0-9])(?:\d\s+){6,}\d(?![0-9])/;

function looksLikePhone(text) {
  if (LOCAL_PHONE.test(text) || LOCAL_PHONE_ANY.test(text) || LOCAL_PHONE_SPACED.test(text) || COMMA_PHONE.test(text) || SPACED_DIGITS.test(text)) return true;
  for (const m of text.match(DIGIT_RUN) || []) {
    const groups = m.match(/\d+/g) || [];
    const digits = groups.join("");
    if (groups.length === 1 && digits.length >= 7) return true;
    // Lists of years ("1999 2004 2010") are not phone numbers.
    if (digits.length >= 9 && !groups.every((g) => /^(?:19|20)\d\d$/.test(g))) return true;
  }
  return false;
}

// A handle split over several messages ("add me on" / "snap" / "lilx99", "555" / "867" /
// "5309", "discord" / ".gg/abc"): the last few messages of one seat read together, both
// with spaces and run together.
export const CONTACT_WINDOW_MESSAGES = 4;
export const CONTACT_WINDOW_MS = 120_000;
export function containsSplitContact(parts) {
  const list = (Array.isArray(parts) ? parts : []).filter((p) => typeof p === "string" && p).slice(-CONTACT_WINDOW_MESSAGES);
  if (list.length < 2) return false;
  for (let i = list.length - 2; i >= 0; i--) {
    const tail = list.slice(i);
    if (containsContactPivot(tail.join(" ")) || containsContactPivot(tail.join(""))) return true;
  }
  return false;
}

export function containsContactPivot(text) {
  const readings = normalizeForFilter(text);
  for (let r = 0; r < readings.length; r++) {
    const base = readings[r];
    const joined = joinSpacedRuns(base);
    const words = leetFold(joined);
    for (const run of base.match(SPACED_RUN) || []) {
      if (/^(?:https?|www|ftp)/.test(run.replace(/[^a-z0-9]/g, ""))) return true;
    }
    // Spaces typed around a dot ("discord . gg"): closed up only for known contact domains
    // and for a domain with a path, so "love it . me too" stays harmless.
    const tight = base.replace(/\s*\.\s*/g, ".");
    if (CONTACT_DOMAINS.test(tight) || SPACED_DOT_PATH.test(base) || SHORT_DOMAIN_PATH.test(base)) return true;
    if (COMMA_CONTACT_PATH.test(base.replace(/\s*,\s*/g, ".")) || SHORT_WORD_DOT_PATH.test(base)) return true;
    // "dot" and "slash" spelled out, or a space for the dot ("discord gg slash abc"): only for
    // a known contact domain followed by a path.
    const spelled = base.replace(/\s*(?:\(dot\)|\[dot\]|\bdot\b)\s*/g, ".").replace(/\s*(?:\(slash\)|\bslash\b)\s*/g, "/");
    if (COMMA_CONTACT_PATH.test(spelled) || COMMA_CONTACT_PATH.test(spelled.replace(/\s+/g, "."))) return true;
    for (const t of [base, joined]) {
      if (URL_START.test(t) || CONTACT_DOMAINS.test(t) || DOMAIN_DOT.test(t) || DOMAIN_WORD_DOT.test(t)) return true;
      if (AT_HANDLE.test(t) || DISCRIMINATOR.test(t) || looksLikePhone(t)) return true;
    }
    if (handleAfterPlatform(base, r === 0) || handleAfterPlatform(joined, r === 0)) return true;
    if (CONTACT_DOMAINS.test(words) || PLATFORM_ID.test(words) || PLATFORM_IS.test(joined) || MY_PLATFORM.test(words) || INVITE.test(words) || PLATFORM_ME.test(words)) return true;
  }
  return false;
}

// Fixed-point plain-text sanitizer (Blocker 6 fix): loops until stable (max 5 passes) so
// nested constructions like "javasjavascript:cript:" are completely neutralized on pass 1!
export function sanitizePlainText(raw, maxLen) {
  let prev = "";
  let text = clean(safeString(raw), maxLen * 2);
  for (let i = 0; i < 5 && text !== prev; i++) {
    prev = text;
    text = text.replace(/<[^>]*>/g, "");
    text = text.replace(/[<>]/g, "");
    text = text.replace(/javascript\s*:/gi, "");
    text = text.replace(/data\s*:\s*text\/html/gi, "");
    text = clean(text, maxLen * 2);
  }
  return clean(text, maxLen);
}

export function takeBucketToken(state, capacity, refillPerSec, now, cost = 1) {
  const ratePerMs = refillPerSec / 1000;
  let tokens = capacity;
  let last = now;
  if (state && typeof state.t === "number" && typeof state.l === "number") {
    const elapsed = Math.max(0, now - state.l);
    tokens = Math.min(capacity, state.t + elapsed * ratePerMs);
    last = now;
  }
  if (tokens < cost) {
    return { allowed: false, state: { t: Math.round(tokens * 100) / 100, l: last } };
  }
  tokens -= cost;
  return { allowed: true, state: { t: Math.round(tokens * 100) / 100, l: last } };
}

export class TokenBucket {
  constructor(capacity, refillRatePerSec) {
    this.capacity = capacity;
    this.refillRatePerSec = refillRatePerSec;
    this.buckets = new Map();
  }

  take(key, now, cost = 1) {
    const res = takeBucketToken(this.buckets.get(key), this.capacity, this.refillRatePerSec, now, cost);
    this.buckets.set(key, res.state);
    return res.allowed;
  }

  delete(key) {
    this.buckets.delete(key);
  }
}

export class RoomModeration {
  constructor(options = {}) {
    this.mode = QUEUE_MODES.has(options.mode) ? options.mode : "host-dj";
    this.maxDurationMs = options.maxDurationMs || MAX_TRACK_DURATION_MS;
    this.maxPerUser = options.maxPerUser || MAX_QUEUE_PER_USER;
    this.maxQueueTotal = options.maxQueueTotal || MAX_QUEUE_TOTAL;
    this.reportMinDwellMs = options.reportMinDwellMs ?? REPORT_MIN_DWELL_MS;
    this.queue = [];
    this.lastPlayedRound = 0;
    this.skipVotes = new Map();
    this.skipTrackKey = "";
    this.reports = new Map();
    this.reviewPending = false;
    this.reviewExpiresAt = 0;
    this.delisted = false;
    this.onDelist = options.onDelist || null;
    this.chatBucket = new TokenBucket(options.chatBurst || 5, options.chatRate || 0.75);
    // R5-B2: dynamic per-address (/64) and per-/48 chat bucket states scaled by seated members,
    // checked AFTER the individual socket bucket so spammer refusals never drain housemates!
    this.ipChatStates = new Map();
    this.p48ChatStates = new Map();
    this.reactBucket = new TokenBucket(options.reactBurst || 8, options.reactRate || 4);
    this.pendingPressure = 0;
    this.trackValidator = options.trackValidator || null;
  }

  exportState() {
    return {
      mode: this.mode,
      queue: this.queue,
      lastPlayedRound: this.lastPlayedRound,
      reports: [...this.reports.entries()],
      reviewPending: this.reviewPending,
      reviewExpiresAt: this.reviewExpiresAt,
      delisted: this.delisted,
    };
  }

  importState(data) {
    if (!isPlainObject(data)) return;
    if (QUEUE_MODES.has(data.mode)) this.mode = data.mode;
    if (Array.isArray(data.queue)) this.queue = data.queue;
    if (typeof data.lastPlayedRound === "number" && Number.isFinite(data.lastPlayedRound)) {
      this.lastPlayedRound = data.lastPlayedRound;
    }
    this.skipVotes = new Map();
    this.skipTrackKey = "";
    this.reports = new Map();
    if (Array.isArray(data.reports)) {
      for (const entry of data.reports) {
        if (Array.isArray(entry) && entry.length === 2) {
          this.reports.set(entry[0], Number(entry[1]) || 0);
        } else if (typeof entry === "string") {
          this.reports.set(entry, Date.now());
        }
      }
    }
    this.reviewPending = data.reviewPending === true;
    this.reviewExpiresAt = typeof data.reviewExpiresAt === "number" ? data.reviewExpiresAt : 0;
    this.delisted = data.delisted === true;
  }

  resetReview() {
    this.reviewPending = false;
    this.reviewExpiresAt = 0;
    this.reports.clear();
  }

  async getOrCreateSalt(storage) {
    let salt = await storage.get(STORAGE_SALT_KEY);
    if (!salt) {
      salt = randomToken(32);
      await storage.put(STORAGE_SALT_KEY, salt);
    }
    return salt;
  }

  async hashPreKeyed(storage, preKeyedOrIp, secret = "") {
    const salt = await this.getOrCreateSalt(storage);
    if (secret && secret.length >= 32) {
      return await hmacSha256Hex(secret, `${salt}\0${preKeyedOrIp}`);
    }
    return await sha256Hex(`${salt}\0${preKeyedOrIp}`);
  }

  async hashIp(storage, rawIp, secret = "") {
    const norm = normalizeIp(rawIp);
    const salt = await this.getOrCreateSalt(storage);
    if (secret && secret.length >= 32) {
      return await hmacSha256Hex(secret, `${salt}\0${norm}`);
    }
    return await sha256Hex(`${salt}\0${norm}`);
  }

  async hashIpReadOnly(storage, rawIp, secret = "") {
    const salt = await storage.get(STORAGE_SALT_KEY);
    if (!salt) return null;
    const norm = normalizeIp(rawIp);
    if (secret && secret.length >= 32) {
      return await hmacSha256Hex(secret, `${salt}\0${norm}`);
    }
    return await sha256Hex(`${salt}\0${norm}`);
  }

  async banIpHash(storage, ipHash) {
    if (!ipHash) return;
    await storage.put(STORAGE_BAN_PREFIX + ipHash, true);
  }

  async isHashBanned(storage, ipHash) {
    if (!ipHash) return false;
    return (await storage.get(STORAGE_BAN_PREFIX + ipHash)) === true;
  }

  async isIpBanned(storage, rawIp, secret = "") {
    const h = await this.hashIpReadOnly(storage, rawIp, secret);
    if (!h) return false;
    return await this.isHashBanned(storage, h);
  }

  async setMuteIpHash(storage, ipHash, muted) {
    if (!ipHash) return;
    if (muted) await storage.put(STORAGE_MUTE_PREFIX + ipHash, true);
    else await storage.delete(STORAGE_MUTE_PREFIX + ipHash);
  }

  async isHashMuted(storage, ipHash) {
    if (!ipHash) return false;
    return (await storage.get(STORAGE_MUTE_PREFIX + ipHash)) === true;
  }

  filterName(raw) {
    if (typeof raw !== "string") return { ok: false, error: "invalid_name" };
    const text = sanitizePlainText(raw, 32);
    if (!text) return { ok: false, error: "invalid_name" };
    if (containsBlockedWord(text) || containsContactPivot(text) || containsMediaUrl(text)) return { ok: false, error: "blocked_name" };
    return { ok: true, text };
  }

  // Synchronous chat token consumption (called BEFORE awaiting Directory!).
  // R5-B2 3-tier order: (1) individual socket bucket FIRST (so refused spam from 1 spammer
  // never drains housemates' bucket), (2) per-IP (/64) bucket scaled by seated members at that IP,
  // (3) per-/48 bucket scaled by seated members at that /48 (capped at 32x).
  takeChatToken(memberId, now, wsAttachment = null, ipHash = null, opts = {}) {
    if (this.pendingPressure >= MAX_BACKPRESSURE_PENDING) {
      return { ok: false, error: "backpressure" };
    }
    if (wsAttachment) {
      const res = takeBucketToken(wsAttachment.rlChat, 5, 0.75, now, 1);
      wsAttachment.rlChat = res.state;
      if (!res.allowed) return { ok: false, error: "rate_limited" };
    } else if (!this.chatBucket.take(memberId, now, 1)) {
      return { ok: false, error: "rate_limited" };
    }
    if (ipHash) {
      const seats = Math.max(1, Math.min(32, Number(opts.sameIpSeated) || 1));
      const ipRes = takeBucketToken(this.ipChatStates.get(ipHash), 5 * seats, 0.75 * seats, now, 1);
      this.ipChatStates.set(ipHash, ipRes.state);
      if (!ipRes.allowed) return { ok: false, error: "rate_limited" };
    }
    const p48 = opts.reportHash;
    if (p48 && p48 !== ipHash) {
      const seats48 = Math.max(1, Math.min(32, Number(opts.same48Seated) || 1));
      const p48Res = takeBucketToken(this.p48ChatStates.get(p48), 5 * seats48, 0.75 * seats48, now, 1);
      this.p48ChatStates.set(p48, p48Res.state);
      if (!p48Res.allowed) return { ok: false, error: "rate_limited" };
    }
    return { ok: true };
  }

  async checkChatText(member, rawText, storage = null, maxChars = MAX_CHAT_CHARS) {
    if (storage && member.ipHash && (await this.isHashMuted(storage, member.ipHash))) {
      return { ok: false, error: "muted" };
    }
    if (typeof rawText !== "string") {
      return { ok: false, error: "invalid_chat" };
    }
    const text = sanitizePlainText(rawText, maxChars);
    if (!text) return { ok: false, error: "empty_chat" };
    // One answer for every reason, so a sender learns nothing to iterate on.
    if (containsBlockedWord(text) || containsContactPivot(text) || containsMediaUrl(text)) {
      return { ok: false, error: "blocked_chat" };
    }
    return { ok: true, text };
  }

  async checkChat(member, rawText, now, storage = null, wsAttachment = null) {
    const tok = this.takeChatToken(member.id, now, wsAttachment);
    if (!tok.ok) return tok;
    return await this.checkChatText(member, rawText, storage);
  }

  allowReaction(memberId, now, wsAttachment = null) {
    if (this.pendingPressure >= MAX_BACKPRESSURE_PENDING) return false;
    if (wsAttachment) {
      const res = takeBucketToken(wsAttachment.rlReact, 8, 4, now, 1);
      wsAttachment.rlReact = res.state;
      return res.allowed;
    }
    return this.reactBucket.take(memberId, now, 1);
  }

  setMode(mode) {
    if (!QUEUE_MODES.has(mode)) return false;
    this.mode = mode;
    return true;
  }

  bindTrack(trackKey) {
    const k = safeString(trackKey);
    if (k !== this.skipTrackKey) {
      this.skipTrackKey = k;
      this.skipVotes.clear();
    }
  }

  async enqueue(member, track, now, { storage = null, tier = "room", validateTrackFn = null } = {}) {
    // Blocker 7 decision: listeners cannot queue on radio stations for now.
    if (tier === "radio") {
      return { ok: false, error: "radio_queue_disabled" };
    }
    const isStaff = member.role === "host" || member.role === "cohost" || (tier === "duet" && member.role === "stranger");
    if (storage && member.ipHash && (await this.isHashMuted(storage, member.ipHash))) {
      return { ok: false, error: "muted" };
    }
    if (this.mode === "host-dj" && !isStaff) {
      return { ok: false, error: "host_dj_only" };
    }
    const validator = validateTrackFn || this.trackValidator;
    const checked = validator ? validator(track) : { ok: isPlainObject(track) && typeof track.name === "string", track };
    if (!checked.ok) return checked;

    const dur = checked.track.duration_ms;
    if (dur === undefined || dur === null || dur <= 0) {
      return { ok: false, error: "duration_required" };
    }
    if (dur > this.maxDurationMs) {
      return { ok: false, error: "track_too_long" };
    }
    if (this.queue.length >= this.maxQueueTotal) {
      return { ok: false, error: "queue_full" };
    }
    const userCount = this.queue.filter((q) => q.by === member.id).length;
    if (member.role !== "host" && member.role !== "cohost" && userCount >= this.maxPerUser) {
      return { ok: false, error: "queue_quota" };
    }

    const item = {
      id: randomToken(8),
      track: checked.track,
      by: member.id,
      byName: member.name,
      addedAt: now,
    };

    if (this.mode === "round-robin") {
      const activeRounds = this.queue.filter((q) => q.by === member.id).map((q) => q.round);
      const nextRound = activeRounds.length === 0
        ? this.lastPlayedRound + 1
        : Math.max(...activeRounds) + 1;
      item.round = nextRound;
      this.queue.push(item);
      this.queue.sort((a, b) => (a.round - b.round) || (a.addedAt - b.addedAt));
    } else {
      item.round = 0;
      this.queue.push(item);
    }

    return { ok: true, item, queue: this.queue };
  }

  dequeueNext() {
    const next = this.queue.shift() || null;
    if (next && typeof next.round === "number" && next.round > this.lastPlayedRound) {
      this.lastPlayedRound = next.round;
    }
    this.skipVotes.clear();
    return next;
  }

  voterKey(member, tier = "room") {
    if (tier === "duet") return `id:${member.id}`;
    return member.ipHash ? `ip:${member.ipHash}` : `id:${member.id}`;
  }

  voteSkip(member, activeCount, { tier = "room", currentTrackOwnerId = null, trackKey = "" } = {}) {
    if (tier === "radio") return { ok: false, error: "radio_skip_disabled" };
    if (trackKey) this.bindTrack(trackKey);

    if (tier === "duet") {
      if (currentTrackOwnerId && currentTrackOwnerId === member.id) {
        this.skipVotes.clear();
        return { ok: true, changed: true, duplicate: false, votes: 1, needed: 1, skipped: true };
      }
      const needed = Math.max(1, Math.min(2, activeCount));
      const key = this.voterKey(member, "duet");
      if (this.skipVotes.has(key)) {
        return { ok: true, changed: false, duplicate: true, votes: this.skipVotes.size, needed, skipped: false };
      }
      this.skipVotes.set(key, member.id);
      const skipped = this.skipVotes.size >= needed;
      if (skipped) this.skipVotes.clear();
      return { ok: true, changed: true, duplicate: false, votes: skipped ? needed : this.skipVotes.size, needed, skipped };
    }

    if (this.mode === "host-dj" && member.role !== "host" && member.role !== "cohost") {
      return { ok: false, error: "vote_skip_disabled" };
    }
    const key = this.voterKey(member, tier);
    const needed = Math.ceil(Math.max(1, activeCount) * 0.5);
    if (this.skipVotes.has(key)) {
      return { ok: true, changed: false, duplicate: true, votes: this.skipVotes.size, needed, skipped: false };
    }
    this.skipVotes.set(key, member.id);
    const skipped = this.skipVotes.size >= needed;
    if (skipped) this.skipVotes.clear();
    return { ok: true, changed: true, duplicate: false, votes: skipped ? needed : this.skipVotes.size, needed, skipped };
  }

  recomputeSkipAfterLeave(member, remainingActiveCount, { tier = "room" } = {}) {
    let removed = false;
    for (const [k, voterId] of this.skipVotes) {
      if (voterId === member.id) {
        this.skipVotes.delete(k);
        removed = true;
      }
    }
    const needed = tier === "duet"
      ? Math.max(1, Math.min(2, remainingActiveCount))
      : Math.ceil(Math.max(1, remainingActiveCount) * 0.5);
    if (remainingActiveCount <= 0 || this.skipVotes.size === 0) {
      return { skipped: false, changed: removed, votes: this.skipVotes.size, needed };
    }
    if (this.skipVotes.size >= needed) {
      this.skipVotes.clear();
      return { skipped: true, changed: true, votes: needed, needed };
    }
    return { skipped: false, changed: removed, votes: this.skipVotes.size, needed };
  }

  pruneExpiredReports(now) {
    for (const [k, ts] of this.reports) {
      if (now - ts >= REPORT_EXPIRY_MS) this.reports.delete(k);
    }
    if (this.reviewPending && this.reviewExpiresAt > 0 && now >= this.reviewExpiresAt) {
      this.reviewPending = false;
      this.reviewExpiresAt = 0;
    }
  }

  // In a 2-person duet the partner is the only possible reporter, so one report acts at
  // once (the duet ends for both); public rooms keep the multi-reporter threshold.
  reportRoom(member, activeCount, now, { tier = "room" } = {}) {
    if (tier === "duet") {
      return { ok: true, duplicate: false, reports: 1, threshold: 1, duetEnd: true, reviewPending: false, delisted: false };
    }
    if (this.reportMinDwellMs > 0 && now - (member.joinedAt || 0) < this.reportMinDwellMs) {
      return { ok: false, error: "report_too_soon" };
    }
    this.pruneExpiredReports(now);
    const key = member.reportHash
      ? `rep:${member.reportHash}`
      : member.ipHash
        ? `ip:${member.ipHash}`
        : `id:${member.id}`;
    if (this.reports.has(key)) {
      return { ok: true, duplicate: true, reports: this.reports.size, reviewPending: this.reviewPending, delisted: this.delisted };
    }
    this.reports.set(key, now);
    const threshold = Math.max(REPORT_MIN_UNIQUE, Math.ceil(activeCount * REPORT_RATIO));
    let newlyHidden = false;
    if (!this.reviewPending && !this.delisted && this.reports.size >= threshold) {
      this.reviewPending = true;
      this.reviewExpiresAt = now + REPORT_EXPIRY_MS;
      newlyHidden = true;
      if (typeof this.onDelist === "function") {
        this.onDelist();
      }
    }
    return {
      ok: true,
      duplicate: false,
      reports: this.reports.size,
      threshold,
      reviewPending: this.reviewPending,
      delisted: this.delisted,
      newlyHidden,
    };
  }

  async onLeave(room, seen) {
    this.chatBucket.delete(seen.id);
    this.reactBucket.delete(seen.id);
    const remaining = room.authedSockets().length;
    const res = this.recomputeSkipAfterLeave(seen, remaining, { tier: room.tier });
    if (res.changed) await room.persistModState();
    if (res.skipped) {
      await room.advanceTrack("vote_skip", Date.now());
    }
  }

  async handleMessage(room, ws, seen, msg, now, validateTrackFn) {
    if (isPlainObject(msg.queue_add)) {
      const res = await this.enqueue(seen, msg.queue_add.track, now, {
        storage: room.state.storage,
        tier: room.tier,
        validateTrackFn,
      });
      if (!res.ok) {
        ws.send(JSON.stringify({ error: res.error }));
        return true;
      }
      // Advisory fix: in open mode, a guest's queue_add must NOT override an explicit host pause!
      const isHostOrCohost = seen.role === "host" || seen.role === "cohost";
      if (!room.now?.playing && (!room.hostPaused || isHostOrCohost)) {
        await room.advanceTrack("queue_auto_start", now);
        return true;
      }
      await room.persistModState();
      room.broadcastAuthed({ queue: this.queue });
      return true;
    }

    if (msg.vote_skip === true) {
      const active = room.authedSockets().length;
      const trackKey = room.currentTrackKey();
      const ownerId = room.now?.by || null;
      const res = this.voteSkip(seen, active, {
        tier: room.tier,
        currentTrackOwnerId: ownerId,
        trackKey,
      });
      if (!res.ok) {
        ws.send(JSON.stringify({ error: res.error }));
        return true;
      }
      if (res.changed) await room.persistModState();
      if (res.skipped) {
        await room.advanceTrack("vote_skip", now);
      } else if (res.changed) {
        room.broadcastAuthed({ vote_skip: { votes: res.votes, needed: res.needed } });
      }
      return true;
    }

    if (isPlainObject(msg.report)) {
      const active = room.authedSockets().length;
      const res = this.reportRoom(seen, active, now, { tier: room.tier });
      if (!res.ok) {
        ws.send(JSON.stringify({ error: res.error }));
        return true;
      }
      if (res.duetEnd) {
        await room.endDuetOnReport(ws, now);
        return true;
      }
      await room.persistModState();
      ws.send(JSON.stringify({ reported: true, review_pending: res.reviewPending, delisted: res.delisted }));
      if (res.newlyHidden) {
        await room.hideForReviewInDirectory();
        room.broadcastAuthed({ room_hidden_for_review: true });
      }
      return true;
    }

    if (isPlainObject(msg.mod)) {
      const isHost = seen.role === "host";
      const isStaff = isHost || seen.role === "cohost";
      if (!isStaff) {
        ws.send(JSON.stringify({ error: "forbidden" }));
        return true;
      }
      const { action, targetId } = msg.mod;
      if (action === "mode") {
        if (!isHost || !this.setMode(msg.mod.mode)) {
          ws.send(JSON.stringify({ error: isHost ? "invalid_mode" : "forbidden" }));
          return true;
        }
        await room.persistModState();
        room.broadcastAuthed({ mode: this.mode });
        return true;
      }
      if (action === "mute" || action === "unmute") {
        if (typeof targetId !== "string") return true;
        for (const s of room.authedSockets()) {
          const a = s.deserializeAttachment() || {};
          if (a.id !== targetId) continue;
          if (a.role === "host") {
            ws.send(JSON.stringify({ error: "cannot_mute_host" }));
            return true;
          }
          if (a.ipHash) {
            await this.setMuteIpHash(room.state.storage, a.ipHash, action === "mute");
          }
          room.broadcastAuthed({ mod_event: { action, targetId } });
          return true;
        }
        return true;
      }
      if (action === "cohost") {
        if (!isHost || typeof targetId !== "string") {
          ws.send(JSON.stringify({ error: "forbidden" }));
          return true;
        }
        for (const s of room.authedSockets()) {
          const a = s.deserializeAttachment() || {};
          if (a.id === targetId && a.role !== "host") {
            const newRole = msg.mod.enabled === false ? "listener" : "cohost";
            s.serializeAttachment({ ...a, role: newRole });
            room.rosterSeq += 1;
            await room.persistRosterSeq();
            room.broadcastAuthed({
              roster: {
                seq: room.rosterSeq,
                prev: room.rosterSeq - 1,
                delta: {
                  update: [{
                    id: a.id,
                    name: a.name,
                    role: newRole,
                    ...(a.pseudonym ? { pseudonym: a.pseudonym } : {}),
                  }],
                },
              },
            });
          }
        }
        return true;
      }
      if (action === "ban") {
        if (typeof targetId !== "string") return true;
        let targetIpHash = null;
        for (const s of room.authedSockets()) {
          const a = s.deserializeAttachment() || {};
          if (a.id !== targetId) continue;
          if (a.role === "host") {
            ws.send(JSON.stringify({ error: "cannot_ban_host" }));
            return true;
          }
          targetIpHash = a.ipHash || null;
          break;
        }
        if (targetIpHash) {
          await this.banIpHash(room.state.storage, targetIpHash);
        }
        for (const s of room.allSockets()) {
          const a = s.deserializeAttachment() || {};
          const sameUser = a.id === targetId;
          const sameIp = targetIpHash && (a.ipHash === targetIpHash || a.pendingIp === targetIpHash);
          if ((sameUser || sameIp) && a.role !== "host") {
            try {
              s.send(JSON.stringify({ banned: true }));
              s.close(4003, "banned");
            } catch {}
            await room.webSocketClose(s);
          }
        }
        return true;
      }
      ws.send(JSON.stringify({ error: "unknown_mod_action" }));
      return true;
    }

    return false;
  }
}
