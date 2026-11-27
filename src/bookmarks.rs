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
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Chrome => "Chrome",
            Source::Edge => "Edge",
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
            crate::storage::save_json(FILE, self);
            self.dirty = false;
        }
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
