//! Where a download's files are, and what they are called.
//!
//! Each download has a folder of its own, named after the title so that people find their way,
//! with an id so that two never meet. Names are made here: a server's text is only ever part of
//! one, never a path.

use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Kind, SavedTitle};
use crate::models::{MediaItem, MediaSourceItem};

pub(super) const PART: &str = "part";
const MANIFEST: &str = "title.json";
const NAME_CHARS: usize = 80;
/// Some systems count bytes, and allow 255 of them.
const NAME_BYTES: usize = 180;

/// What a finished download tells about itself, in case the database is lost or the drive comes
/// from elsewhere. It has no address and no sign-in.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Manifest {
    pub version: u32,
    pub id: String,
    /// The server's own id: the one in the database is this installation's.
    pub jellyfin_id: String,
    pub user_id: String,
    pub item_id: String,
    pub source_id: String,
    pub kind: Kind,
    pub file: String,
    pub size: u64,
    pub finished: i64,
    pub title: SavedTitle,
}

/// `text` as a part of a file name that every system takes.
fn clean(text: &str) -> String {
    let spaced: String = text
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut name = String::new();
    for word in spaced.split_whitespace() {
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(word);
    }
    let mut short: String = name.chars().take(NAME_CHARS).collect();
    while short.len() > NAME_BYTES {
        short.pop();
    }
    // Windows drops these at the end, and one at the start hides a file elsewhere.
    let short = short.trim_matches([' ', '.']);
    if short.is_empty() {
        return "Title".into();
    }
    let stem = short.split('.').next().unwrap_or(short).trim_end();
    let device = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|d| stem.eq_ignore_ascii_case(d))
        || (stem.len() == 4
            && stem.is_char_boundary(3)
            && ["COM", "LPT"]
                .iter()
                .any(|d| stem[..3].eq_ignore_ascii_case(d))
            && stem.as_bytes()[3].is_ascii_digit());
    if device {
        return format!("_{short}");
    }
    short.to_owned()
}

/// What people call `item`: "Arrival (2016)", or "The Show S01E02 Pilot".
pub(super) fn title_name(item: &MediaItem) -> String {
    let name = match (&item.series_title, item.season_number, item.episode_number) {
        (Some(show), Some(season), Some(episode)) => {
            // A long show's name mustn't push the number out.
            let show: String = show.chars().take(NAME_CHARS / 2).collect();
            format!("{show} S{season:02}E{episode:02} {}", item.title)
        }
        _ if item.year > 0 => {
            let title: String = item.title.chars().take(NAME_CHARS - 7).collect();
            format!("{title} ({})", item.year)
        }
        _ => item.title.clone(),
    };
    clean(&name)
}

pub(super) fn folder_name(item: &MediaItem, id: &str) -> String {
    format!("{} [{id}]", title_name(item))
}

/// Whether `folder` is the one made for the download with this id.
pub(super) fn is_folder_of(folder: &str, id: &str) -> bool {
    is_plain_name(folder) && !id.is_empty() && folder.ends_with(&format!(" [{id}]"))
}

/// The video's name, ending as it does on the server.
pub(super) fn media_name(item: &MediaItem, source: &MediaSourceItem) -> String {
    let ending = |text: &str| {
        let text = text.trim().to_ascii_lowercase();
        let fits = (1..=5).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric());
        fits.then_some(text)
    };
    let on_server = source.path.as_deref().and_then(|path| {
        let file = path.rsplit(['/', '\\']).next()?;
        ending(file.rsplit_once('.')?.1)
    });
    let container = source.container.as_deref().unwrap_or_default();
    // It can name several, as in "mov,mp4,m4a".
    let container = ending(container.split(',').next().unwrap_or_default());
    let end = on_server.or(container).unwrap_or_else(|| "mkv".into());
    // `part` is what an unfinished one is called.
    let end = if end == PART { "mkv".into() } else { end };
    format!("{}.{end}", title_name(item))
}

/// Whether `name` is a single name, and so stays in the folder it is put in.
pub(super) fn is_plain_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(_)))
        && parts.next().is_none()
        && !name.contains(['/', '\\', ':'])
}

/// Whether `name` stays in the folder it is put in, one level deep at most, as "art/poster".
pub(super) fn is_inside(name: &str) -> bool {
    match name.split_once('/') {
        Some((folder, file)) => is_plain_name(folder) && is_plain_name(file),
        None => is_plain_name(name),
    }
}

pub(super) fn part_of(media: &Path) -> PathBuf {
    let mut name = media.as_os_str().to_owned();
    name.push(".");
    name.push(PART);
    name.into()
}

/// Write a small file whole or not at all.
pub(super) fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = part_of(path);
    let mut file = std::fs::File::create(&part)?;
    io::Write::write_all(&mut file, bytes)?;
    file.sync_data()?;
    drop(file);
    std::fs::rename(part, path)
}

pub(super) fn write_manifest(folder: &Path, manifest: &Manifest) -> io::Result<()> {
    write_whole(
        &folder.join(MANIFEST),
        &serde_json::to_vec_pretty(manifest)?,
    )
}

/// The finished downloads in `root`, by what they tell about themselves. A folder whose telling
/// makes no sense is left out, and left alone.
pub(super) fn manifests(root: &Path) -> Vec<(String, Manifest)> {
    let Ok(folders) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    folders
        .flatten()
        .filter_map(|entry| {
            let folder = entry.file_name().into_string().ok()?;
            let text = std::fs::read(entry.path().join(MANIFEST)).ok()?;
            let manifest: Manifest = serde_json::from_slice(&text).ok()?;
            let files = manifest.title.files().all(is_inside);
            let sound = manifest.version == 1
                && is_plain_name(&manifest.id)
                && is_plain_name(&manifest.file)
                && files;
            sound.then_some((folder, manifest))
        })
        .collect()
}

/// Make `path` a folder only its owner can open, where the system has such a thing.
pub(super) fn make_private(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        // An SD card has no owners.
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Whether files can be made in `root`. A card can be there and still be locked.
pub(super) fn try_writing(root: &Path) -> io::Result<()> {
    let trial = root.join(".trial");
    std::fs::File::create(&trial)?;
    std::fs::remove_file(trial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_ones_every_system_takes() {
        for (text, name) in [
            ("Arrival", "Arrival"),
            ("Face/Off: \"The\" <Cut>?", "Face Off The Cut"),
            ("..\\..\\Windows", "Windows"),
            ("../../etc/passwd", "etc passwd"),
            ("Wait...", "Wait"),
            (" .hidden", "hidden"),
            ("con", "_con"),
            ("NUL.txt", "_NUL.txt"),
            ("com1", "_com1"),
            ("Comb", "Comb"),
            ("a\0b\nc", "a b c"),
            ("???", "Title"),
            ("", "Title"),
            ("映画", "映画"),
        ] {
            assert_eq!(clean(text), name, "{text:?}");
            assert!(is_plain_name(&clean(text)), "{text:?}");
        }
        let long = clean(&"映".repeat(300));
        assert!(long.len() <= NAME_BYTES && long.starts_with('映'));
    }

    #[test]
    fn only_names_that_stay_inside_are_plain() {
        for name in ["", ".", "..", "a/b", "a\\b", "/a", "C:", "C:a", "../a"] {
            assert!(!is_plain_name(name), "{name:?}");
        }
        assert!(is_inside("art/poster.jpg") && is_inside("film.mkv"));
        for name in ["../poster.jpg", "art/../x", "/art/x", "art/a/b", "art/"] {
            assert!(!is_inside(name), "{name:?}");
        }
    }
}
