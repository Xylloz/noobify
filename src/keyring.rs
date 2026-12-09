//! The system's own safe for sign-ins, on macOS (the login keychain) and Linux (the
//! Secret Service: GNOME Keyring, KWallet's, KeePassXC's), where `secrets` keeps what
//! Windows would seal for it. One entry for each file that would have held them
//! (secrets.bin, rejoin.bin), named by where that file is: a second profile, with its
//! settings elsewhere, has entries of its own and never reads or overwrites another's.
//!
//! Nothing here writes what an entry holds anywhere but into the safe: an error says
//! what the system said, never what was being kept.
//!
//! Not used by a test, nor by a test run (`--offscreen`): those keep to their own
//! folders, and must neither ask the person anything nor leave entries behind.

/// Why the safe gave nothing.
#[derive(Debug)]
pub enum Fail {
    /// It can't be asked just now (no keyring running, locked and left so, refused by
    /// the person): whatever it holds is still there.
    Unavailable(String),
    /// It answered, and has no such entry.
    Missing,
}

/// Set once the safe could not be reached, for the rest of this run: asked again with
/// each change to the settings, a keychain the person refused would ask them each time.
static OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the safe is asked at all.
pub fn usable() -> bool {
    !cfg!(test) && !crate::offscreen() && !OFF.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether this is a run that asks the safe at all (not a test's): one where it being
/// out of reach is worth a line in the trace.
pub fn usable_at_all() -> bool {
    !cfg!(test) && !crate::offscreen()
}

fn unavailable(why: String) -> Fail {
    OFF.store(true, std::sync::atomic::Ordering::Relaxed);
    Fail::Unavailable(why)
}

/// Keeps `secret` as the entry `account`, in place of what that entry held.
pub fn set(account: &str, secret: &[u8]) -> Result<(), Fail> {
    if !usable() {
        return Err(Fail::Unavailable("not asked".into()));
    }
    os::set(account, secret).map_err(unavailable)
}

/// What the entry `account` holds.
pub fn get(account: &str) -> Result<Vec<u8>, Fail> {
    if !usable() {
        return Err(Fail::Unavailable("not asked".into()));
    }
    os::get(account).map_err(|e| match e {
        Fail::Unavailable(why) => unavailable(why),
        Fail::Missing => Fail::Missing,
    })
}

/// Removes the entry `account`, if there is one.
pub fn delete(account: &str) {
    if usable() {
        os::delete(account);
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::Fail;
    use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};

    const SERVICE: &str = "noobify";
    /// `errSecItemNotFound`.
    const NOT_FOUND: i32 = -25300;

    pub fn set(account: &str, secret: &[u8]) -> Result<(), String> {
        set_generic_password(SERVICE, account, secret).map_err(|e| format!("the keychain said {} ({})", e.code(), e.message().unwrap_or_default()))
    }

    pub fn get(account: &str) -> Result<Vec<u8>, Fail> {
        get_generic_password(SERVICE, account).map_err(|e| if e.code() == NOT_FOUND { Fail::Missing } else { Fail::Unavailable(format!("the keychain said {} ({})", e.code(), e.message().unwrap_or_default())) })
    }

    pub fn delete(account: &str) {
        let _ = delete_generic_password(SERVICE, account);
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod os {
    use super::Fail;
    use std::collections::HashMap;
    use std::time::Duration;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    const BUS: &str = "org.freedesktop.secrets";
    const SERVICE: &str = "org.freedesktop.Secret.Service";
    /// How long a keyring's own question (its password, to unlock it) is waited on.
    const PROMPT_WAIT: Duration = Duration::from_secs(120);

    /// A secret as the Secret Service passes it: the session it is passed in, that
    /// session's parameters (none: see `open`), the secret, and what kind of thing it is.
    type Passed = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

    struct Open {
        bus: Connection,
        session: OwnedObjectPath,
    }

    /// What went wrong, for the trace: the name of the error the keyring answered with
    /// and never the words it came with, nor anything of a reply that couldn't be read
    /// (a reply is where a secret is, and nothing of one is ever written down).
    fn said(e: zbus::Error) -> String {
        match &e {
            zbus::Error::MethodError(name, _, _) => format!("the keyring said {}", name.as_str()),
            zbus::Error::InputOutput(_) | zbus::Error::Address(_) | zbus::Error::Handshake(_) => format!("the keyring couldn't be reached: {e}"),
            _ => "the keyring's answer couldn't be read".to_owned(),
        }
    }

    fn proxy<'a>(bus: &Connection, path: &'a ObjectPath<'_>, interface: &'static str) -> Result<Proxy<'a>, String> {
        Proxy::new(bus, BUS, path, interface).map_err(said)
    }

    fn service(bus: &Connection) -> Result<Proxy<'static>, String> {
        Proxy::new(bus, BUS, "/org/freedesktop/secrets", SERVICE).map_err(said)
    }

    /// A session with the keyring. Secrets pass through it as they are ("plain"): the
    /// bus they pass over is this account's own, on this computer, as the keyring's own
    /// tools use it.
    fn open() -> Result<Open, String> {
        let bus = Connection::session().map_err(|e| format!("no session bus ({e})"))?;
        let (_, session): (OwnedValue, OwnedObjectPath) = service(&bus)?.call("OpenSession", &("plain", Value::from(""))).map_err(said)?;
        Ok(Open { bus, session })
    }

    fn attributes(account: &str) -> HashMap<&'static str, &str> {
        HashMap::from([("application", "noobify"), ("file", account)])
    }

    /// Has the keyring ask what it has to ask (its password), and waits for the answer.
    fn prompted(open: &Open, prompt: &OwnedObjectPath) -> Result<(), String> {
        if prompt.as_str() == "/" {
            return Ok(());
        }
        let asking = proxy(&open.bus, prompt, "org.freedesktop.Secret.Prompt")?;
        let mut answers = asking.receive_signal("Completed").map_err(said)?;
        asking.call::<_, _, ()>("Prompt", &("",)).map_err(said)?;
        // (Waited for on a thread of its own: a question left open is given up on.)
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new().name("keyring-prompt".into()).spawn(move || {
            let dismissed = answers.next().and_then(|m| m.body().deserialize::<(bool, OwnedValue)>().ok()).is_none_or(|(dismissed, _)| dismissed);
            let _ = tx.send(dismissed);
        });
        match rx.recv_timeout(PROMPT_WAIT) {
            Ok(false) => Ok(()),
            Ok(true) => Err("the keyring's question was dismissed".into()),
            Err(_) => Err("the keyring's question was left unanswered".into()),
        }
    }

    fn unlock(open: &Open, what: &[OwnedObjectPath]) -> Result<(), String> {
        let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = service(&open.bus)?.call("Unlock", &(what,)).map_err(said)?;
        prompted(open, &prompt)
    }

    /// The entry for `account`, unlocked, if there is one.
    fn find(open: &Open, account: &str) -> Result<Option<OwnedObjectPath>, String> {
        let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = service(&open.bus)?.call("SearchItems", &(attributes(account),)).map_err(said)?;
        if let Some(item) = unlocked.into_iter().next() {
            return Ok(Some(item));
        }
        let Some(item) = locked.into_iter().next() else { return Ok(None) };
        unlock(open, std::slice::from_ref(&item))?;
        Ok(Some(item))
    }

    pub fn set(account: &str, secret: &[u8]) -> Result<(), String> {
        let open = open()?;
        let collection: OwnedObjectPath = service(&open.bus)?.call("ReadAlias", &("default",)).map_err(said)?;
        if collection.as_str() == "/" {
            return Err("there is no default keyring".into());
        }
        unlock(&open, std::slice::from_ref(&collection))?;
        let properties: HashMap<&str, Value<'_>> = HashMap::from([("org.freedesktop.Secret.Item.Label", Value::from("noobify sign-ins")), ("org.freedesktop.Secret.Item.Attributes", Value::from(attributes(account)))]);
        let passed: Passed = (open.session.clone(), Vec::new(), secret.to_vec(), "application/octet-stream".into());
        let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = proxy(&open.bus, &collection, "org.freedesktop.Secret.Collection")?.call("CreateItem", &(properties, passed, true)).map_err(said)?;
        prompted(&open, &prompt)
    }

    pub fn get(account: &str) -> Result<Vec<u8>, Fail> {
        let open = open().map_err(Fail::Unavailable)?;
        let Some(item) = find(&open, account).map_err(Fail::Unavailable)? else { return Err(Fail::Missing) };
        let passed: Passed = proxy(&open.bus, &item, "org.freedesktop.Secret.Item").map_err(Fail::Unavailable)?.call("GetSecret", &(&open.session,)).map_err(|e| Fail::Unavailable(said(e)))?;
        Ok(passed.2)
    }

    pub fn delete(account: &str) {
        let Ok(open) = open() else { return };
        if let Ok(Some(item)) = find(&open, account)
            && let Ok(item) = proxy(&open.bus, &item, "org.freedesktop.Secret.Item")
        {
            let _ = item.call::<_, _, OwnedObjectPath>("Delete", &());
        }
    }
}

#[cfg(test)]
mod tests {
    /// The system's own keyring keeps an entry, gives it back, takes another in its
    /// place, and forgets it. Not run with the others (they never touch the keyring of
    /// whoever runs them): asked for by name, where a keyring is there to ask.
    ///   cargo test the_systems_keyring_keeps_what_it_is_given -- --ignored
    #[test]
    #[ignore = "asks the keyring of whoever runs it"]
    fn the_systems_keyring_keeps_what_it_is_given() {
        let account = format!("/noobify-test/{}/secrets.bin", std::process::id());
        super::os::delete(&account);
        assert!(matches!(super::os::get(&account), Err(super::Fail::Missing)), "nothing is kept under a name never used");
        super::os::set(&account, b"{\"refresh_token\":\"first\"}").expect("kept");
        assert_eq!(super::os::get(&account).expect("given back"), b"{\"refresh_token\":\"first\"}");
        // (Another under another name is not it.)
        assert!(matches!(super::os::get(&format!("{account}.other")), Err(super::Fail::Missing)));
        super::os::set(&account, b"second \0 and bytes \xff").expect("kept in its place");
        assert_eq!(super::os::get(&account).expect("given back"), b"second \0 and bytes \xff");
        super::os::delete(&account);
        assert!(matches!(super::os::get(&account), Err(super::Fail::Missing)), "forgotten");
    }
}
