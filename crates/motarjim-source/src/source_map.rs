//! Registry of source files keyed by path and compact [`FileId`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::source_file::SourceFile;

/// Compact opaque identifier for a [`SourceFile`] registered in a [`SourceMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serialize", derive(serde::Serialize, serde::Deserialize))]
pub struct FileId(pub u32);

impl FileId {
    /// Returns the raw numeric identifier.
    #[must_use]
    #[inline]
    pub const fn raw(self) -> u32 {
        self.0
    }
}

/// A registry of source files keyed by their filesystem path (and addressable by [`FileId`]).
///
/// Provides fast lookup from a file path or [`FileId`] to its [`SourceFile`],
/// which is used for resolving [`SourceSpan`](motarjim_span::SourceSpan)
/// information and producing rich diagnostic output.
#[derive(Debug, Clone)]
pub struct SourceMap {
    files: HashMap<PathBuf, SourceFile>,
    path_to_id: HashMap<PathBuf, FileId>,
    id_to_path: Vec<Option<PathBuf>>,
}

impl SourceMap {
    /// Creates an empty source map.
    #[must_use]
    pub fn new() -> Self {
        Self {
            files: HashMap::new(),
            path_to_id: HashMap::new(),
            id_to_path: Vec::new(),
        }
    }

    /// Inserts a source file into the map, keyed by its path.
    ///
    /// If a file was already registered for the same path it is replaced
    /// and the old value is returned (keeping its existing [`FileId`]).
    pub fn add(&mut self, file: SourceFile) -> Option<SourceFile> {
        let path = file.path.clone();
        if !self.path_to_id.contains_key(&path) {
            let id = FileId(self.id_to_path.len() as u32);
            self.path_to_id.insert(path.clone(), id);
            self.id_to_path.push(Some(path.clone()));
        }
        self.files.insert(path, file)
    }

    /// Inserts a source file from path and content and returns its assigned [`FileId`].
    pub fn add_file(&mut self, path: impl Into<PathBuf>, content: String) -> FileId {
        let path = path.into();
        let file = SourceFile::new(path.clone(), content);
        self.add(file);
        self.path_to_id[&path]
    }

    /// Returns the [`FileId`] for a registered path, if present.
    #[must_use]
    pub fn file_id(&self, path: &Path) -> Option<FileId> {
        self.path_to_id.get(path).copied()
    }

    /// Returns a reference to the source file at the given path, if any.
    #[must_use]
    pub fn get(&self, path: &Path) -> Option<&SourceFile> {
        self.files.get(path)
    }

    /// Returns a reference to the source file for the given [`FileId`], if any.
    #[must_use]
    pub fn get_by_id(&self, id: FileId) -> Option<&SourceFile> {
        let path = self.id_to_path.get(id.0 as usize)?.as_ref()?;
        self.files.get(path)
    }

    /// Removes the source file at `path`, returning it if it existed.
    pub fn remove(&mut self, path: &Path) -> Option<SourceFile> {
        if let Some(id) = self.path_to_id.remove(path) {
            if let Some(slot) = self.id_to_path.get_mut(id.0 as usize) {
                *slot = None;
            }
        }
        self.files.remove(path)
    }

    /// Returns `true` if a source file is registered for `path`.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        self.files.contains_key(path)
    }

    /// Iterates over all registered source files.
    pub fn iter(&self) -> impl Iterator<Item = &SourceFile> {
        self.files.values()
    }

    /// Returns the number of registered source files.
    #[must_use]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Returns `true` if no source files are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

impl Default for SourceMap {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> IntoIterator for &'a SourceMap {
    type Item = &'a SourceFile;
    type IntoIter = std::collections::hash_map::Values<'a, PathBuf, SourceFile>;

    fn into_iter(self) -> Self::IntoIter {
        self.files.values()
    }
}

impl Extend<SourceFile> for SourceMap {
    fn extend<T: IntoIterator<Item = SourceFile>>(&mut self, iter: T) {
        for file in iter {
            self.add(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_map_crud_and_file_ids() {
        let mut sm = SourceMap::new();
        assert!(sm.is_empty());

        let id_a = sm.add_file("a.html", "<div>a</div>".to_string());
        let id_b = sm.add_file("b.html", "<div>b</div>".to_string());
        assert_ne!(id_a, id_b);
        assert_eq!(sm.len(), 2);
        assert_eq!(sm.file_id(Path::new("a.html")), Some(id_a));
        assert_eq!(sm.get_by_id(id_a).unwrap().content, "<div>a</div>");

        // Replacing preserves FileId
        let old = sm.add(SourceFile::new("a.html", "<p>updated</p>".to_string()));
        assert!(old.is_some());
        assert_eq!(sm.file_id(Path::new("a.html")), Some(id_a));
        assert_eq!(sm.get_by_id(id_a).unwrap().content, "<p>updated</p>");

        // Removing clears both maps
        let removed = sm.remove(Path::new("a.html"));
        assert!(removed.is_some());
        assert!(!sm.contains(Path::new("a.html")));
        assert!(sm.get_by_id(id_a).is_none());
        assert_eq!(sm.len(), 1);
    }
}
