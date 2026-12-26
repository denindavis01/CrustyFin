//! Artwork kept on disk, so that Home has its pictures at launch without asking a server.
//!
//! Only pictures whose address changes with them are kept: Jellyfin puts a `tag` in it. So a
//! file never goes out of date, and the oldest ones go when there are too many.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

const MAX_TOTAL: u64 = 300 * 1024 * 1024;
const MAX_FILE: usize = 8 * 1024 * 1024;
/// A file read again after this long counts as new.
const TOUCH_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

pub struct ImageCache {
    dir: PathBuf,
}

impl ImageCache {
    /// Keep pictures in `dir`, and make room there once the app has started.
    pub fn open(dir: PathBuf) -> Self {
        let trimmed = dir.clone();
        let _ = std::thread::Builder::new()
            .name("image-cache-trim".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_secs(30));
                trim(&trimmed, MAX_TOTAL);
            });
        Self { dir }
    }

    /// Where the picture at `url` is kept, if it is one to keep.
    pub fn file_for(&self, url: &str) -> Option<PathBuf> {
        let (path, query) = url.split_once('?')?;
        let tagged = query
            .split('&')
            .any(|p| p.strip_prefix("tag=").is_some_and(|tag| !tag.is_empty()));
        if !tagged || !path.contains("/Images/") {
            return None;
        }
        // A server has one address at home and another one away, with the same pictures.
        let picture = url.find("/Items/").map_or(url, |at| &url[at..]);
        let name = Sha256::digest(picture.as_bytes());
        let name: String = name.iter().map(|b| format!("{b:02x}")).collect();
        Some(self.dir.join(name))
    }
}

/// The picture in `file`, which counts as used now.
pub fn read(file: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(file).ok().filter(|b| !b.is_empty())?;
    let used = std::fs::metadata(file).and_then(|m| m.modified());
    if used.is_ok_and(|at| at.elapsed().is_ok_and(|ago| ago > TOUCH_AFTER))
        && let Ok(file) = std::fs::File::options().write(true).open(file)
    {
        let _ = file.set_modified(SystemTime::now());
    }
    Some(bytes)
}

/// Keep a picture. It is written beside `file` first, so half of one is never read.
pub fn write(file: &Path, bytes: &[u8]) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if bytes.is_empty() || bytes.len() > MAX_FILE {
        return;
    }
    let part = file.with_extension(format!(
        "{}-{}.part",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let written = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::File::create(&part))
        .and_then(|mut f| f.write_all(bytes))
        .and_then(|()| std::fs::rename(&part, file));
    if let Err(err) = written {
        log::debug!("A picture wasn't kept: {err}");
        let _ = std::fs::remove_file(&part);
    }
}

/// Remove the files used longest ago until at most four fifths of `max` bytes are left, if there
/// are more than `max`.
fn trim(dir: &Path, max: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok().filter(|m| m.is_file())?;
            Some((meta.modified().ok()?, meta.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
    if total <= max {
        return;
    }
    files.sort();
    for (_, len, path) in files {
        if total <= max / 5 * 4 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_whose_address_changes_with_them_are_kept_and_the_oldest_go_first() {
        let dir = std::env::temp_dir().join(format!("crustyfin-images-{}", std::process::id()));
        let cache = ImageCache { dir: dir.clone() };
        let url = |tag: &str| format!("http://jf/Items/1/Images/Primary?quality=90&tag={tag}");
        let untagged = "http://jf/Items/1/Images/Primary?quality=90";
        assert!(cache.file_for(untagged).is_none());
        assert!(cache.file_for(&url("")).is_none());
        assert!(cache.file_for("http://jf/Items?tag=a").is_none());
        let away = url("a").replace("http://jf", "https://example.org/jf");
        assert_eq!(cache.file_for(&url("a")), cache.file_for(&away));

        let files: Vec<_> = ["a", "b", "c"]
            .iter()
            .map(|tag| cache.file_for(&url(tag)).unwrap())
            .collect();
        for (age, file) in files.iter().enumerate() {
            assert!(read(file).is_none());
            write(file, &[7; 100]);
            let used = SystemTime::now() - Duration::from_secs(1000 - age as u64);
            let handle = std::fs::File::options().write(true).open(file).unwrap();
            handle.set_modified(used).unwrap();
        }
        trim(&dir, 300);
        assert!(read(&files[0]).is_some());
        trim(&dir, 299);
        assert!(read(&files[0]).is_none());
        assert_eq!(read(&files[2]).unwrap(), [7; 100]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
