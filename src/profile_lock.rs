//! Profile PIN lock: the PIN, the ways back in (recovery password,
//! authenticator app), and the profile key.
//!
//! With a PIN, each profile has a random 256-bit key that encrypts its
//! cookie vault and password vault (inside the Windows-account encryption,
//! see `vault::protect`). The key is stored only wrapped: by the PIN, and by
//! the recovery password, each through Argon2id and AES-256-GCM. A wrong PIN
//! simply fails to unwrap it. With an authenticator app, a copy is also kept
//! wrapped by the Windows account alone (so a code can unlock): the lock
//! screen still guards it, but someone with your Windows session and tools
//! could reach that copy. Settings says so.
//!
//! `lock.json` in the profile folder holds all of it, plus the wrong-try
//! counter that slows guessing down.

use std::path::PathBuf;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::Aes256Gcm;
use serde::{Deserialize, Serialize};

use crate::storage;

/// AES-256-GCM's 96-bit nonce.
type Nonce = aes_gcm::aead::Nonce<Aes256Gcm>;

/// A key wrapped by a secret (PIN or recovery password).
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct Wrapped {
    salt: Vec<u8>,
    nonce: Vec<u8>,
    key: Vec<u8>,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LockFile {
    v: u32,
    pin: Option<Wrapped>,
    recovery: Option<Wrapped>,
    /// The authenticator secret, encrypted with the Windows account.
    totp: Option<Vec<u8>>,
    /// The profile key, encrypted with the Windows account (authenticator only).
    key_windows: Option<Vec<u8>>,
    /// Lock after this many minutes without input (0: never).
    pub idle_minutes: u32,
    /// Wrong tries in a row, and until when (seconds since 1970) to wait.
    fails: u32,
    wait_until: u64,
    /// A known text sealed with the profile key, to check a key handed over
    /// to a new window of this profile.
    check: Option<Vec<u8>>,
    /// When a window of this profile last locked (seconds since 1970): the
    /// profile's other windows lock too.
    pub locked_at: u64,
    /// Another profile's folder (deleting it asks for its PIN); None: this
    /// window's profile.
    #[serde(skip)]
    dir: Option<PathBuf>,
}

const CHECK: &[u8] = b"lumox-profile-key";

/// The key a window of this profile handed over (`--key-stdin`).
static HANDED: std::sync::Mutex<Option<[u8; 32]>> = std::sync::Mutex::new(None);

/// Read the key the opening window wrote to our standard input.
pub fn read_handed_key() {
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).is_err() {
        return;
    }
    let hex = line.trim();
    if hex.len() != 64 {
        return;
    }
    let mut key = [0u8; 32];
    for (i, b) in key.iter_mut().enumerate() {
        match u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16) {
            Ok(v) => *b = v,
            Err(_) => return,
        }
    }
    if let Ok(mut slot) = HANDED.lock() {
        *slot = Some(key);
    }
}

pub fn take_handed_key() -> Option<[u8; 32]> {
    HANDED.lock().ok().and_then(|mut k| k.take())
}

/// Whether saved data gets the profile key.
pub enum KeyState {
    /// No PIN: the Windows account only.
    NoPin,
    /// A PIN, and this window holds its key.
    Current([u8; 32]),
    /// A PIN, but this window doesn't hold its (current) key: don't write.
    Missing,
}

pub fn key_state() -> KeyState {
    let lock = LockFile::load();
    if !lock.has_pin() {
        return KeyState::NoPin;
    }
    match crate::vault::profile_key() {
        Some(k) if lock.check_key(&k) => KeyState::Current(k),
        _ => KeyState::Missing,
    }
}

/// Does the profile in `dir` have a PIN?
pub fn has_pin_in(dir: &std::path::Path) -> bool {
    std::fs::read(dir.join("lock.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<LockFile>(&b).ok())
        .is_some_and(|l| l.has_pin())
}

fn path() -> Option<PathBuf> {
    storage::data_dir().map(|d| d.join("lock.json"))
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    let _ = getrandom::fill(&mut b);
    b
}

/// Argon2id with OWASP's suggested cost (19 MiB, 2 passes): slow enough that
/// a 4–8 digit PIN can't be tried quickly, still well under a second here.
fn derive(secret: &str, salt: &[u8]) -> Option<[u8; 32]> {
    let params = argon2::Params::new(19 * 1024, 2, 1, Some(32)).ok()?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = [0u8; 32];
    a.hash_password_into(secret.as_bytes(), salt, &mut out)
        .ok()?;
    Some(out)
}

fn seal(kek: &[u8; 32], data: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let cipher = Aes256Gcm::new_from_slice(kek).ok()?;
    let nonce = random::<12>();
    let ct = cipher.encrypt(&Nonce::from(nonce), data).ok()?;
    Some((nonce.to_vec(), ct))
}

fn open(kek: &[u8; 32], nonce: &[u8], ct: &[u8]) -> Option<Vec<u8>> {
    if nonce.len() != 12 {
        return None;
    }
    let cipher = Aes256Gcm::new_from_slice(kek).ok()?;
    cipher.decrypt(<&Nonce>::try_from(nonce).ok()?, ct).ok()
}

fn wrap(secret: &str, key: &[u8; 32]) -> Option<Wrapped> {
    let salt = random::<16>().to_vec();
    let kek = derive(secret, &salt)?;
    let (nonce, key) = seal(&kek, key)?;
    Some(Wrapped { salt, nonce, key })
}

fn unwrap(w: &Wrapped, secret: &str) -> Option<[u8; 32]> {
    let kek = derive(secret, &w.salt)?;
    let k = open(&kek, &w.nonce, &w.key)?;
    k.try_into().ok()
}

/// Encrypt with the profile key (used by `vault::protect`).
pub fn seal_with(key: &[u8; 32], data: &[u8]) -> Option<Vec<u8>> {
    let (nonce, ct) = seal(key, data)?;
    let mut out = nonce;
    out.extend(ct);
    Some(out)
}

/// Decrypt what `seal_with` made.
pub fn open_with(key: &[u8; 32], data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 12 {
        return None;
    }
    open(key, &data[..12], &data[12..])
}

impl LockFile {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// The lock file of the profile in `dir`.
    pub fn load_in(dir: &std::path::Path) -> Self {
        let mut l: Self = std::fs::read(dir.join("lock.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        l.dir = Some(dir.to_path_buf());
        l
    }

    pub fn save(&self) {
        let Some(p) = self.dir.as_ref().map(|d| d.join("lock.json")).or_else(path) else {
            return;
        };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = p.with_extension(format!("json.{}.tmp", std::process::id()));
        if std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }

    pub fn has_pin(&self) -> bool {
        self.pin.is_some()
    }

    pub fn has_recovery(&self) -> bool {
        self.recovery.is_some()
    }

    pub fn has_totp(&self) -> bool {
        self.totp.is_some()
    }

    /// Seconds left to wait after too many wrong tries.
    pub fn wait_left(&self) -> u64 {
        self.wait_until.saturating_sub(now())
    }

    pub fn fails(&self) -> u32 {
        self.fails
    }

    /// Is this the profile's key? (A new window is handed it by the window
    /// that opened it, so it doesn't ask for the PIN again.)
    pub fn check_key(&self, key: &[u8; 32]) -> bool {
        self.check
            .as_ref()
            .and_then(|c| open_with(key, c))
            .is_some_and(|plain| plain == CHECK)
    }

    /// Tell the profile's other windows to lock (they look every few seconds).
    pub fn signal_lock() -> u64 {
        let mut l = Self::load();
        l.locked_at = now().max(l.locked_at + 1);
        l.save();
        l.locked_at
    }

    fn failed(&mut self) {
        self.fails += 1;
        // Five free tries, then 30 s, doubling (capped at a day).
        if self.fails >= 5 {
            let wait = (30u64 << (self.fails - 5).min(12)).min(86_400);
            self.wait_until = now() + wait;
        }
        self.save();
    }

    fn succeeded(&mut self) {
        if self.fails != 0 || self.wait_until != 0 {
            self.fails = 0;
            self.wait_until = 0;
            self.save();
        }
    }

    /// Try the PIN; the profile key on success.
    pub fn unlock_pin(&mut self, pin: &str) -> Option<[u8; 32]> {
        if self.wait_left() > 0 {
            return None;
        }
        match self.pin.as_ref().and_then(|w| unwrap(w, pin)) {
            Some(k) => {
                self.succeeded();
                Some(k)
            }
            None => {
                self.failed();
                None
            }
        }
    }

    /// Try the recovery password.
    pub fn unlock_recovery(&mut self, password: &str) -> Option<[u8; 32]> {
        if self.wait_left() > 0 {
            return None;
        }
        match self.recovery.as_ref().and_then(|w| unwrap(w, password)) {
            Some(k) => {
                self.succeeded();
                Some(k)
            }
            None => {
                self.failed();
                None
            }
        }
    }

    /// Try a code from the authenticator app.
    pub fn unlock_totp(&mut self, code: &str) -> Option<[u8; 32]> {
        if self.wait_left() > 0 {
            return None;
        }
        let ok = self
            .totp
            .as_ref()
            .and_then(|t| crate::vault::protect::decrypt(t).ok())
            .is_some_and(|secret| totp_check(&secret, code, now()));
        let key = ok
            .then(|| {
                self.key_windows
                    .as_ref()
                    .and_then(|k| crate::vault::protect::decrypt(k).ok())
                    .and_then(|k| <[u8; 32]>::try_from(k).ok())
            })
            .flatten();
        match key {
            Some(k) => {
                self.succeeded();
                Some(k)
            }
            None => {
                self.failed();
                None
            }
        }
    }

    /// Turn the PIN on: a new profile key, wrapped by the PIN and the ways
    /// back in (at least one). Returns the key.
    pub fn enable(
        &mut self,
        pin: &str,
        recovery: Option<&str>,
        totp_secret: Option<&[u8]>,
    ) -> Option<[u8; 32]> {
        let key = random::<32>();
        self.pin = Some(wrap(pin, &key)?);
        self.recovery = match recovery {
            Some(r) => Some(wrap(r, &key)?),
            None => None,
        };
        self.set_totp_inner(totp_secret, &key)?;
        self.check = seal_with(&key, CHECK);
        self.fails = 0;
        self.wait_until = 0;
        self.save();
        Some(key)
    }

    fn set_totp_inner(&mut self, secret: Option<&[u8]>, key: &[u8; 32]) -> Option<()> {
        match secret {
            Some(s) => {
                self.totp = Some(crate::vault::protect::encrypt(s).ok()?);
                self.key_windows = Some(crate::vault::protect::encrypt(key).ok()?);
            }
            None => {
                self.totp = None;
                self.key_windows = None;
            }
        }
        Some(())
    }

    /// Change the PIN (the profile is unlocked: `key` is its key).
    pub fn change_pin(&mut self, key: &[u8; 32], pin: &str) -> bool {
        match wrap(pin, key) {
            Some(w) => {
                self.pin = Some(w);
                self.save();
                true
            }
            None => false,
        }
    }

    /// Change the ways back in (the profile is unlocked).
    pub fn set_ways(
        &mut self,
        key: &[u8; 32],
        recovery: Option<Option<&str>>,
        totp_secret: Option<Option<&[u8]>>,
    ) -> bool {
        if let Some(r) = recovery {
            self.recovery = match r {
                Some(r) => match wrap(r, key) {
                    Some(w) => Some(w),
                    None => return false,
                },
                None => None,
            };
        }
        if let Some(t) = totp_secret {
            if self.set_totp_inner(t, key).is_none() {
                return false;
            }
        }
        self.save();
        true
    }

    /// Turn the PIN off (the profile is unlocked).
    pub fn disable(&mut self) {
        *self = LockFile {
            idle_minutes: self.idle_minutes,
            locked_at: self.locked_at,
            dir: self.dir.clone(),
            ..Default::default()
        };
        self.save();
    }
}

// ── Authenticator (TOTP, RFC 6238: SHA-1, 6 digits, 30 s) ────────────────────

/// A new random authenticator secret (20 bytes).
pub fn new_totp_secret() -> Vec<u8> {
    random::<20>().to_vec()
}

/// RFC 4648 base32, no padding (what authenticator apps take).
pub fn base32(data: &[u8]) -> String {
    const A: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    let mut buf = 0u32;
    let mut bits = 0;
    for &b in data {
        buf = (buf << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            out.push(A[((buf >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        out.push(A[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

/// The otpauth:// address for the QR code.
pub fn totp_uri(secret: &[u8], profile: &str) -> String {
    let label: String = profile
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    format!(
        "otpauth://totp/Lumox:{label}?secret={}&issuer=Lumox&algorithm=SHA1&digits=6&period=30",
        base32(secret)
    )
}

fn hotp(secret: &[u8], counter: u64) -> u32 {
    use hmac::{Hmac, KeyInit, Mac};
    let Ok(mut mac) = <Hmac<sha1::Sha1> as KeyInit>::new_from_slice(secret) else {
        return u32::MAX;
    };
    mac.update(&counter.to_be_bytes());
    let h = mac.finalize().into_bytes();
    let off = (h[h.len() - 1] & 0x0f) as usize;
    let bin = ((h[off] as u32 & 0x7f) << 24)
        | ((h[off + 1] as u32) << 16)
        | ((h[off + 2] as u32) << 8)
        | h[off + 3] as u32;
    bin % 1_000_000
}

/// Is `code` right now (or up to a minute either side: PC and phone clocks
/// drift)?
pub fn totp_check(secret: &[u8], code: &str, at: u64) -> bool {
    let code: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    let Ok(n) = code.parse::<u32>() else {
        return false;
    };
    if code.len() != 6 {
        return false;
    }
    let step = at / 30;
    (step.saturating_sub(2)..=step + 2).any(|s| hotp(secret, s) == n)
}

/// Check a code against a secret that isn't saved yet (setting it up).
pub fn totp_check_now(secret: &[u8], code: &str) -> bool {
    totp_check(secret, code, now())
}
