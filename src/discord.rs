//! "Listening to" on the listener's Discord profile, when they switch it on in
//! Settings. Discord's desktop app takes it over a local pipe (its RPC): a handshake
//! naming noobify's Discord application, then the song as an activity, which Discord
//! counts down from its start and end times by itself. So this only speaks when the
//! song changes, pauses or jumps, and holds no more than one small connection.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::time::Duration;

/// noobify's application on Discord: its name is what the profile says it is playing,
/// and its icon sits beside the song's cover. Not a secret; it only names the app.
const APP_ID: &str = "1573427918020026541";

/// Whether this build can show it (it has noobify's Discord application).
pub fn available() -> bool {
    !APP_ID.is_empty()
}

/// Starts the thread (once, from `remote::serve`). It sleeps while the setting is off.
pub fn start() {
    if !available() {
        return;
    }
    std::thread::spawn(|| {
        let mut pipe: Option<std::fs::File> = None;
        // What Discord was last told: the song and when it started, or nothing.
        let mut told: Option<(String, i64)> = None;
        loop {
            std::thread::sleep(Duration::from_secs(3));
            if !crate::config::load().discord {
                if let Some(mut p) = pipe.take() {
                    let _ = send(&mut p, &activity(None));
                }
                told = None;
                continue;
            }
            if pipe.is_none() {
                pipe = connect();
                told = None;
                if pipe.is_none() {
                    // Discord isn't running; look again in a while.
                    std::thread::sleep(Duration::from_secs(12));
                    continue;
                }
            }
            let now = crate::remote::state();
            let playing = now["playing"] == true && now["track"].is_object();
            let start = crate::now_secs() as i64 * 1000 - now["position_ms"].as_i64().unwrap_or(0);
            let song = now["track"]["uri"].as_str().unwrap_or_default().to_owned();
            // A song carries on as told while its start stays put; a seek moves it.
            let same = match (&told, playing) {
                (Some((uri, at)), true) => *uri == song && (at - start).abs() < 3000,
                (None, false) => true,
                _ => false,
            };
            if same {
                continue;
            }
            let p = pipe.as_mut().unwrap();
            match send(p, &activity(playing.then_some((&now["track"], start)))) {
                Ok(()) => told = playing.then_some((song, start)),
                Err(e) => {
                    log::info!("discord: lost the connection ({e})");
                    pipe = None;
                }
            }
        }
    });
}

/// Discord's pipe, after the handshake, if Discord is running.
fn connect() -> Option<std::fs::File> {
    (0..10).find_map(|i| {
        let mut p = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")).ok()?;
        frame(&mut p, 0, &json!({"v": 1, "client_id": APP_ID})).ok()?;
        let ready = reply(&mut p).ok()?;
        (ready["evt"] == "READY").then_some(p)
    })
}

/// The song as Discord's activity, or `None` to clear it.
fn activity(song: Option<(&Value, i64)>) -> Value {
    let Some((t, start)) = song else {
        return json!(null);
    };
    // Discord wants 2 to 128 characters in each line.
    let line = |s: &str| {
        let s: String = s.chars().take(128).collect();
        if s.chars().count() < 2 { format!("{s:<2}") } else { s }
    };
    let artists = t["artists"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let mut a = json!({
        "type": 2,
        "details": line(t["name"].as_str().unwrap_or("Unknown")),
        "state": line(&artists),
        "timestamps": {"start": start},
        "assets": {"large_text": line(t["album"].as_str().unwrap_or("noobify"))},
    });
    if let Some(ms) = t["duration_ms"].as_i64().filter(|ms| *ms > 0) {
        a["timestamps"]["end"] = json!(start + ms);
    }
    if let Some(art) = t["art"].as_str().filter(|u| u.starts_with("https://")) {
        a["assets"]["large_image"] = json!(art);
    }
    a
}

fn send(p: &mut std::fs::File, activity: &Value) -> std::io::Result<()> {
    let nonce = format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    frame(p, 1, &json!({"cmd": "SET_ACTIVITY", "args": {"pid": std::process::id(), "activity": activity}, "nonce": nonce}))?;
    let answer = reply(p)?;
    if answer["evt"] == "ERROR" {
        log::info!("discord: {}", answer["data"]["message"]);
    }
    Ok(())
}

/// One message: its kind, its length and its JSON.
fn frame(p: &mut std::fs::File, op: u32, body: &Value) -> std::io::Result<()> {
    let body = body.to_string();
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend(op.to_le_bytes());
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body.as_bytes());
    p.write_all(&out)
}

fn reply(p: &mut std::fs::File) -> std::io::Result<Value> {
    let mut head = [0u8; 8];
    p.read_exact(&mut head)?;
    let len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
    let mut body = vec![0u8; len.min(1 << 20)];
    p.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_song_becomes_a_listening_activity() {
        let t = serde_json::json!({"name": "X", "artists": ["A", "B"], "album": "LP", "art": "https://i.scdn.co/image/1", "duration_ms": 200000});
        let a = super::activity(Some((&t, 1000)));
        assert_eq!(a["type"], 2);
        assert_eq!(a["details"], "X ");
        assert_eq!(a["state"], "A, B");
        assert_eq!(a["timestamps"]["end"], 201000);
        assert_eq!(a["assets"]["large_image"], "https://i.scdn.co/image/1");
        assert!(super::activity(None).is_null());
    }

    /// Against the Discord app running on this PC: `cargo test discord_live -- --ignored`.
    #[test]
    #[ignore]
    fn discord_live() {
        use serde_json::json;
        let mut p = super::connect().expect("Discord answers the handshake");
        let t = json!({"name": "Redbone", "artists": ["Childish Gambino"], "album": "Awaken, My Love!", "art": "https://e-cdns-images.dzcdn.net/images/cover/0e0f4b6d0e9a5f6b8f3e6b7e0b3f0b5e/500x500-000000-80-0-0.jpg", "duration_ms": 326000});
        let start = crate::now_secs() as i64 * 1000;
        super::frame(&mut p, 1, &json!({"cmd": "SET_ACTIVITY", "args": {"pid": std::process::id(), "activity": super::activity(Some((&t, start)))}, "nonce": "1"})).unwrap();
        let answer = super::reply(&mut p).unwrap();
        println!("set: evt {} name {}", answer["evt"], answer["data"]["name"]);
        assert_ne!(answer["evt"], "ERROR", "{answer}");
        std::thread::sleep(std::time::Duration::from_secs(6));
        super::send(&mut p, &super::activity(None)).unwrap();
    }
}
