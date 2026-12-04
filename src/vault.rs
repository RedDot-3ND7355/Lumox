//! The Lumox password vault.
//!
//! Logins are kept in memory and saved to `%LOCALAPPDATA%\Lumox\passwords.vault`,
//! encrypted with Windows DPAPI (the same protection Chrome uses on Windows):
//! only the signed-in Windows user can decrypt the file. On other systems the
//! vault is memory-only for now — passwords are never written to disk unencrypted.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tracing::{info, warn};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Login {
    /// Site the login belongs to, e.g. "github.com".
    pub site: String,
    pub username: String,
    pub password: String,
}

/// How a saved password looks to the checkup.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Health {
    Ok,
    Weak,
    Reused,
}

/// A saved payment card. The security code (CVC) is never stored.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub name: String,
    /// Digits only.
    pub number: String,
    pub exp_month: u8,
    pub exp_year: u16,
    #[serde(default)]
    pub nickname: String,
}

impl Card {
    pub fn last4(&self) -> &str {
        let n = self.number.len();
        &self.number[n.saturating_sub(4)..]
    }

    /// The card network, from the number's first digits.
    pub fn network(&self) -> &'static str {
        let n = &self.number;
        let two: u32 = n.get(..2).and_then(|s| s.parse().ok()).unwrap_or(0);
        let four: u32 = n.get(..4).and_then(|s| s.parse().ok()).unwrap_or(0);
        if n.starts_with('4') {
            "Visa"
        } else if (51..=55).contains(&two) || (2221..=2720).contains(&four) {
            "Mastercard"
        } else if two == 34 || two == 37 {
            "Amex"
        } else if n.starts_with("6011") || n.starts_with("65") || (644..=649).contains(&(four / 10))
        {
            "Discover"
        } else {
            "Card"
        }
    }

    /// The masked number shown on Lumox's cards.
    pub fn masked(&self) -> String {
        format!("•••• {}", self.last4())
    }

    pub fn expiry(&self) -> String {
        format!("{:02}/{:02}", self.exp_month, self.exp_year % 100)
    }
}

/// Luhn check for a card number (digits only).
pub fn card_number_ok(number: &str) -> bool {
    let digits: Vec<u32> = number.chars().filter_map(|c| c.to_digit(10)).collect();
    if digits.len() < 12 || digits.len() > 19 || digits.len() != number.len() {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| {
            if i % 2 == 1 {
                let x = d * 2;
                if x > 9 {
                    x - 9
                } else {
                    x
                }
            } else {
                d
            }
        })
        .sum();
    sum % 10 == 0
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct VaultFile {
    version: u32,
    logins: Vec<Login>,
    #[serde(default)]
    cards: Vec<Card>,
    /// The Lumox PIN that unlocks card autofill (inside the encrypted file).
    #[serde(default)]
    pin: Option<String>,
}

pub struct Vault {
    logins: Vec<Login>,
    cards: Vec<Card>,
    pin: Option<String>,
    /// Why the vault couldn't be loaded or saved, shown in the manager.
    pub problem: Option<String>,
    /// The file exists but couldn't be read or opened: never write over it.
    load_failed: bool,
    /// What the file held when this window last read or wrote it, and its
    /// modified time: another Lumox window may have saved since.
    base: VaultFile,
    disk_modified: Option<std::time::SystemTime>,
}

/// Entries we changed win; entries the other window added or changed (and we
/// didn't touch) are kept; entries either side deleted stay deleted.
fn merge_entries<T: Clone + PartialEq, K: PartialEq>(
    base: &[T],
    ours: &[T],
    theirs: &[T],
    key: impl Fn(&T) -> K,
) -> Vec<T> {
    let find = |list: &[T], k: &K| list.iter().find(|x| key(x) == *k).cloned();
    let mut out: Vec<T> = Vec::new();
    for o in ours {
        let k = key(o);
        let b = find(base, &k);
        match (b, find(theirs, &k)) {
            // Unchanged here but edited there: take theirs.
            (Some(b), Some(t)) if b == *o && t != b => out.push(t),
            // Unchanged here, deleted there: drop it.
            (Some(b), None) if b == *o => {}
            _ => out.push(o.clone()),
        }
    }
    for t in theirs {
        let k = key(t);
        let ours_has = ours.iter().any(|x| key(x) == k);
        let base_has = base.iter().any(|x| key(x) == k);
        if !ours_has && !base_has {
            out.push(t.clone()); // added there
        }
    }
    out
}

impl Vault {
    pub fn load() -> Self {
        let mut vault = Self {
            logins: Vec::new(),
            cards: Vec::new(),
            pin: None,
            problem: None,
            load_failed: false,
            base: VaultFile::default(),
            disk_modified: None,
        };
        let Some(path) = vault_path() else {
            vault.problem = Some("Passwords are kept for this session only on this system.".into());
            return vault;
        };
        match std::fs::read(&path) {
            Ok(encrypted) => match unseal(&encrypted).and_then(|plain| {
                serde_json::from_slice::<VaultFile>(&plain).map_err(|e| e.to_string())
            }) {
                Ok(file) => {
                    info!("Loaded {} saved logins", file.logins.len());
                    vault.disk_modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                    vault.base = file.clone();
                    vault.logins = file.logins;
                    vault.cards = file.cards;
                    vault.pin = file.pin;
                }
                Err(error) => {
                    warn!("Could not open the password vault: {error}");
                    vault.problem =
                        Some("The saved vault couldn't be opened, so it wasn't changed.".into());
                    vault.load_failed = true;
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                // Locked by another program, permissions…: keep the file as it is.
                vault.problem = Some(format!(
                    "Couldn't read the vault ({error}), so it wasn't changed. Restart Lumox to try again."
                ));
                vault.load_failed = true;
            }
        }
        vault
    }

    /// The vault of a locked profile: empty, and never written.
    pub fn locked() -> Self {
        Self {
            logins: Vec::new(),
            cards: Vec::new(),
            pin: None,
            problem: Some("The profile is locked.".into()),
            load_failed: true,
            base: VaultFile::default(),
            disk_modified: None,
        }
    }

    /// Write the vault again (the profile key changed: PIN on or off).
    pub fn reseal(&mut self) {
        if !self.load_failed {
            self.save();
        }
    }

    pub fn logins(&self) -> &[Login] {
        &self.logins
    }

    pub fn is_encrypted_on_disk(&self) -> bool {
        vault_path().is_some()
    }

    pub fn add(&mut self, login: Login) {
        self.logins.push(login);
        self.logins
            .sort_by(|a, b| a.site.cmp(&b.site).then(a.username.cmp(&b.username)));
        self.save();
    }

    /// Import a password CSV exported from Chrome, Edge, Brave, Firefox or Bitwarden
    /// (columns found by header name: url/origin, username/login, password).
    /// Logins already in the vault are skipped. Returns how many were added.
    pub fn import_csv(&mut self, text: &str) -> Result<usize, String> {
        let rows = parse_csv(text);
        let Some(header) = rows.first() else {
            return Err("The file is empty.".into());
        };
        let col = |names: &[&str]| {
            header
                .iter()
                .position(|h| names.iter().any(|n| h.trim().eq_ignore_ascii_case(n)))
        };
        let url = col(&["url", "origin", "login_uri", "website", "web site"]);
        let name = col(&["name", "title"]);
        let user = col(&["username", "login", "login_username", "user", "email"]);
        let pass = col(&["password", "login_password"]);
        let (Some(user), Some(pass)) = (user, pass) else {
            return Err("No username and password columns were found in that file.".into());
        };
        let mut added = 0;
        for row in rows.iter().skip(1) {
            let get = |i: Option<usize>| i.and_then(|i| row.get(i)).map(|s| s.trim().to_string());
            let password = get(Some(pass)).unwrap_or_default();
            if password.is_empty() {
                continue;
            }
            let raw_site = get(url)
                .filter(|s| !s.is_empty())
                .or_else(|| get(name))
                .unwrap_or_default();
            let site = raw_site
                .split("://")
                .last()
                .unwrap_or("")
                .split('/')
                .next()
                .unwrap_or("")
                .trim_start_matches("www.")
                .to_string();
            if site.is_empty() {
                continue;
            }
            let username = get(Some(user)).unwrap_or_default();
            if self
                .logins
                .iter()
                .any(|l| l.site == site && l.username == username && l.password == password)
            {
                continue;
            }
            self.logins.push(Login {
                site,
                username,
                password,
            });
            added += 1;
        }
        self.logins
            .sort_by(|a, b| a.site.cmp(&b.site).then(a.username.cmp(&b.username)));
        self.save();
        Ok(added)
    }

    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    pub fn add_card(&mut self, card: Card) {
        self.cards.push(card);
        self.save();
    }

    pub fn remove_card(&mut self, index: usize) {
        if index < self.cards.len() {
            self.cards.remove(index);
            self.save();
        }
    }

    pub fn has_pin(&self) -> bool {
        self.pin.is_some()
    }

    pub fn set_pin(&mut self, pin: &str) {
        self.pin = Some(pin.to_string());
        self.save();
    }

    /// Compare without stopping at the first wrong digit.
    pub fn check_pin(&self, pin: &str) -> bool {
        let Some(saved) = &self.pin else { return false };
        saved.len() == pin.len()
            && saved
                .bytes()
                .zip(pin.bytes())
                .fold(0u8, |acc, (a, b)| acc | (a ^ b))
                == 0
    }

    pub fn update(&mut self, index: usize, login: Login) {
        if let Some(slot) = self.logins.get_mut(index) {
            *slot = login;
            self.save();
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.logins.len() {
            self.logins.remove(index);
            self.save();
        }
    }

    /// Checkup result for every login, in the same order as `logins()`.
    pub fn health(&self) -> Vec<Health> {
        let mut uses: HashMap<&str, usize> = HashMap::new();
        for login in &self.logins {
            *uses.entry(login.password.as_str()).or_default() += 1;
        }
        self.logins
            .iter()
            .map(|login| {
                if is_weak(&login.password) {
                    Health::Weak
                } else if uses.get(login.password.as_str()).copied().unwrap_or(0) > 1 {
                    Health::Reused
                } else {
                    Health::Ok
                }
            })
            .collect()
    }

    fn save(&mut self) {
        let Some(path) = vault_path() else { return };
        // Never overwrite a vault we failed to read or open.
        if self.load_failed {
            return;
        }
        // Another Lumox window saved since we read it: merge its changes.
        let on_disk = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if on_disk.is_some() && on_disk != self.disk_modified {
            let theirs = std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|enc| unseal(&enc))
                .and_then(|plain| {
                    serde_json::from_slice::<VaultFile>(&plain).map_err(|e| e.to_string())
                });
            match theirs {
                Ok(theirs) => {
                    self.logins =
                        merge_entries(&self.base.logins, &self.logins, &theirs.logins, |l| {
                            (l.site.clone(), l.username.clone())
                        });
                    self.cards = merge_entries(&self.base.cards, &self.cards, &theirs.cards, |c| {
                        c.number.clone()
                    });
                    if self.pin == self.base.pin {
                        self.pin = theirs.pin.clone();
                    }
                }
                Err(error) => {
                    warn!("The vault changed on disk but couldn't be read: {error}");
                    self.problem = Some(
                        "Another window changed the vault and it couldn't be read, so it wasn't saved."
                            .into(),
                    );
                    return;
                }
            }
        }
        let file = VaultFile {
            version: 1,
            logins: self.logins.clone(),
            cards: self.cards.clone(),
            pin: self.pin.clone(),
        };
        let result = serde_json::to_vec(&file)
            .map_err(|e| e.to_string())
            .and_then(|plain| seal(&plain))
            .and_then(|encrypted| {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                // Write to a temp file first so a crash can't leave a half-written vault.
                // (Unique per process: two Lumox windows may save at once.)
                let tmp = path.with_extension(format!("vault.{}.tmp", std::process::id()));
                std::fs::write(&tmp, encrypted).map_err(|e| e.to_string())?;
                std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
            });
        match result {
            Ok(()) => {
                self.problem = None;
                self.disk_modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                self.base = file;
            }
            Err(error) => {
                warn!("Could not save the password vault: {error}");
                self.problem = Some(format!("Couldn't save the vault: {error}"));
            }
        }
    }
}

/// A simple strength check: short, single-kind or very common passwords are weak.
pub fn is_weak(password: &str) -> bool {
    const COMMON: [&str; 10] = [
        "password", "123456", "12345678", "qwerty", "letmein", "111111", "123123", "abc123",
        "iloveyou", "admin",
    ];
    let kinds = [
        password.chars().any(|c| c.is_ascii_lowercase()),
        password.chars().any(|c| c.is_ascii_uppercase()),
        password.chars().any(|c| c.is_ascii_digit()),
        password.chars().any(|c| !c.is_ascii_alphanumeric()),
    ]
    .iter()
    .filter(|k| **k)
    .count();
    password.chars().count() < 8 || kinds < 2 || COMMON.contains(&password.to_lowercase().as_str())
}

/// Make a strong random password (for the "Generate" button), using the
/// operating system's secure random number generator.
pub fn generate_password() -> String {
    // 64 characters, so each random byte maps to one without bias (byte & 63).
    // Look-alikes (I, O, l, 0, 1) are left out.
    const CHARS: &[u8; 64] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789-_!@#%$";
    let mut bytes = [0u8; 18];
    if getrandom::fill(&mut bytes).is_err() {
        return String::new();
    }
    bytes
        .iter()
        .map(|b| CHARS[(b & 63) as usize] as char)
        .collect()
}

/// Each profile has its own vault (the main profile's stays where it always
/// was); guest windows keep logins for the session only.
fn vault_path() -> Option<PathBuf> {
    if !cfg!(windows) || crate::storage::mode() == crate::storage::Mode::Guest {
        return None;
    }
    if crate::storage::profile().is_some() {
        return crate::storage::data_dir().map(|d| d.join("passwords.vault"));
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("Lumox").join("passwords.vault"))
}

/// The profile key while a PIN-locked profile is unlocked (see
/// `profile_lock`). None: no PIN, or locked.
static PROFILE_KEY: std::sync::Mutex<Option<[u8; 32]>> = std::sync::Mutex::new(None);

pub fn set_profile_key(key: Option<[u8; 32]>) {
    if let Ok(mut k) = PROFILE_KEY.lock() {
        *k = key;
    }
}

pub fn profile_key() -> Option<[u8; 32]> {
    PROFILE_KEY.lock().ok().and_then(|k| *k)
}

/// Marks data encrypted with the profile key (inside the Windows layer).
const KEYED: &[u8] = b"LMXK1";

/// Encrypt saved data (passwords, cookies): with the profile key when the
/// profile has a PIN, then with the Windows account.
pub fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
    use crate::profile_lock::KeyState;
    match crate::profile_lock::key_state() {
        KeyState::Missing => Err("The profile is locked".to_string()),
        KeyState::Current(key) => {
            let mut inner = KEYED.to_vec();
            inner.extend(
                crate::profile_lock::seal_with(&key, plain)
                    .ok_or_else(|| "Couldn't encrypt with the profile key".to_string())?,
            );
            protect::encrypt(&inner)
        }
        KeyState::NoPin => protect::encrypt(plain),
    }
}

/// Decrypt what `seal` made (needs the profile key if it was used).
pub fn unseal(data: &[u8]) -> Result<Vec<u8>, String> {
    let inner = protect::decrypt(data)?;
    match inner.strip_prefix(KEYED) {
        Some(rest) => {
            let key = profile_key().ok_or_else(|| "The profile is locked".to_string())?;
            crate::profile_lock::open_with(&key, rest)
                .ok_or_else(|| "Wrong profile key".to_string())
        }
        None => Ok(inner),
    }
}

/// Encryption with Windows DPAPI (CryptProtectData / CryptUnprotectData).
#[cfg(windows)]
pub(crate) mod protect {
    use std::ptr;

    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    const ENTROPY: &[u8] = b"Lumox password vault v1";

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        }
    }

    pub fn encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(plain);
        let entropy = blob(ENTROPY);
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        // SAFETY: all pointers point at live buffers for the duration of the call;
        // the output buffer is allocated by Windows and freed with LocalFree below.
        let ok = unsafe {
            CryptProtectData(
                &input,
                ptr::null(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        take(ok, output, "encrypt")
    }

    pub fn decrypt(encrypted: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(encrypted);
        let entropy = blob(ENTROPY);
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        // SAFETY: as in `encrypt`.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        take(ok, output, "decrypt")
    }

    fn take(ok: i32, output: CRYPT_INTEGER_BLOB, what: &str) -> Result<Vec<u8>, String> {
        if ok == 0 || output.pbData.is_null() {
            return Err(format!("Windows could not {what} the vault"));
        }
        // SAFETY: Windows returned a buffer of `cbData` bytes at `pbData`.
        let bytes =
            unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
        // SAFETY: the buffer was allocated by CryptProtectData/CryptUnprotectData with LocalAlloc.
        unsafe { LocalFree(output.pbData as _) };
        Ok(bytes)
    }
}

#[cfg(not(windows))]
pub(crate) mod protect {
    pub fn encrypt(_: &[u8]) -> Result<Vec<u8>, String> {
        Err("no secure storage on this system yet".into())
    }
    pub fn decrypt(_: &[u8]) -> Result<Vec<u8>, String> {
        Err("no secure storage on this system yet".into())
    }
}

/// A small RFC 4180 CSV reader: quoted fields, doubled quotes, newlines inside quotes.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let text = text.trim_start_matches('\u{feff}');
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
        } else {
            match c {
                '"' => quoted = true,
                ',' => row.push(std::mem::take(&mut field)),
                '\r' => {}
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    if row.iter().any(|f| !f.is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                _ => field.push(c),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}
