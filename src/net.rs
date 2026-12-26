//! The download list (manifest.json) and downloads.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::{dl_host, manifest_cache, manifest_url, root, CACHE_SECONDS, VERSION};
use crate::logs::log;
use crate::out::{fail, say, Fail, Progress, R};

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .user_agent(&format!("SomtumLauncher-Linux/{VERSION}"))
            .timeout_connect(Duration::from_secs(20))
            .timeout_read(Duration::from_secs(60))
            .build()
    })
}

fn reason(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("HTTP {code}"),
        ureq::Error::Transport(t) => t.message().map(String::from).unwrap_or_else(|| t.kind().to_string()),
    }
}

// The key is embedded by the build, never read from the feed or runtime environment.
// A signed build verifies both the network response and its offline cache.
fn parse_manifest(bytes: &[u8]) -> Option<Value> {
    match option_env!("SOMTUM_MANIFEST_PUBLIC_KEY") {
        None => serde_json::from_slice(bytes).ok(),
        Some(key) => {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs();
            verify_manifest(bytes, &hex::decode(key).ok()?, &dl_host(), now)
        }
    }
}

fn verify_manifest(bytes: &[u8], key: &[u8], host: &str, now: u64) -> Option<Value> {
    let envelope: Value = serde_json::from_slice(bytes).ok()?;
    let payload = envelope.get("payload")?.as_str()?;
    let signature = hex::decode(envelope.get("signature")?.as_str()?).ok()?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(payload.as_bytes(), &signature)
        .ok()?;
    let mut signed: Value = serde_json::from_str(payload).ok()?;
    if signed.get("host")?.as_str()? != host || signed.get("expires")?.as_u64()? <= now {
        return None;
    }
    let list = signed.get_mut("manifest")?.take();
    list.is_object().then_some(list)
}

/// The list: the saved copy while it's under CACHE_SECONDS old, else a fresh one, else the saved one.
pub fn manifest(force: bool) -> Option<Value> {
    let cache = manifest_cache();
    let fresh = fs::metadata(&cache)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age.as_secs() < CACHE_SECONDS);
    let saved = || fs::read(&cache).ok().and_then(|b| parse_manifest(&b));
    if fresh && !force {
        if let Some(v) = saved() {
            return Some(v);
        }
    }
    let fetched = agent()
        .get(&manifest_url())
        .call()
        .map_err(|e| reason(&e))
        .and_then(|r| r.into_string().map_err(|e| e.to_string()))
        .and_then(|text| parse_manifest(text.as_bytes()).map(|v| (text, v)).ok_or_else(|| "Invalid or expired release list".to_string()));
    match fetched {
        Ok((text, value)) => {
            let _ = fs::create_dir_all(root());
            let _ = fs::write(&cache, text);
            Some(value)
        }
        Err(e) => {
            let v = saved()?;
            say(&format!("Can't reach {} ({e}); using the saved list.", dl_host()));
            Some(v)
        }
    }
}

/// A download in the list: its URL, optional size and required SHA-256.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub url: String,
    pub size: Option<u64>,
    pub sha256: Option<String>,
}

impl Item {
    pub fn from(v: Option<&Value>) -> Option<Item> {
        let v = v?;
        let url = v.get("url")?.as_str().filter(|s| !s.is_empty())?.to_string();
        Some(Item {
            url,
            size: v.get("size").and_then(Value::as_u64).filter(|s| *s > 0),
            sha256: v.get("sha256").and_then(Value::as_str).map(|s| s.to_ascii_lowercase()),
        })
    }
}

fn part_path(destination: &Path) -> PathBuf {
    let mut s = destination.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

pub fn remove(path: &Path) {
    let _ = fs::remove_file(path);
}

/// Downloads through a .part file, carrying on from where an interrupted download stopped, and checks the
/// size and mandatory SHA-256 before installation.
pub fn download(item: &Item, destination: &Path, title: &str) -> R<()> {
    if let Some(dir) = destination.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = part_path(destination);
    say(title);
    log(&format!("Downloading {} to {}", item.url, destination.display()));
    let mut progress = Progress::new(title);
    let result = fetch(item, &part, &mut progress);
    progress.close();
    if let Err(e) = result {
        // A cancel throws the part away; a broken connection keeps it, to carry on next time.
        if e.0 == "Cancelled." {
            remove(&part);
        }
        return Err(e);
    }
    if let Err(e) = check(item, &part) {
        remove(&part);
        return Err(e);
    }
    fs::rename(&part, destination)?;
    Ok(())
}

fn fetch(item: &Item, part: &Path, progress: &mut Progress) -> R<()> {
    let have = fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    // Already all there (an earlier run stopped between downloading and checking).
    if have > 0 && item.size == Some(have) {
        return Ok(());
    }
    let mut request = agent().get(&item.url);
    if have > 0 && item.size.is_some_and(|s| have < s) {
        request = request.set("Range", &format!("bytes={have}-"));
    }
    let response = request.call().map_err(|e| {
        Fail(format!("The download failed ({}). Check your connection and try again.", reason(&e)))
    })?;
    let resumed = response.status() == 206;
    if resumed {
        log(&format!("Carrying on from {have} bytes"));
    }
    let mut done = if resumed { have } else { 0 };
    let length: Option<u64> = response.header("Content-Length").and_then(|v| v.parse().ok());
    let total = match (length, resumed) {
        (Some(l), true) => have + l,
        (Some(l), false) => l,
        (None, _) => item.size.unwrap_or(0),
    };
    let mut out = if resumed {
        OpenOptions::new().append(true).open(part)?
    } else {
        File::create(part)?
    };
    let mut reader = response.into_reader();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| Fail(format!("The download failed ({e}). Check your connection and try again.")))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        done += n as u64;
        progress.update(done, total)?;
    }
    out.flush()?;
    Ok(())
}

fn check(item: &Item, path: &Path) -> R<()> {
    let size = fs::metadata(path)?.len();
    if item.size.is_some_and(|s| s != size) {
        return fail("The download was incomplete. Please try again.");
    }
    let Some(expected) = &item.sha256 else {
        return fail("Missing download checksum. Refresh the release list and try again.");
    };
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) || &sha256_file(path)? != expected {
        log("SHA-256 mismatch");
        return fail("The download was damaged on the way. Please try again.");
    }
    Ok(())
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items() {
        let v: Value = serde_json::json!({"url": "https://x/y.zip", "size": 10, "sha256": "ABC"});
        let i = Item::from(Some(&v)).unwrap();
        assert_eq!(i.size, Some(10));
        assert_eq!(i.sha256.as_deref(), Some("abc"));
        assert!(Item::from(Some(&serde_json::json!({"url": ""}))).is_none());
        assert!(Item::from(None).is_none());
    }

    #[test]
    fn signed_manifest_is_bound_to_host_and_expiry() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let rng = ring::rand::SystemRandom::new();
        let document = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(document.as_ref()).unwrap();
        let key = pair.public_key().as_ref();
        let payload = r#"{"host":"test","expires":100,"manifest":{"version":1}}"#;
        let sig = hex::encode(pair.sign(payload.as_bytes()).as_ref());
        let mut feed = serde_json::json!({"payload": payload, "signature": sig});
        let data = serde_json::to_vec(&feed).unwrap();
        assert_eq!(verify_manifest(&data, key, "test", 99).unwrap()["version"], 1);
        assert!(verify_manifest(&data, key, "test", 100).is_none());
        assert!(verify_manifest(&data, key, "other", 99).is_none());
        assert!(verify_manifest(payload.as_bytes(), key, "test", 99).is_none());
        feed["payload"] = payload.replace('1', "2").into();
        assert!(verify_manifest(&serde_json::to_vec(&feed).unwrap(), key, "test", 99).is_none());
    }

    #[test]
    fn checks_hash() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("f");
        fs::write(&p, b"abc").unwrap();
        let good = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_file(&p).unwrap(), good);
        let ok = Item { url: "u".into(), size: Some(3), sha256: Some(good.into()) };
        assert!(check(&ok, &p).is_ok());
        assert!(check(&Item { sha256: None, ..ok.clone() }, &p).is_err());
        assert!(check(&Item { sha256: Some("0".repeat(64)), ..ok.clone() }, &p).is_err());
        let bad = Item { sha256: Some("00".into()), ..ok.clone() };
        assert!(check(&bad, &p).is_err());
        let short = Item { size: Some(4), ..ok };
        assert!(check(&short, &p).is_err());
    }
}
