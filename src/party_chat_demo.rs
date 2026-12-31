//! `--demo --party calm --party-chat talk`: a chat to look at, between the demo party's
//! friends, who aren't really there. `talk`: said already, one of them typing. `bubbles`: said
//! again and again, beside their pictures. `hush`: `talk` as one listens, with the chat
//! muted. `off`: the host turned it off. `party`: party time. `muted`: the host muted this
//! noobify in it. What is said here to a demo's party is heard back from it at once, and
//! goes nowhere.

use super::*;

struct Scene {
    how: String,
    from: Option<f64>,
    said: usize,
}

static SCENE: Mutex<Option<Scene>> = Mutex::new(None);

/// Sets the scene asked for, once the demo's party is there.
pub fn start() {
    let Some(how) = crate::args::all().skip_while(|a| a != "--party-chat").nth(1).filter(|_| crate::along::demo()) else { return };
    set(&how);
}

pub(super) fn set(how: &str) {
    came_in(true);
    heard(&json!({"chat": true, "chat_enabled": how != "off", "chat_muted": how == "muted", "chat_mutes": []}));
    muted_flag().store(how == "hush", Ordering::Relaxed);
    *SCENE.locked() = Some(Scene { how: how.to_owned(), from: None, said: 0 });
}

/// What the demo's friends say: which of them (none: the song that comes on), and what.
const TALK: [(Option<usize>, &str); 9] = [
    (None, "Paper Lanterns"),
    (Some(0), "ok who queued this, it's so good"),
    (Some(1), "guilty \u{1f64f}"),
    (Some(1), "wait for the drop at 2:10"),
    // (The one playing.)
    (None, ""),
    (Some(2), "this one next please"),
    (Some(0), "\u{1f525}\u{1f525}"),
    (Some(9), "adding it now"),
    (Some(0), "you're the best host \u{1f49c}"),
];
/// How long each round of `bubbles` is, and when in it who says what.
const ROUND: f64 = 8.0;
const BUBBLES: [(f64, usize, &str); 2] = [
    (0.2, 0, "the bass on this \u{1f525}\u{1f525}"),
    (4.2, 2, "can we play the whole album after this one? I've had it on all week"),
];

static PLAYS: Mutex<String> = Mutex::new(String::new());

/// The song the demo plays is called `title`.
pub fn plays(title: &str) {
    if crate::along::demo() && *PLAYS.locked() != title {
        title.clone_into(&mut PLAYS.locked());
    }
}

pub(super) fn tick(now: f64) {
    let mut held = SCENE.locked();
    let Some(scene) = held.as_mut() else { return };
    let Some(party) = crate::along::party() else { return };
    let started = *scene.from.get_or_insert(now);
    let since = now - started;
    let id = |i: usize| party.members.get(i).map_or(party.me.clone(), |m| m.id.clone());
    let line = |n: usize, who: usize, text: &str| {
        let song = (text == "this one next please").then(|| json!({"id": "youtube:demoaaaaaa7", "title": "Glass Harbour", "artist": "Vela"}));
        let mut v = json!({"id": format!("demo-{n}"), "from": id(who), "text": text});
        if let Some(song) = song {
            v["track"] = song;
        }
        v
    };
    match scene.how.as_str() {
        // (Muted, it is all said as one listens, and still nothing of it pops up.)
        "talk" | "hush" => {
            let live = scene.how == "hush";
            while let Some((who, words)) = TALK.get(scene.said).filter(|_| !live || since >= scene.said as f64 * 0.3) {
                let playing = PLAYS.locked().clone();
                if words.is_empty() && playing.is_empty() {
                    break;
                }
                match who {
                    Some(who) if live => queue(Word::Line(line(scene.said, *who, words))),
                    // (As one just in hears it: all at once, and nothing of it pops up.)
                    Some(who) => {
                        queue(Word::In);
                        queue(Word::Lines(vec![line(scene.said, *who, words)]));
                    }
                    None => queue(Word::Playing(format!("demo:{}", scene.said), if words.is_empty() { playing } else { (*words).to_owned() })),
                }
                scene.said += 1;
            }
            queue(Word::Typing(id(1)));
        }
        "party" => {
            let round = (since / 8.2) as usize;
            if scene.said <= round {
                queue(Word::Line(line(round, 0, "PARTY TIME \u{1f389}")));
                scene.said = round + 1;
            }
        }
        "bubbles" => {
            let (round, said) = (scene.said / BUBBLES.len(), scene.said % BUBBLES.len());
            let (at, who, words) = BUBBLES[said];
            if since >= round as f64 * ROUND + at {
                queue(Word::Line(line(scene.said, who, words)));
                scene.said += 1;
            }
        }
        _ => {}
    }
}

/// `msgs` heard back as the relay would have them.
pub(super) fn echo(msgs: Vec<Value>) {
    static SAID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let me = crate::along::party().map(|p| p.me).unwrap_or_default();
    for mut m in msgs {
        if m["chat"].is_object() {
            m["chat"]["from"] = json!(me);
            m["chat"]["id"] = json!(format!("echo-{}", SAID.fetch_add(1, Ordering::Relaxed)));
            heard(&m);
        } else if m["chat_mod"].is_object() {
            let (does, mut r) = (&m["chat_mod"], rules());
            if does["clear"] == true {
                heard(&json!({"chat_cleared": true}));
                continue;
            }
            if let Some(on) = does["enabled"].as_bool() {
                r.off = !on;
            }
            if let Some(id) = does["mute"].as_str() {
                r.mutes.retain(|m| m != id);
                if does["on"] == true {
                    r.mutes.push(id.to_owned());
                }
            }
            heard(&json!({"chat": true, "chat_enabled": !r.off, "chat_mutes": r.mutes}));
        }
    }
}
