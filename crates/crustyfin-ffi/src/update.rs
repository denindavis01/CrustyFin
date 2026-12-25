//! New versions of the app itself, from the project's releases on GitHub. The APK is downloaded and
//! checked here. Then Android asks before it installs it, and refuses one that isn't signed with
//! the installed app's key.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, bail};
use crustyfin_core::cache::CacheManager;
use crustyfin_core::host_policy::HostPolicy;
use crustyfin_core::http::build_reqwest_client_with_policy;
use crustyfin_core::i18n::{tr, trf};
use crustyfin_core::releases::{
    GhReleaseResponse, headlines, is_newer_semver, is_trusted_release_url, parse_expected_sha256,
    parse_semver, select_checksum_asset,
};
use sha2::{Digest, Sha256};
use url::Url;

use crate::{CrustyCore, Result, blocking, run};

const LATEST: &str = "https://api.github.com/repos/denindavis01/CrustyFin/releases/latest";

/// "off" when the app shouldn't look for new versions by itself.
const SETTING: &str = "update_check";
/// When it last did, in seconds since 1970.
const CHECKED: &str = "update_checked_at";
/// The new version it found.
const FOUND: &str = "update_found";
/// The version it told about by itself, and when.
const TOLD: &str = "update_told";

const DAY: u64 = 24 * 60 * 60;
/// When it tells about the same version again.
const AGAIN: u64 = 7 * DAY;
/// How long GitHub may stay silent.
const PATIENCE: Duration = Duration::from_secs(30);
/// An APK is 11 to 33 MB.
const MAX_APK: u64 = 200 * 1024 * 1024;
/// What GitHub says about a release, and the list of checksums.
const MAX_TEXT: u64 = 2 * 1024 * 1024;

/// Changes of one kind.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct Changes {
    /// The changelog's heading, as "Added".
    pub heading: String,
    pub headlines: Vec<String>,
}

/// A version newer than this one.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct AppUpdate {
    /// As "0.9.9".
    pub version: String,
    /// The APK's name, address and size in bytes.
    pub file: String,
    pub url: String,
    pub size: u64,
    /// The address of the release's checksums.
    pub checksums: String,
    /// What it brings, in brief. In English, as the changelog is.
    pub changes: Vec<Changes>,
}

/// Hears how far a download is. Called from the core's threads.
#[uniffi::export(with_foreign)]
pub trait DownloadProgress: Send + Sync {
    fn on_progress(&self, percent: u32);
}

/// Where new versions come from.
#[derive(Debug, Clone)]
pub(crate) struct Releases {
    installed: String,
    /// The kind of APK that is installed, as "arm64-v8a".
    apk: String,
    folder: PathBuf,
    latest: String,
    /// Test builds get theirs from a test server.
    test: Option<Arc<HostPolicy>>,
}

impl Releases {
    pub(crate) fn new(
        installed: &str,
        apk: String,
        folder: PathBuf,
        test: Option<(String, Arc<HostPolicy>)>,
    ) -> Self {
        let (latest, test) = match test {
            Some((at, hosts)) => (at, Some(hosts)),
            None => (LATEST.into(), None),
        };
        Self {
            installed: installed.into(),
            apk,
            folder,
            latest,
            test,
        }
    }

    fn trusts(&self, url: &Url) -> bool {
        match &self.test {
            Some(hosts) => hosts.allows(url),
            None => {
                is_trusted_release_url(url) || url.as_str().starts_with("https://api.github.com/")
            }
        }
    }

    /// Asks for `address`. `None`: there is nothing.
    async fn get(&self, address: &str) -> anyhow::Result<Option<reqwest::Response>> {
        let url = Url::parse(address).ok().filter(|url| self.trusts(url));
        let url = url.with_context(|| format!("{address} is not a place for new versions"))?;
        let hops = self.clone();
        let client = build_reqwest_client_with_policy(
            None,
            reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() < 10 && hops.trusts(attempt.url()) {
                    attempt.follow()
                } else {
                    attempt.error("a new version came from somewhere else")
                }
            }),
        );
        let response = in_time(client.get(url).send()).await?;
        let status = response.status().as_u16();
        let used_up = response
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|left| left == "0");
        match status {
            200..300 => Ok(Some(response)),
            404 => Ok(None),
            429 => bail!(tr("GitHub is busy. Try again later.")),
            403 if used_up => bail!(tr("GitHub is busy. Try again later.")),
            _ => bail!(trf("GitHub answered with an error ({})", &[&status])),
        }
    }

    async fn text(&self, address: &str) -> anyhow::Result<Option<Vec<u8>>> {
        let Some(mut response) = self.get(address).await? else {
            return Ok(None);
        };
        let mut text = Vec::new();
        while let Some(part) = in_time(response.chunk()).await? {
            text.extend_from_slice(&part);
            anyhow::ensure!(text.len() as u64 <= MAX_TEXT, "{address} is too long");
        }
        Ok(Some(text))
    }

    /// Asks for the newest version.
    async fn find(&self) -> anyhow::Result<Option<AppUpdate>> {
        let Some(text) = self.text(&self.latest).await? else {
            return Ok(None);
        };
        let release = serde_json::from_slice(&text).context("GitHub's answer is not a release")?;
        Ok(self.update_in(&release))
    }

    /// What `release` has for this app. One without an APK, as before 0.9.8, has nothing.
    fn update_in(&self, release: &GhReleaseResponse) -> Option<AppUpdate> {
        if !is_newer_semver(&release.tag_name, &self.installed) {
            return None;
        }
        let (major, minor, patch) = parse_semver(&release.tag_name)?;
        let version = format!("{major}.{minor}.{patch}");
        // The one for every processor fits too, if this kind is no longer made.
        let apk = [self.apk.as_str(), "universal"].iter().find_map(|kind| {
            let name = format!("CrustyFin-{version}-android-{kind}.apk");
            release.assets.iter().find(|asset| asset.name == name)
        })?;
        let checksums = select_checksum_asset(&release.assets, Some(&apk.name))?;
        Some(AppUpdate {
            version,
            file: apk.name.clone(),
            url: apk.browser_download_url.clone(),
            size: apk.size.unwrap_or(0),
            checksums: checksums.browser_download_url.clone(),
            changes: headlines(release.body.as_deref().unwrap_or_default(), true)
                .into_iter()
                .map(|(heading, headlines)| Changes { heading, headlines })
                .collect(),
        })
    }

    /// Downloads the APK of `update` and returns its path. One that is there already isn't
    /// downloaded again.
    async fn download(
        &self,
        update: &AppUpdate,
        progress: &dyn DownloadProgress,
    ) -> anyhow::Result<PathBuf> {
        let checksums = self.text(&update.checksums).await?;
        let expected = checksums
            .and_then(|text| parse_expected_sha256(&String::from_utf8_lossy(&text), &update.file))
            .context(tr("This version can't be checked, so it isn't installed"))?;
        let apk = self.folder.join("CrustyFin.apk");
        if std::fs::read(&apk).is_ok_and(|bytes| hex(&Sha256::digest(bytes)) == expected) {
            return Ok(apk);
        }

        let unsaved = || tr("The new version couldn't be saved. There may not be enough space.");
        let _ = std::fs::remove_dir_all(&self.folder);
        std::fs::create_dir_all(&self.folder).context(unsaved())?;
        let part = self.folder.join("CrustyFin.part");
        let mut file = std::fs::File::create(&part).context(unsaved())?;
        let gone = || tr("This version is no longer there");
        let mut response = self.get(&update.url).await?.with_context(gone)?;
        let size = Some(update.size).filter(|size| (1..=MAX_APK).contains(size));
        let mut hash = Sha256::new();
        let (mut got, mut said) = (0, 0);
        while let Some(bytes) = in_time(response.chunk()).await? {
            got += bytes.len() as u64;
            if got > size.unwrap_or(MAX_APK) {
                break;
            }
            hash.update(&bytes);
            file.write_all(&bytes).context(unsaved())?;
            let percent = size.map_or(0, |size| (got * 100 / size) as u32);
            if percent != said {
                said = percent;
                progress.on_progress(percent);
            }
        }
        file.sync_all().context(unsaved())?;
        drop(file);
        if hex(&hash.finalize()) != expected {
            log::error!("{} is not what its checksum says", update.file);
            let _ = std::fs::remove_file(&part);
            bail!(tr("The download was damaged. Try again."));
        }
        std::fs::rename(&part, &apk).context(unsaved())?;
        Ok(apk)
    }
}

/// Waits for GitHub, but not forever.
async fn in_time<T>(work: impl Future<Output = reqwest::Result<T>>) -> anyhow::Result<T> {
    let why = match tokio::time::timeout(PATIENCE, work).await {
        Ok(Ok(done)) => return Ok(done),
        Ok(Err(err)) => format!("{err:?}"),
        Err(_) => "no answer".into(),
    };
    log::warn!("GitHub: {why}");
    bail!(tr("GitHub can't be reached. Check your connection."))
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether the app may look for a new version by itself at `now`: once a day, if it is allowed to.
fn is_due(cache: &CacheManager, now: u64) -> bool {
    let setting = |key| cache.get_setting(key).ok().flatten();
    if setting(SETTING).as_deref() == Some("off") {
        return false;
    }
    let checked = setting(CHECKED).and_then(|at| at.parse::<u64>().ok());
    // A clock that was wrong then doesn't stop it for longer.
    checked.is_none_or(|at| now < at || now - at >= DAY)
}

/// The new version that was found last, until it is installed.
fn known(cache: &CacheManager, installed: &str) -> Option<AppUpdate> {
    let found = cache.get_setting(FOUND).ok().flatten()?;
    let update: AppUpdate = serde_json::from_str(&found).ok()?;
    is_newer_semver(&update.version, installed).then_some(update)
}

fn remember(cache: &CacheManager, found: Option<&AppUpdate>, now: u64) -> anyhow::Result<()> {
    let found = found.map(serde_json::to_string).transpose()?;
    cache.set_setting(FOUND, &found.unwrap_or_default())?;
    cache.set_setting(CHECKED, &now.to_string())
}

/// Whether to tell about `version` without being asked: once, and again after a week.
fn tell(cache: &CacheManager, version: &str, now: u64) -> anyhow::Result<bool> {
    let told = cache.get_setting(TOLD)?.unwrap_or_default();
    let before = told.split_once(' ').filter(|(told, _)| *told == version);
    let at = before.and_then(|(_, at)| at.parse::<u64>().ok());
    let tell = at.is_none_or(|at| now < at || now - at >= AGAIN);
    if tell {
        cache.set_setting(TOLD, &format!("{version} {now}"))?;
    }
    Ok(tell)
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

/// New versions.
#[uniffi::export]
impl CrustyCore {
    /// Whether the app looks for new versions by itself.
    pub async fn looks_for_updates(&self) -> Result<bool> {
        let cache = self.store.cache().clone();
        blocking(move || Ok(cache.get_setting(SETTING)?.as_deref() != Some("off"))).await
    }

    pub async fn set_looks_for_updates(&self, on: bool) -> Result<()> {
        let cache = self.store.cache().clone();
        blocking(move || cache.set_setting(SETTING, if on { "on" } else { "off" })).await
    }

    /// The new version that was found last, without asking again. Once it is installed its
    /// download is deleted.
    pub async fn known_update(&self) -> Result<Option<AppUpdate>> {
        let (cache, releases) = (self.store.cache().clone(), self.releases.clone());
        blocking(move || {
            let update = known(&cache, &releases.installed);
            if update.is_none() {
                let _ = std::fs::remove_dir_all(&releases.folder);
            }
            Ok(update)
        })
        .await
    }

    /// Ask GitHub for a newer version. With `by_itself` it does so once a day, unless that is
    /// turned off, and returns only what the person using the app should be told now.
    pub async fn check_for_update(&self, by_itself: bool) -> Result<Option<AppUpdate>> {
        let (cache, releases) = (self.store.cache().clone(), self.releases.clone());
        run(async move {
            if by_itself && !is_due(&cache, now()) {
                return Ok(None);
            }
            let found = releases.find().await?;
            remember(&cache, found.as_ref(), now())?;
            Ok(match found {
                Some(update) if by_itself && !tell(&cache, &update.version, now())? => None,
                found => found,
            })
        })
        .await
    }

    /// Download `update` and check it. Returns the APK's path.
    pub async fn download_update(
        &self,
        update: AppUpdate,
        progress: Arc<dyn DownloadProgress>,
    ) -> Result<String> {
        let releases = self.releases.clone();
        run(async move {
            let apk = releases.download(&update, &*progress).await?;
            Ok(apk.to_string_lossy().into_owned())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::Mutex;

    use super::*;

    const NAMES: [&str; 4] = [
        "CrustyFin-0.9.9-android-arm64-v8a.apk",
        "CrustyFin-0.9.9-android-universal.apk",
        "CrustyFin.exe",
        "SHA256SUMS.txt",
    ];

    fn release(tag: &str, names: &[&str]) -> GhReleaseResponse {
        let asset = |name: &&str| {
            let url =
                format!("https://github.com/denindavis01/CrustyFin/releases/download/{tag}/{name}");
            serde_json::json!({ "name": name, "browser_download_url": url, "size": 5 })
        };
        serde_json::from_value(serde_json::json!({
            "tag_name": tag,
            "html_url": "https://github.com/denindavis01/CrustyFin/releases",
            "published_at": null,
            "body": "### What's New in it\n\n#### Added\n- **One thing**: and more.\n",
            "assets": names.iter().map(asset).collect::<Vec<_>>(),
        }))
        .unwrap()
    }

    fn app(kind: &str) -> Releases {
        Releases::new("0.9.8", kind.into(), PathBuf::new(), None)
    }

    fn cache() -> CacheManager {
        let secrets = Arc::new(crustyfin_core::secrets::PlainStore);
        CacheManager::new_in_memory_with_secrets(std::env::temp_dir(), secrets).unwrap()
    }

    #[test]
    fn an_update_is_the_apk_of_the_installed_kind() {
        let file = |kind, tag, names| app(kind).update_in(&release(tag, names)).map(|u| u.file);
        assert_eq!(
            file("arm64-v8a", "v0.9.9", &NAMES).as_deref(),
            Some(NAMES[0])
        );
        assert_eq!(
            file("armeabi-v7a", "v0.9.9", &NAMES).as_deref(),
            Some(NAMES[1])
        );
        assert_eq!(file("arm64-v8a", "v0.9.8", &NAMES), None);
        assert_eq!(file("arm64-v8a", "nightly", &NAMES), None);
        // Without an APK, or without checksums.
        assert_eq!(file("arm64-v8a", "v0.9.9", &NAMES[2..]), None);
        assert_eq!(file("arm64-v8a", "v0.9.9", &NAMES[..3]), None);
    }

    #[test]
    fn it_looks_once_a_day_unless_turned_off() {
        let cache = cache();
        assert!(is_due(&cache, 1_000_000));
        remember(&cache, None, 1_000_000).unwrap();
        assert!(!is_due(&cache, 1_000_000 + DAY - 1));
        assert!(is_due(&cache, 1_000_000 + DAY));
        assert!(is_due(&cache, 999_999));
        cache.set_setting(SETTING, "off").unwrap();
        assert!(!is_due(&cache, 1_000_000 + DAY));
    }

    #[test]
    fn a_found_version_is_known_until_it_is_installed() {
        let cache = cache();
        let update = app("arm64-v8a").update_in(&release("v0.9.9", &NAMES));
        remember(&cache, update.as_ref(), 1).unwrap();
        assert!(update.is_some());
        assert_eq!(known(&cache, "0.9.8"), update);
        assert_eq!(known(&cache, "0.9.9"), None);
        remember(&cache, None, 2).unwrap();
        assert_eq!(known(&cache, "0.9.8"), None);
        let changes = update.map(|u| u.changes).unwrap_or_default();
        assert_eq!(changes[0].heading, "Added");
        assert_eq!(changes[0].headlines, ["One thing"]);
    }

    #[test]
    fn it_tells_about_a_version_once_a_week() {
        let cache = cache();
        let tell = |version, now| tell(&cache, version, now).unwrap();
        assert!(tell("0.9.9", 1_000_000));
        assert!(!tell("0.9.9", 1_000_000 + DAY));
        assert!(tell("0.9.10", 1_000_000 + 2 * DAY));
        assert!(!tell("0.9.10", 1_000_000 + 2 * DAY));
        assert!(tell("0.9.10", 1_000_000 + 9 * DAY));
    }

    #[test]
    fn a_released_app_only_asks_github() {
        let trusts = |url: &str| app("universal").trusts(&Url::parse(url).unwrap());
        assert!(trusts(LATEST));
        assert!(trusts(
            "https://github.com/denindavis01/CrustyFin/releases/download/v1/x.apk"
        ));
        assert!(!trusts("http://api.github.com/repos"));
        assert!(!trusts("https://api.github.com.example.org/repos"));
        assert!(!trusts("http://10.0.2.2:8099/releases/latest"));
    }

    #[derive(Default)]
    struct Heard(Mutex<Vec<u32>>);

    impl DownloadProgress for Heard {
        fn on_progress(&self, percent: u32) {
            self.0.lock().unwrap().push(percent);
        }
    }

    /// Answers `/sums` and `/apk` with these, and counts how often the APK is asked for.
    fn server(sums: String, apk: &'static [u8]) -> (String, Arc<Mutex<u32>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(0));
        let count = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                lines
                    .map_while(|l| l.ok())
                    .take_while(|l| !l.is_empty())
                    .for_each(drop);
                let (status, body) = if first.contains("/sums") {
                    ("200 OK", sums.as_bytes())
                } else if first.contains("/apk") {
                    *count.lock().unwrap() += 1;
                    ("200 OK", apk)
                } else {
                    ("404 Not Found", &b""[..])
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
            }
        });
        (at, asked)
    }

    fn download(
        at: &str,
        size: u64,
        folder: &std::path::Path,
    ) -> (anyhow::Result<PathBuf>, Vec<u32>) {
        let hosts = Arc::new(HostPolicy::only(vec![Url::parse(at).unwrap()]));
        let releases = Releases::new(
            "0.9.8",
            "universal".into(),
            folder.into(),
            Some((at.into(), hosts)),
        );
        let update = AppUpdate {
            version: "0.9.9".into(),
            file: "new.apk".into(),
            url: format!("{at}/apk"),
            size,
            checksums: format!("{at}/sums"),
            changes: Vec::new(),
        };
        let heard = Heard::default();
        let done = crustyfin_core::tokio_rt::runtime().block_on(releases.download(&update, &heard));
        (done, heard.0.into_inner().unwrap())
    }

    #[test]
    fn a_download_is_kept_only_when_it_matches_its_checksum() {
        let folder = std::env::temp_dir().join(format!("crustyfin-update-{}", std::process::id()));
        let good = format!("{}  new.apk\n", hex(&Sha256::digest(b"hello")));
        let files = || std::fs::read_dir(&folder).unwrap().count();

        let (at, asked) = server(good.clone(), b"hello");
        let (done, heard) = download(&at, 5, &folder);
        assert_eq!(std::fs::read(done.unwrap()).unwrap(), b"hello");
        assert_eq!(heard, [100]);
        // It is there already.
        assert!(download(&at, 5, &folder).0.is_ok());
        assert_eq!((*asked.lock().unwrap(), files()), (1, 1));

        // Another file than the one that was published.
        let (at, _) = server(
            format!("{}  new.apk\n", hex(&Sha256::digest(b"other"))),
            b"hello",
        );
        assert!(download(&at, 5, &folder).0.is_err());
        assert_eq!(files(), 0);
        // Longer than GitHub said, or not in the list.
        let (at, _) = server(good.clone(), b"hello");
        assert!(download(&at, 4, &folder).0.is_err());
        let (at, _) = server(good.replace("new", "old"), b"hello");
        assert!(download(&at, 5, &folder).0.is_err());
        assert_eq!(files(), 0);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
