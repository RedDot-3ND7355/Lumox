//! Bookmarks: folders of saved pages, stored as `bookmarks.json` in the Lumox
//! data folder. Can import from Chrome or Edge (both keep a JSON `Bookmarks` file).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

const FILE: &str = "bookmarks.json";
pub const BAR: &str = "Bookmarks bar";
pub const OTHER: &str = "Other bookmarks";

#[derive(Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Folder {
    pub name: String,
    pub items: Vec<Bookmark>,
}

#[derive(Serialize, Deserialize)]
pub struct Bookmarks {
    pub folders: Vec<Folder>,
    #[serde(skip)]
    dirty: bool,
}

impl Default for Bookmarks {
    fn default() -> Self {
        Self {
            folders: vec![
                Folder {
                    name: BAR.into(),
                    items: Vec::new(),
                },
                Folder {
                    name: OTHER.into(),
                    items: Vec::new(),
                },
            ],
            dirty: false,
        }
    }
}

/// Browsers Lumox can import bookmarks from.
#[derive(Clone, Copy, PartialEq)]
pub enum Source {
    Chrome,
    Edge,
    Firefox,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Chrome => "Chrome",
            Source::Edge => "Edge",
            Source::Firefox => "Firefox",
        }
    }

    /// Where this browser keeps its bookmarks for the default profile.
    /// Every profile's bookmarks file ("Default", "Profile 1", …), newest first.
    fn paths(self) -> Vec<PathBuf> {
        let Some(base) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
            return Vec::new();
        };
        let user_data = match self {
            Source::Chrome => base.join("Google").join("Chrome").join("User Data"),
            Source::Edge => base.join("Microsoft").join("Edge").join("User Data"),
            Source::Firefox => return firefox_backups(),
        };
        let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&user_data) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !(name == "Default" || name.starts_with("Profile ")) {
                    continue;
                }
                for file in ["Bookmarks", "Bookmarks.bak"] {
                    let path = entry.path().join(file);
                    if let Ok(meta) = std::fs::metadata(&path) {
                        let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                        found.push((modified, path));
                        break;
                    }
                }
            }
        }
        found.sort_by(|a, b| b.0.cmp(&a.0));
        found.into_iter().map(|(_, p)| p).collect()
    }

    pub fn is_available(self) -> bool {
        !self.paths().is_empty()
    }
}

impl Bookmarks {
    pub fn load() -> Self {
        let mut b: Self = crate::storage::load_json(FILE).unwrap_or_default();
        for name in [BAR, OTHER] {
            if !b.folders.iter().any(|f| f.name == name) {
                b.folders.push(Folder {
                    name: name.into(),
                    items: Vec::new(),
                });
            }
        }
        b
    }

    pub fn save_if_dirty(&mut self) {
        if self.dirty {
            if let Some(merged) = crate::storage::merge_disk::<Bookmarks>(FILE, self) {
                self.folders = merged.folders;
            }
            crate::storage::save_json(FILE, self);
            self.dirty = false;
        }
    }

    /// Save on the next save (the PIN key changed, or a save was held back
    /// while the profile was locked).
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    pub fn total(&self) -> usize {
        self.folders.iter().map(|f| f.items.len()).sum()
    }

    pub fn contains(&self, url: &str) -> bool {
        self.folders
            .iter()
            .any(|f| f.items.iter().any(|b| b.url == url))
    }

    /// Star button: add to the bookmarks bar, or remove everywhere if already saved.
    /// Returns true if the page is now bookmarked.
    pub fn toggle(&mut self, url: &str, title: &str) -> bool {
        if self.contains(url) {
            for folder in &mut self.folders {
                folder.items.retain(|b| b.url != url);
            }
            self.dirty = true;
            false
        } else {
            self.add(BAR, url, title);
            true
        }
    }

    /// Index of the folder holding this address.
    pub fn folder_of(&self, url: &str) -> Option<usize> {
        self.folders
            .iter()
            .position(|f| f.items.iter().any(|b| b.url == url))
    }

    /// Move a saved address into another folder.
    pub fn move_to(&mut self, url: &str, folder: usize) {
        let Some(from) = self.folder_of(url) else {
            return;
        };
        if from == folder || folder >= self.folders.len() {
            return;
        }
        let i = self.folders[from]
            .items
            .iter()
            .position(|b| b.url == url)
            .unwrap();
        let item = self.folders[from].items.remove(i);
        self.folders[folder].items.push(item);
        self.dirty = true;
    }

    /// Change the name of a saved address.
    pub fn rename(&mut self, url: &str, title: &str) {
        for b in self.folders.iter_mut().flat_map(|f| f.items.iter_mut()) {
            if b.url == url && b.title != title {
                b.title = title.to_string();
                self.dirty = true;
            }
        }
    }

    pub fn add(&mut self, folder: &str, url: &str, title: &str) {
        let title = if title.trim().is_empty() {
            url.to_string()
        } else {
            title.to_string()
        };
        let index = match self.folders.iter().position(|f| f.name == folder) {
            Some(i) => i,
            None => {
                self.folders.push(Folder {
                    name: folder.into(),
                    items: Vec::new(),
                });
                self.folders.len() - 1
            }
        };
        self.folders[index].items.push(Bookmark {
            title,
            url: url.to_string(),
        });
        self.dirty = true;
    }

    pub fn remove(&mut self, folder: usize, item: usize) {
        if let Some(f) = self.folders.get_mut(folder) {
            if item < f.items.len() {
                f.items.remove(item);
                self.dirty = true;
            }
        }
    }

    /// Add a new empty folder named "New folder", "New folder 2", …; returns its index.
    pub fn new_folder(&mut self) -> usize {
        let mut name = "New folder".to_string();
        let mut n = 2;
        while self.folders.iter().any(|f| f.name == name) {
            name = format!("New folder {n}");
            n += 1;
        }
        self.folders.push(Folder {
            name,
            items: Vec::new(),
        });
        self.dirty = true;
        self.folders.len() - 1
    }

    /// Delete a folder you made (the two built-in folders stay).
    pub fn delete_folder(&mut self, index: usize) {
        if let Some(f) = self.folders.get(index) {
            if f.name != BAR && f.name != OTHER {
                self.folders.remove(index);
                self.dirty = true;
            }
        }
    }

    pub fn rename_folder(&mut self, index: usize, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(f) = self.folders.get_mut(index) {
            if f.name != BAR && f.name != OTHER && f.name != name {
                f.name = name.to_string();
                self.dirty = true;
            }
        }
    }

    /// Import from Chrome or Edge. Their bookmarks bar goes into ours, other
    /// bookmarks into "Other bookmarks", and each of their top-level folders
    /// becomes a Lumox folder (sub-folders are flattened into it).
    /// Pages already saved are skipped. Returns how many were added.
    pub fn import(&mut self, source: Source) -> Result<usize, String> {
        let paths = source.paths();
        if paths.is_empty() {
            return Err(format!("No {} bookmarks found on this PC", source.name()));
        }
        if source == Source::Firefox {
            // Newest backup of each profile.
            let mut added = 0;
            let mut read_any = false;
            for path in paths {
                let Some(json) = std::fs::read(&path).ok().and_then(|b| mozlz4(&b)) else {
                    continue;
                };
                let Ok(root) = serde_json::from_slice::<Value>(&json) else {
                    continue;
                };
                read_any = true;
                added += self.import_firefox(&root, None);
            }
            if !read_any {
                return Err("Firefox's bookmark backups couldn't be read".into());
            }
            return Ok(added);
        }
        let mut added = 0;
        let mut read_any = false;
        for path in paths {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(json) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(roots) = json.get("roots") else {
                continue;
            };
            read_any = true;
            added += self.import_roots(roots);
        }
        if !read_any {
            return Err(format!(
                "{}'s bookmarks file couldn't be read",
                source.name()
            ));
        }
        Ok(added)
    }

    fn import_roots(&mut self, roots: &Value) -> usize {
        let mut added = 0;
        for (root, target) in [("bookmark_bar", BAR), ("other", OTHER), ("synced", OTHER)] {
            let Some(children) = roots
                .get(root)
                .and_then(|r| r.get("children"))
                .and_then(Value::as_array)
            else {
                continue;
            };
            for node in children {
                match node.get("type").and_then(Value::as_str) {
                    Some("url") => added += self.import_url(target, node),
                    Some("folder") => {
                        let name = node
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("Imported")
                            .to_string();
                        let mut urls = Vec::new();
                        collect_urls(node, &mut urls);
                        for url_node in urls {
                            added += self.import_url(&name, url_node);
                        }
                    }
                    _ => {}
                }
            }
        }
        added
    }

    /// Firefox's backup tree: containers with children, places with a `uri`.
    /// The toolbar goes to the bookmarks bar, top-level folders keep their name.
    fn import_firefox(&mut self, node: &Value, folder: Option<&str>) -> usize {
        let mut added = 0;
        let Some(children) = node.get("children").and_then(Value::as_array) else {
            return 0;
        };
        for child in children {
            let kind = child.get("type").and_then(Value::as_str).unwrap_or("");
            let title = child.get("title").and_then(Value::as_str).unwrap_or("");
            match kind {
                "text/x-moz-place" => {
                    let url = child.get("uri").and_then(Value::as_str).unwrap_or("");
                    if (url.starts_with("http://") || url.starts_with("https://"))
                        && !self.contains(url)
                    {
                        self.add(
                            folder.unwrap_or(OTHER),
                            url,
                            if title.is_empty() { url } else { title },
                        );
                        added += 1;
                    }
                }
                "text/x-moz-place-container" => {
                    let root = child.get("root").and_then(Value::as_str).unwrap_or("");
                    let target = match (folder, root) {
                        (_, "toolbarFolder") => BAR.to_string(),
                        (
                            None,
                            "bookmarksMenuFolder" | "unfiledBookmarksFolder" | "mobileFolder",
                        ) => OTHER.to_string(),
                        (None, _) | (Some(_), _) => {
                            if folder.is_none() || folder == Some(BAR) || folder == Some(OTHER) {
                                if title.is_empty() {
                                    OTHER.to_string()
                                } else {
                                    title.to_string()
                                }
                            } else {
                                folder.unwrap_or(OTHER).to_string()
                            }
                        }
                    };
                    added += self.import_firefox(child, Some(&target));
                }
                _ => {}
            }
        }
        added
    }

    fn import_url(&mut self, folder: &str, node: &Value) -> usize {
        let url = node.get("url").and_then(Value::as_str).unwrap_or_default();
        if !(url.starts_with("http://") || url.starts_with("https://")) || self.contains(url) {
            return 0;
        }
        let title = node.get("name").and_then(Value::as_str).unwrap_or(url);
        self.add(folder, url, title);
        1
    }
}

fn collect_urls<'a>(node: &'a Value, out: &mut Vec<&'a Value>) {
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            match child.get("type").and_then(Value::as_str) {
                Some("url") => out.push(child),
                Some("folder") => collect_urls(child, out),
                _ => {}
            }
        }
    }
}

/// Firefox keeps dated bookmark backups (`bookmarkbackups/*.jsonlz4`) in each
/// profile; the newest one of every profile, newest first.
fn firefox_backups() -> Vec<PathBuf> {
    let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    let profiles = appdata.join("Mozilla").join("Firefox").join("Profiles");
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for profile in std::fs::read_dir(profiles).into_iter().flatten().flatten() {
        let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
        for entry in std::fs::read_dir(profile.path().join("bookmarkbackups"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonlz4") {
                continue;
            }
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            if newest.as_ref().is_none_or(|(t, _)| modified > *t) {
                newest = Some((modified, path));
            }
        }
        found.extend(newest);
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// Mozilla's "mozLz40\0" container: magic, decompressed size, one LZ4 block.
fn mozlz4(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 12 || &bytes[..8] != b"mozLz40\0" {
        return None;
    }
    let size = u32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize;
    lz4_block(&bytes[12..], size)
}

/// A plain LZ4 block decoder (literals + back-references).
fn lz4_block(src: &[u8], size_hint: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(size_hint);
    let mut i = 0;
    let read_len = |i: &mut usize, mut n: usize| -> Option<usize> {
        if n == 15 {
            loop {
                let b = *src.get(*i)?;
                *i += 1;
                n += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        Some(n)
    };
    while i < src.len() {
        let token = src[i];
        i += 1;
        let lit = read_len(&mut i, (token >> 4) as usize)?;
        out.extend_from_slice(src.get(i..i + lit)?);
        i += lit;
        if i >= src.len() {
            break;
        }
        let offset = u16::from_le_bytes([*src.get(i)?, *src.get(i + 1)?]) as usize;
        i += 2;
        if offset == 0 || offset > out.len() {
            return None;
        }
        let len = read_len(&mut i, (token & 15) as usize)? + 4;
        let start = out.len() - offset;
        for k in 0..len {
            let b = out[start + k];
            out.push(b);
        }
    }
    Some(out)
}
