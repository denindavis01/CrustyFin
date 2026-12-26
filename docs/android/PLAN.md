# CrustyFin for Android: plan

Status: revision 6, **approved by the council** on 2026-12-22 (Claude Fable 9.3, GPT Astra 9.2, Gemini Helium 9.0 on revision 5). Phases 0, 1 and 2 passed the same day. Phase 3 passed on emulators then, and on the user's phone on 2026-12-23, when the tests also passed on GitHub on all three systems (`gates/`). Phase 4 is prepared and waits for the signing key and the user's go-ahead. §18–22 list what each phase changed, and §23 the merge with desktop 0.9.7. §17 lists the changes since round 5; §13–16 cover earlier rounds.

## 1. Goal and scope

Ship CrustyFin on Android phones, tablets and Android TV (Google TV, and Android-based Fire OS 6 and later). It's one app built from this repository, and it shares a Rust core with the desktop app.

**User decisions (2026-12-21):**
- The user has one Android phone and no TV. TV is tested on emulators only, so TV-hardware features are out of v1.
- Versions and releases are shared with desktop.
- The applicationId is `io.github.denindavis01.crustyfin`. It can change until the first public release.
- Play may come later, so the app stays Play-compatible:
  - targetSdk 36;
  - 64-bit `.so` files aligned to 16 KB;
  - no `REQUEST_INSTALL_PACKAGES` (given up for the app's own updater, see §29);
  - a user-owned signing key;
  - developer-verification registration at release time.

**v1 includes:**
- Sign-in by password or Quick Connect.
- Profiles and servers.
- Unified Library.
- Home, details, library grids and search.
- Settings.
- Video playback:
  - negotiated delivery;
  - resume;
  - audio and subtitle choice;
  - Skip Intro, Credits and Recap, with auto-skip;
  - Up Next;
  - trickplay;
  - correct reporting.
- A TV UI and a phone UI.

**v1.1, in order:**
1. Background music.
2. Live TV. It switches `live_stream_from_playback_info` (`normalizer.rs:542`, which joins `TranscodingUrl` with `format!`) to `resolve_server_url`.
3. Phone picture-in-picture.
4. ~~In-app updater.~~ Built after all, see §29.
5. External players.
6. Frame-rate matching and passthrough.
7. ~~An LGPL FFmpeg audio decoder.~~ Built after all, see §25.
8. libass.

**Out of scope:** a GPUI port, admin and editing features, downloads, casting, the custom theme editor, and libmpv on Android.

## 2. Verified codebase facts

The repo has 73k lines of Rust and 232 test declarations (216 `#[test]`, 16 `#[tokio::test]`) across platforms (some OS-specific, one ignored network test at `app_updater.rs:838`). The root package is **binary-only**: there's no `lib.rs` and no `tests/` directory. Release CI runs only the root package's tests, plus a filtered libmpv test step.

| Area | Fact |
|---|---|
| **Portable backend** | `jellyfin`, `models`, `cache`, `federation`, `normalizer`, `metadata`, `audio_ranker` (about 14k lines). They use `crate::backend::…` and `super::…` paths |
| **Hidden ties** | `crate::tokio_rt` (`jellyfin.rs:322/515/559`). `crate::http::{build_api_client, note_server_reachable, note_network_trouble}`, sharing statics with the image-failure tracker (`http.rs:101`). There are 75 uses of `crate::tokio_rt` and `crate::http` across 17 files |
| **TLS** | reqwest has default features, and the lockfile shows `reqwest → native-tls → openssl-sys` |
| **Version** | `env!("CARGO_PKG_VERSION")` at `jellyfin.rs:706` (Authorization) and `http.rs:80` (API User-Agent). `http.rs:169` (image client) stays desktop. Jellyfin rewrites a token's device row when Device or Version changes |
| **Hardware decode** | `HwdecCapabilities::detect()` is inherent (probe at `models.rs:1481–1599`). It's used by: `models.rs:1618` (`Default`); `cache.rs:1315` (inside `get_mpv_settings`, whose only caller is `app_state.rs:476`); and directly by `inbuilt_player.rs:1207`, `mpv_runner.rs:2239`, `settings_modal.rs:4822`. `hwdec` has no serde default; desktop always writes every field |
| **Secrets** | DPAPI at `cache.rs:21–116`. `get_saved_profiles`, `get_setting` and `set_setting` decrypt or encrypt **inside** `db_lock()`; `save_profile` (`:392`) encrypts before locking. The Windows test at `cache.rs:1838–1866` reads the raw row through the private `db_lock()`. On non-Windows, `dpapi:v1:` decodes to empty. The database file is `<dir>/crustyfin_cache.db` (`:249`) |
| **Cache dir and device id** | `default_cache_dir()` (`cache.rs:181`) uses only `std` and `cfg`, and has 6 callers. Desktop opens `CacheManager` with an in-memory fallback (`app_state.rs:448–462`). Then `get_or_create_device_id()` runs, then `set_client_device_id()`, then `JellyfinService::new()` |
| **Errors** | `send_tracked` flags transport errors only (`jellyfin.rs:572`). Non-success statuses become plain-text `anyhow` messages in every status branch of `jellyfin.rs`: 2 in `send_json` (`:682/684`), 34 other one-line `bail!`/`anyhow!` calls that print `HTTP {status}`, 4 multi-line `anyhow!` calls (`:3196`, `:3261`, `:3336`, `:3384`), and 5 status-specific messages with no `HTTP` text: the credential checks on sign-in and Quick Connect (`:924`, `:960`, `:981`, `:1008`) and the resume-point 404 (`:1321`). Some callers show the whole chain with `{err:#}` (for example the season-episodes toast at `app_state.rs:2611`). `load_member_snapshot` validates the session once (`ui/app_state/federation.rs:502`), then defaults failed lists to empty. **Pool helpers also drop per-member errors:** `fan_out` treats failures as empty (`:375`), `fetch_details_bundle` and `fetch_merged_episodes` keep only the first error (`:123`, `:245`), `tagged_seasons` defaults to empty (`:175`), `send_changes` reduces each result to `bool` (`:386`), and `send_positions` flattens errors to `String` (`home_rows.rs:394`). The health monitor pings public info, which succeeds even with an expired token |
| **Reporting** | Hard-coded `"DirectPlay"` (`jellyfin.rs:1808/1836`); its own `PlaySessionId` (`:238`); metadata copied to the worker once (`:336`). **Progress and Stop both synthesize Start** if none was sent (`:367–415`), and the test at `:3923` relies on this. `Failed` is always false (`:1862`). Progress carries `event_name` |
| **Catalog helpers** | Address-keyed per-thread memo caches (`app_state.rs:4419–4490`) around pure `*_uncached` functions. `build_hero_spotlight`, `reorder_home_sections` and `classify_library` are already pure. `shuffle_slice_deterministic` (`:4399`) belongs with the hero |
| **Federation (UI side)** | All in `src/ui/app_state/federation.rs` unless noted. GPUI-free but private or crate-internal: `PoolView` (`playback_target`, `pub(super) write_targets` at `:319`, `#[cfg(test)] mirror_targets` at `:344`), private `linked_profile` (`:414`), `MemberSnapshot` (`:428–445`; no `PartialEq`; its `ping: Result<(PublicServerInfo, u64), String>` feeds the member's `ping_ms` at `:928`), `MemberTarget`, `load_member_snapshot`, `fan_out`, `send_changes`, `combine`. Also `send_positions` and `PositionWrite` (`ui/app_state/home_rows.rs:394/76`) with `TICKS_PER_SECOND` (`:19`), and `UserChange` (`app_state.rs:286`). Mock-server tests at `:1380–1997` call `load_member_snapshot` directly |
| **Federation health** | 2 s monitor loop (`app_state.rs:652`) calls `tick_connectivity_monitor` (`:740`). Offline members are probed every 10 s; online members only when a request has just failed (`trouble`), at most every 5 s; in-flight guard; skipped while a load runs (`ui/app_state/federation.rs:1096–1158`, `app_state.rs:740–744`). Offline: last snapshot kept, toast. 401 at load: a secondary's snapshot is removed with a sign-in toast (`:961–987`); the primary's clears the whole session (`:911–920`) |
| **Merge** | `rebuild_merged_content` (`ui/app_state/federation.rs:1001+`) uses pool order (primary first), the snapshot map, `Vec<HiddenNextUp>` (`app_state.rs:440`) and `launch_seed`. It has a single-server branch and is a method on the app state (`&mut self`, no GPUI context) |
| **Snapshot loading** | One `tokio::join!` of eight requests (including both full catalogs), then one YouTube request. YouTube ids filter `movies`, `recent` and `recent_movies` |
| **Identity** | `FederatedItemRef`, `SourceKey`. Only the source account may write a copy. Stale selections are rejected after an account switch. Primary snapshot items are tagged (`backend/federation.rs:29`); untagged items are legacy. `PoolView` excludes offline members (`ui/app_state/federation.rs:728`) |
| **Search** | `compute_results` searches six sources (movies, shows, YouTube, `library_items`, `music_albums`, `music_songs`), dedupes by origin, matches album artists, and caps at 18. It needs a GPUI context |
| **URLs and tokens** | `is_token_query_key` (case-insensitive) and `strip_url_api_key`. The latter **returns relative URLs unchanged**, because `Url::parse` fails on them. Jellyfin 12.4 returns relative `TranscodingUrl` and subtitle URLs that contain `ApiKey` |
| **Theme** | Presets live in `models.rs:2377–2470`. Derived colours come from desktop `theme.rs::resolve_preset_colors` |
| **Release** | Triggers on push to `main`, `v*` tags, and `workflow_dispatch`. `publish-release` checks the tag ref only. `SHA256SUMS.txt`. `release_notes.py` reads root `[package].version` |
| **Other** | No test servers in the repo; no LAN discovery |

## 3. Architecture

```
CrustyFin/                      root = desktop package (binary); root [package].version = the only version source
├── Cargo.toml                  + [workspace] members = ["crates/*"], [workspace.dependencies], [profile.android-release]
├── src/                        desktop: GPUI, mpv, updater, wake lock, platform::{secrets (DPAPI), hwdec, mpv_settings},
│                               image adapter, memo wrappers, nav history, music queue helpers
├── crates/crustyfin-core/      lib, no GPUI, no `windows`. Modules: tokio_rt, http, jellyfin, models, cache, federation,
│                               normalizer, metadata, audio_ranker, library (new: pieces from ui/app_state*),
│                               store (new: LibraryStore, platform-neutral, tested by cargo test on Windows)
├── crates/crustyfin-ffi/       UniFFI cdylib: thin wrappers over crustyfin_core::store + JNI verifier init (jni under cfg(target_os="android"))
├── android/                    Gradle: app, core-bindings, shared, ui-tv, ui-phone
└── tools/test-servers/         fake Jellyfin, segment proxy, sandbox scripts, media generator, fixture capture + sanitizer,
                                TCP connection counter
```

**Module paths.** Inside moved files, `crate::backend::X` and `super::X` become `crate::X`, a mechanical rewrite.

**Desktop re-exports:**
- `src/backend/mod.rs` re-exports `crustyfin_core::{jellyfin, models, cache, federation, normalizer, metadata, audio_ranker}` and keeps the desktop-only modules.
- `src/main.rs` re-exports `crustyfin_core::tokio_rt`.
- `src/http.rs` re-exports the core's `http` items and keeps the GPUI image adapter.

Together these keep the 75 call sites compiling. `default_cache_dir()` stays in the core, because it uses only `std` and `cfg`, so its 6 callers keep working through the re-export. Android never calls it.

**Shared dependencies.** `rusqlite`, `reqwest`, `tokio`, `serde` and the other shared crates are `[workspace.dependencies]`, at the same versions and features. The root keeps `rusqlite` for the DPAPI unit test.

### 3.1 Phase 1 extraction (desktop behaviour unchanged)

Phase 1 has two stages:
- **Stage A, in the desktop crate:** turn the few GPUI-bound bodies into pure functions with thin callers, and record goldens from them.
- **Stage B:** `git mv` into the core. The goldens must still match.

Stage A is small. Most targets are already pure; only `rebuild_merged_content`, `compute_results` and the track-selection part of `build_inbuilt_playback_request_with_mode` need it.

1. **Move.**
   - Move the portable backend modules plus `tokio_rt`.
   - From `http.rs`, move the API client builders, resolver and flags, and the image-failure statics.
   - Move into `library`:
     - `PoolView`, with a public constructor, `pub fn write_targets` and `pub fn playback_target`; `mirror_targets` stays `#[cfg(test)]` and moves with its tests;
     - `linked_profile` and `MemberSnapshot`;
     - `MemberTarget`, `fan_out`, `send_changes` and `combine`;
     - `send_positions`, plus `PositionWrite` with public fields and `TICKS_PER_SECOND`;
     - `UserChange` and the limits;
     - `load_member_snapshot`, **unchanged**; desktop keeps calling it;
     - the federation mock-server tests.

   Every item that crosses the boundary becomes `pub`: the `pub(crate)` and `pub(super)` items, `format_date_ymd`, `track_matches_album`, `track_matches_artist` and `sort_music_tracks`, and from `http.rs` the private `is_transient_status` and `record_transient_image_failure` (`:105/109`), which the desktop image adapter (`:233–239`) keeps calling. Inherent `impl` blocks move with their types (for example `impl CatalogSortBy`, `app_state.rs:108`).
2. **Hardware decode.**
   - `HwdecCapabilities`, `default_hwdec`, `resolve_hwdec` and the matrix tests go to the core.
   - The probe becomes desktop `platform::hwdec::detect()`.
   - In the core, `MpvEngineSettings::default()` sets `hwdec: ""` (unset), and `get_mpv_settings` stops calling `detect`.
   - Desktop `platform::mpv_settings(&cache)` maps `""` to `detect().default_hwdec()` and anything else to `detect().resolve_hwdec(..)`. It replaces the one `get_mpv_settings` call (`app_state.rs:476`).
   - `inbuilt_player.rs:1207`, `mpv_runner.rs:2239` and `settings_modal.rs:4822` call `platform::hwdec::detect()`.
   - No serde changes.
   - Test: an empty database yields the probed default.
3. **Secrets, one store per cache.**
   - `CacheManager::new(dir)` uses a passthrough store, which decodes unknown scheme prefixes to empty. `CacheManager::with_secrets(dir, Arc<dyn SecretStore>)` lets the caller pick.
   - `get_saved_profiles`, `get_setting` and `set_setting` read raw values and decrypt **after releasing the lock**; they encrypt **before taking it**. `save_profile` uses the store.
   - Desktop uses `with_secrets(dir, DpapiStore)` on Windows and passthrough elsewhere. The in-memory fallback (`cache.rs:261`, used at `app_state.rs:457`) gets the same choice through `new_in_memory_with_secrets(dir, store)`, so a Windows fallback still stores `dpapi:v1:` values exactly as today.
   - The portable dual-endpoint assertions of the `cache.rs:1838–1866` test stay in the core.
   - The Windows raw-row assertion becomes a **`#[cfg(all(test, target_os = "windows"))]` unit test in desktop `src/platform/secrets.rs`**. It opens `CacheManager::with_secrets(tempdir, DpapiStore)` and saves a profile. It reads `auth_token` through its own `rusqlite::Connection` on `<dir>/crustyfin_cache.db` and asserts the `dpapi:v1:` prefix and no plaintext. It also round-trips a legacy row encrypted at runtime by the original DPAPI code, and a plaintext legacy row.
4. **Init and identity.**
   - `crustyfin_core::init(CorePlatform { identity: ClientIdentity { client, device_name, device_id_prefix, host_label, version }, sqlite_mmap_bytes, host_policy: Option<Arc<HostPolicy>> })` runs once. The data folder isn't in it: `CacheManager` takes its folder directly.
   - Then the host opens `CacheManager`, calls `get_or_create_device_id()`, calls `set_client_device_id()`, and only then builds `JellyfinService`.
   - **Pre-init defaults** (tests): desktop-equivalent identity with version `"0.0.0-uninit"`, `sqlite_mmap_bytes = 256 MiB`, `host_policy = None`.
   - Desktop calls `init` in `main` before creating state. Android passes `BuildConfig.VERSION_NAME`, which Gradle reads from the root `Cargo.toml`.
   - The core never reads `CARGO_PKG_VERSION`.
   - Test: the desktop Authorization header and User-Agent carry the root version and the pre-move Device and DeviceId.
5. **Structured HTTP status (no visible change).**
   - **Coverage:** every non-success status branch in `jellyfin.rs` except the four credential checks below (41 today: the 40 with `HTTP` text, including the unauthenticated non-401 branches at `:738`, `:884`, `:927`, `:985` and `:1011`, plus the resume-point 404 at `:1321`) returns `Err(HttpStatusError { status, message }.into())` through one helper, `status_error(status, message)`.
   - `HttpStatusError` is the **root** error, with no context layer and no source. Its `Display` is exactly today's message, so `{}`, `{:#}`, `{:?}` (without backtrace), the chain length and `user_facing_error` are all unchanged, including the `{err:#}` toast at `app_state.rs:2611`. Goldens compare all four renderings before and after for a 401, a 404 and a 500 from `send_json`, one direct `bail!` site and one multi-line site.
   - `crustyfin_core::is_unauthorized(&anyhow::Error)` downcasts the root.
   - **Not** typed: the four credential checks on sign-in and Quick Connect (`:924`, `:960`, `:981`, `:1008`). A 401 there means a wrong password or a refused code, not an expired session, so `is_unauthorized` stays false and Android never raises `SessionExpired` from a sign-in screen.
   - Desktop behaviour is unchanged. Android uses it in §3.2.
   - Check (Phase 1 gate evidence): `rg -n 'HTTP \{' crates/crustyfin-core/src/jellyfin.rs` lists only `status_error` call sites plus `describe_net_error` (`:595`, which formats a `reqwest` error, not a status branch); the multi-line sites are confirmed by hand.
6. **Member error sink (no desktop change).** Pool helpers that drop or flatten a member's error report it first:
   - `MemberErrorSink` is a newtype over `Arc<dyn Fn(&str /* server_id */, &anyhow::Error) + Send + Sync>` with a manual `Debug`, so `PoolView`'s `#[derive(Debug, Clone, Default)]` (`federation.rs:52`) still compiles.
   - The sink is synchronous and only borrows the error: it evaluates `is_unauthorized` inline and queues `(server_id, generation)`. `LibraryStore` coalesces queued confirmations per member, so a burst of 401s from one server runs one `validate_session`.
   - `PoolView` gains `error_sink: Option<MemberErrorSink>` and `PoolView::with_error_sink`. `fan_out`, `fetch_details_bundle` and `fetch_merged_episodes` (every error, not only the first; `fetch_merged_episodes` captures each target's server id in its future, since its results carry none today, `federation.rs:240–248`) call it before discarding. `tagged_seasons` is an associated function with no `self` (`:166`), so it takes the sink as a parameter; `fetch_details_bundle` and `fetch_merged_seasons` pass theirs.
   - `send_changes` and `send_positions` take `sink: Option<&MemberErrorSink>` and call it with the `anyhow::Error` before reducing it to `bool` or `String`. Desktop's three call sites (`app_state.rs:2761`, `home_rows.rs:137/211`) pass `None`; `catalog_music.rs:1552/1627` keep using `fan_out` without a sink.
   - Two more places drop errors and also report to the sink: the optional series-episode preview inside `fetch_typed_item_details` (`jellyfin.rs:2748`) and, from Phase 3, the reporter worker (`:349–425`). Tests: an expired token during the preview, and during a progress report.
   - Return types and desktop output are unchanged. The existing federation tests need **mechanical edits only**: the five `PoolView { … }` literals (`federation.rs:1633`, `:1662`, `:1801`, `:1838`, `:1935`) gain `error_sink: None`, and the `send_changes` call at `:1562` gains a trailing `None`.
   - Tests (mock server, two members): a 401 from one member during `fan_out`, details, seasons, episodes, `send_changes` and `send_positions` each reaches the sink with that member's server id, and the helper's return value equals the no-sink result.
7. **Pure functions (Stage A, then move into `library`).**
   - **Catalog:** `filter_and_sort_catalog_uncached`, `collect_sorted_genres_uncached`, `CatalogSortBy`, `CatalogFilterMode`, `build_hero_spotlight` with `shuffle_slice_deterministic`, `reorder_home_sections`, `ViewCategory`, `classify_library`. The memo wrappers stay on desktop.
   - **Merge:** `merge_library(MergeInputs { order: &[String], snapshots: &HashMap<String, MemberSnapshot>, hidden_next_up: &[HiddenNextUp], launch_seed: u64 }) -> MergedLibrary`. Goldens cover one member with one snapshot, two members with two snapshots, and two members with one snapshot.
   - **Search:** `search_items<'a>(sources: impl IntoIterator<Item = &'a MediaItem>, query, limit) -> Vec<MediaItem>`. Desktop passes its six sources with `limit = 18`. Golden across six sources.
   - **Tracks:** `playback_selection(item, tracks, prefs, TrackOverrides { audio: Option<i32>, subtitle: Option<Option<i32>>, audio_only: bool }) -> TrackChoice`, covering `app_state.rs:3246–3349` (the subtitle choice follows the overridden audio language; `is_audio`/`audio_only` change the hidden-subtitle pick). Goldens cover no overrides, an audio override that changes the subtitle language, an explicit subtitle off, and audio-only.
   - Music queue helpers are not extracted (they're v1.1).
8. **Android-only staged loaders.**
   - New core functions: `validate_member`; `load_home_snapshot` (views, Continue Watching, Next Up, recents, and the YouTube view's items, fetched with the **same** `fetch_library_media(.., Some(view), Some("youtube"), None)` call desktop makes, then used to filter `recent` and `recent_movies`); and `load_catalogs` (movies and shows, filtering `movies` with the YouTube ids from the home stage, so YouTube is fetched once).
   - Desktop doesn't use them. They return a `Result` per list (not defaulted to empty), so `LibraryStore` inspects each one for `is_unauthorized` before keeping the snapshot's last good list.
   - **Equivalence test:** the mock YouTube view id must be 32 hex characters, because `ParentId` is only sent for such ids (`jellyfin.rs:2156–2159`). `MemberSnapshot` has no `PartialEq`, so the test compares a test-only projection: `auth_unauthorized`, `is_admin`, `views_err`, view ids and every list's item ids in order, ignoring the `ping` field. The mock server fixture gains a YouTube view whose items also appear in recents and movies, so the filter path is compared. Cases: healthy member, one list failing, and a 401 at validation.
9. **SQLite mmap** comes from `CorePlatform`: 256 MiB on desktop; 0 on 32-bit Android and 64 MiB on 64-bit Android.

The reporter is not changed in Phase 1 (see §6.2, Phase 3).

### 3.2 `crustyfin-ffi` and `LibraryStore` (about 3–4k new lines of Rust)

`LibraryStore` lives in `crustyfin_core::store`, so its tests run with `cargo test --workspace` on Windows; `crustyfin-ffi` only wraps it for UniFFI. It is the Android equivalent of the desktop federation and home-row state. It handles:
- snapshots and health;
- staged loading with profile and refresh generation guards;
- hidden Next Up;
- write-copies and user-change propagation;
- row remove and undo;
- details and next-episode resolution;
- an account generation counter;
- the stored **primary server id**. It's kept separately because `PoolView` drops offline members.

**Health driver.** This mirrors desktop:
- a 2 s tick on the core runtime;
- offline members are probed every 10 s; online members only after a failed request, at most every 5 s;
- an in-flight guard;
- skipped while a load runs;
- recovery reloads snapshots.

`set_foreground(bool)` pauses the tick in the background.

**Authentication failures.**
- Every member error is checked with `is_unauthorized`: direct calls (staged-loader lists, catalog pagination, playback, reporter Start) and errors reported through the **member error sink**. `LibraryStore` builds each `PoolView` with a sink that captures the current **account generation**, so each error is recorded with the member and the generation it was made under.
- The store confirms with `validate_session` for that member. `Err` (timeout, network, server error) or `Ok(Some(user))` keeps the member; a returned user id that differs from the stored one counts as a rejection. Only `Ok(None)` (401/403) or that mismatch applies the rule:
  - a secondary member is removed and a sign-in toast is shown;
  - for the primary, a `SessionExpired` event is sent.
- Results tagged with an older generation are dropped, so an old account can't invalidate the current one.
- Core tests (in `crustyfin_core::store`, against the mock server): a 401 on `set_favorite` to a secondary member removes that member; the same 401 tagged with the previous generation does nothing.

**Identity.**
- `ItemRef { server_id, user_id, item_id, series_id?, season_id? }`. Items are normally tagged; untagged legacy items use the stored primary id.
- `plan_playback(item, source: Option<SourceKey>, generation, caps, prefs)` rejects a stale generation.
- Each playback session gets an HTTP binding: session, token, and the verified endpoint with its base path.

**`auth_header_for(url)`** returns nothing for URLs with userinfo. Otherwise it:
1. parses the URL with `url::Url`;
2. lowercases the scheme and host and drops the default port;
3. matches the longest member endpoint at a **path-segment boundary**. Path matching is case-sensitive. Desktop's endpoint keys lowercase the whole URL (`cache.rs:126/221`, `normalizer.rs:248`), so Android refuses to add a second endpoint that differs from an existing one only by path case; the desktop keys don't change.

**API:**
- **Session:** `init`, `sign_in_password`, `quick_connect_start`/`poll`, `profiles`, `activate`, `sign_out`, `set_foreground`.
- **Servers:** `add_server`, `edit_server`, `remove_server`, `set_federation_enabled`, `set_member_profile`, `set_federation_sync`.
- **Browsing:** `home`, `library`, `details`, `search` (`search_items` over Android's catalogs, triggering a load and reporting "still loading" until done).
- **Playback:** `plan_playback`, `open_reporter`, `segments`, `trickplay_info`.
- **Item actions:** `set_watched`, `set_favorite`, `hide_from_row`, `undo`.
- **Settings:** `theme_presets`, `settings`, `save_settings`, `auth_header_for`.

**Events** go through `CoreEvents` to a Kotlin `SharedFlow`: `LibraryUpdated { revision, stage }`, `ItemUpdated`, `MemberStatus`, `SessionExpired`, `Toast`.

**Runtime.**
- Each export spawns on `tokio_rt` behind an abort guard.
- Cancelling the Kotlin coroutine drops the Rust future, and the guard then aborts the spawned task (measured in Phase 0: 0–2 ms, nothing left running).
- Synchronous cache calls run in `spawn_blocking`.
- `*_blocking` stays desktop-only.

**Errors** are `CoreError { kind: Network | Auth | NotFound | Server | Unexpected, detail }` (not `message`, which clashes with `Throwable.message` in UniFFI's Kotlin).

**Process death:** `init` restores the session; navigation keeps `ItemRef`s.

**Memory:** home loads first, then catalogs. Steady and peak are gated, with a lazy fallback.

### 3.3 Networking, TLS, URLs and isolation

**reqwest per target, declared in `crustyfin-core/Cargo.toml`.**
Cargo can't turn off default features that the workspace entry enables, so the workspace entry starts with them **off** and each user adds what it needs:

```toml
# root Cargo.toml
[workspace.dependencies]
reqwest = { version = "0.12.28", default-features = false, features = ["json", "stream"] }
rustls = { version = "0.23", default-features = false, features = ["ring", "std", "tls12"] }

[dependencies]                                   # desktop (root package)
reqwest = { workspace = true, features = ["default"] }

# crates/crustyfin-core/Cargo.toml
[target.'cfg(not(target_os = "android"))'.dependencies]
reqwest = { workspace = true, features = ["default"] }
[target.'cfg(target_os = "android")'.dependencies]
reqwest = { workspace = true, features = ["charset", "http2", "rustls-tls-manual-roots-no-provider"] }
rustls = { workspace = true }
rustls-platform-verifier = { workspace = true }   # 0.7.1
```

`features = ["default"]` turns reqwest's own default set back on, so desktop resolves exactly the features it has today. A Phase 1 gate compares `cargo tree -p crustyfin -e features -i reqwest --target x86_64-pc-windows-msvc` with the baseline saved before the change.

**Android TLS config.** On Android, the core's client builder builds the TLS config itself and passes it to `use_preconfigured_tls`:
- `ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))`;
- the platform verifier;
- ALPN `h2` then `http/1.1`.

`crustyfin-ffi` depends on the same `rustls-platform-verifier`, so they share one crate instance. Its only job here is the JNI call to the verifier's Android init, from `Application.onCreate`, before `init`. `Application` calls `System.loadLibrary("crustyfin_ffi")` first so the `JNI_OnLoad`-free `Java_…` export resolves (JNA loads the same library separately for UniFFI). At the pinned 0.7.1 the init function is `android::init_with_env(env, context)`.

**Verifier packaging, following its README:**
- the GitHub-hosted Maven repository (`maven-archive/android-release-support/maven/`), with the version read from `Cargo.lock`;
- the keep rule `-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }`, plus JNA and UniFFI rules.

**Dependency audit.** The forward tree `cargo tree -p crustyfin-ffi --target aarch64-linux-android -e normal --prefix none` (and the same for `crustyfin-core`) must list no `aws-lc-sys`, `native-tls` or `openssl-sys`.

**Network Security Config.** The manifest sets `android:networkSecurityConfig="@xml/network_security_config"`:

```xml
<?xml version="1.0" encoding="utf-8"?>
<network-security-config>
  <base-config cleartextTrafficPermitted="true">
    <trust-anchors>
      <certificates src="system" />
      <certificates src="user" />
    </trust-anchors>
  </base-config>
</network-security-config>
```

This is a deliberate trust policy, documented in the README: self-hosted Jellyfin often uses a private CA or plain HTTP on the LAN. **Google TV is an exception:** its API 36 image offers no working way to install a user certificate, so a server with a private CA can't be used there over HTTPS. The sign-in error names the cause, and the README says to use HTTP on the LAN or a public certificate.

**Server-relative URLs (every Android build type).** `TranscodingUrl` and subtitle `DeliveryUrl` go through a new `resolve_server_url(endpoint: &BoundEndpoint, raw: &str) -> Result<Url>`:
1. It accepts only a path starting with a single `/` (never `//` or a scheme), then joins it onto the verified endpoint **keeping the endpoint's base path**. Phase 0 settled this on the `/jf` sandbox: 12.4 leaves the base path **out** of `TranscodingUrl` and `DeliveryUrl`, so the join always adds it.
2. It normalizes, then **enforces the endpoint path boundary**.
3. It removes token query parameters (`is_token_query_key`, case-insensitive) and keeps the others.
4. It rejects any parse or boundary failure.

The resulting URL is authenticated only by the session-bound header. This **endpoint confinement applies in release builds too**, independent of the sandbox allowlist, and it covers the whole chain: authenticated redirects, HLS master and child playlists, segments and subtitles. The `Authorization` header is dropped, never forwarded, for any URL outside the bound endpoint. Desktop's Live TV join (`normalizer.rs:542–543`) is untouched in v1 (see v1.1 in §1). URLs carrying tokens are never logged.

Unit tests cover:
- a `/jf` base path;
- mixed-case `ApiKey`, `api_key` and `token`;
- a subtitle `DeliveryUrl`;
- preserved non-secret parameters;
- rejection of `//host`, absolute `http(s)://` URLs, backslash paths (`/\\host`, `\\x`), and traversal (`/../`, `/%2e%2e/`) that would leave the base path.

**Tokens inside playlists (Phase 0 finding).** When the master playlist is requested with the header only, 12.4 leaves the token out of the child playlist and segment URLs, but still writes `ApiKey` into the `EXT-X-IMAGE-STREAM-INF` trickplay line. ExoPlayer ignores that line, so nothing leaks today, but a server-made URL can't be trusted to be clean. In **every** build, an OkHttp application interceptor strips token query keys from each request under the bound endpoint and adds the header; child playlists and segments answer 200 this way and 401 without the header. In debug and sandbox builds, a *network* interceptor behind it asserts that **no outgoing URL contains a token query key**.

**Isolation (debug and the minified `sandbox` build type).** `CorePlatform.host_policy` holds an exact allowlist of scheme, host and port, plus the bound member base paths.
- **Rust:** the API client refuses hosts outside the allowlist. Its redirect policy checks every hop against the allowlist. For authenticated requests, it also requires each hop to stay under the longest bound base path that matched the first request (`attempt.previous()[0]`). `host_policy = None` on desktop leaves today's policy unchanged.
- **OkHttp** (shared by Coil and Media3): `followRedirects(false)` and `followSslRedirects(false)`. An application interceptor follows redirects by hand, checking each hop against the allowlist (and, for authenticated requests, the base path bound to the original URL) **before** making the next request.
- **Negative test:** a TCP counter listens on Windows `127.0.0.1:9999`, reached from the emulator as `10.0.2.2:9999`.
  1. **Positive control:** a request from the emulator shell reaches it (count 1).
  2. Reset the counter.
  3. The sandbox build exercises direct requests, a redirect to the listener (served by the fake server), HLS master, child playlists and segments, subtitle URLs and image URLs.
  4. The counter must stay at **0**.

## 4. Screens and TV focus rules (v1)

| Area | TV | Phone | Core |
|---|---|---|---|
| Sign-in (URL, LAN/remote probe, password, Quick Connect) | ✓ | ✓ | `jellyfin`, `resolve_verified_endpoint` |
| Profiles and servers | ✓ | ✓ | `cache`, facade |
| Unified Library | ✓ | ✓ | `LibraryStore` |
| Home (hero, Continue Watching, Next Up with Remove/Undo, Latest) | ✓ | ✓ | `merge_library` |
| Library grid (sort, genre filter) | ✓ | ✓ | `filter_and_sort_catalog_uncached` |
| Details (one origin, then merged versions) | ✓ | ✓ | `details` |
| Search | ✓ | ✓ | `search_items` |
| Player | ✓ | ✓ | §6 |
| Settings (theme, playback prefs, subtitle style) | ✓ | ✓ | `models` |

**TV focus rules** (gate criteria):
- Every screen has an initial focus.
- Back restores focus to the card that was opened.
- Rows remember their scroll position.
- Back at the start of a row goes to the nav rail.
- Long-press or Menu opens the card menu.
- No focus traps.

## 5. Settings storage

The schema is shared through the core. Desktop-only rows are ignored on Android, and Android-only keys use an `android.` prefix.

## 6. Playback

### 6.1 Negotiation

- **`DeviceCaps`** (Kotlin): `MediaCodecList` codecs, profiles, levels, size and frame rate; `Display.HdrCapabilities`; the platform audio decoders; the maximum bitrate.
- **`DeviceProfile`** (Rust): a pure function, with three caps fixtures. The desktop Live TV body is unchanged.
- **PlaybackInfo** is a POST carrying `MediaSourceId`, `AudioStreamIndex`, `SubtitleStreamIndex` and `StartTimeTicks`. **`AudioStreamIndex` is always sent.** Without it, 12.4 skips the audio codec check and answers `SupportsDirectPlay` for audio the device can't decode (Phase 0 finding; the `no_audio_index` fixtures record it). The index comes from the chosen track, never from an assumption: external subtitles are numbered first, so the first audio track isn't always 1. A debug setting can **force subtitle burn-in** for one track, which makes the renegotiation fixture deterministic.

**Decision table.** Confirmed against real 12.4 responses in Phase 0 (`tools/test-servers/fixtures/playbackinfo`, 66 captures from both sandboxes). `SupportsDirectStream` never differed from `SupportsDirectPlay`, so there is no DirectStream branch:

| Response | URL | Reported method |
|---|---|---|
| `SupportsDirectPlay` | static `/Videos/{id}/stream?Static=true&MediaSourceId=…` on the bound endpoint | DirectPlay |
| else `TranscodingUrl` (HLS; the video and/or audio may be copied) | `resolve_server_url` | Transcode |
| `ErrorCode` (for example `NoCompatibleStream`), no usable URL, a server error, or `resolve_server_url` rejects the URL | none | none; a user-facing error |

A DirectStream branch is added only if a captured response and a successful playback demonstrate it.

**Subtitles:** external files arrive as `application/octet-stream`, so the player is always given the MIME type from the stream's codec. SRT and VTT external or embedded; PGS embedded; ASS and SSA through Media3's SSA parser (basic styling). Anything else is burned in. DTS and TrueHD without a platform decoder get an audio transcode.

### 6.2 Reporter redesign (Phase 3, shared with desktop)

**Policy.** `PlaybackReportMeta` gains `play_method`, the server's `play_session_id`, `audio_stream_index`, `subtitle_stream_index`, `can_seek`, and a **`policy: ReporterPolicy`**:

- **`DesktopLegacy`** (the default; desktop). Exactly today's behaviour: Progress and Stop synthesize Start, and `Failed = false`. The existing test at `jellyfin.rs:3923` and new goldens of today's JSON stay unchanged.
- **`FirstFrame`** (Android). The reporter tracks two separate flags:
  - **`observed`**: the first frame was rendered;
  - **`start_acked`**: the Start POST succeeded.

**Commands:** `observed`, `progress { pos, paused, event_name }`, `tracks_changed { audio, sub }`, `rebind { play_session_id, play_method, audio, sub }`, `stop { pos, failed }`, and `abort_before_start`.

**`FirstFrame` transitions:**

| Situation | What happens |
|---|---|
| Before `observed` | `progress` and `stop` send **nothing**. `abort_before_start` and `stop` delete an active encoding (`DELETE /Videos/ActiveEncodings?deviceId&playSessionId`) |
| On `observed` | Send Start. If it fails, retry before each following progress tick until it succeeds |
| `stop` after `observed` with Start not yet acknowledged | One more Start attempt, then Stopped (one attempt each; failures logged) |
| `stop` after `observed` | Sends `Failed = failed` |

Tests:
- Home during buffering: no reports.
- Back during buffering: no reports, encoding deleted.
- Start fails on the first frame: retried on the next progress tick.
- A Start retry fails after playback has started: stop still attempts Start, then Stopped.
- `rebind` updates all four fields together.

**Android flow:**
- `observed` on the first frame;
- `progress` every 10 s and on pause, resume and seek;
- `tracks_changed` for switches the player handles itself.
- A server-side switch (audio during a transcode, or a burned-in subtitle):
  1. new PlaybackInfo;
  2. delete the old encoding;
  3. `rebind`;
  4. restart at the same position.
- `stop` through `stop_future` in a `NonCancellable` coroutine.

### 6.3 Player and lifecycle

- **Player:** ExoPlayer on the shared OkHttp client, with HLS. Tracks are mapped by stream metadata. A failed DirectPlay is retried once as a transcode.
- **Screen:** `keepScreenOn` and `WAKE_MODE_NONE`.
- **Seeking:** TV D-pad seeks 10 s and accelerates. Phone has scrub and double-tap. Trickplay sheets load through Coil with `auth_header_for`.
- **Skip and Up Next:** skip and auto-skip with Undo; Up Next.
- **Media session:** a `MediaSession` on the player activity.
- **Lifecycle:**
  - Home sends `progress(paused)`, or nothing before `observed`.
  - Return resumes.
  - Back, end of playback or a failed retry calls `stop`.
  - Process death while backgrounded: the last paused progress holds the position, and the server times the session out. This is documented.
  - Rotation is handled by the player itself, and `onDestroy` is never a reporting boundary.

### 6.4 App shell

- **Manifest:**
  - `leanback` and `touchscreen` are both `required="false"`;
  - both launcher categories, and a TV banner;
  - permissions: `INTERNET` and `ACCESS_NETWORK_STATE`;
  - `networkSecurityConfig`;
  - `allowBackup="false"`, and `dataExtractionRules` exclude everything.
- **Secrets:**
  - an Android Keystore AES-GCM store (`aks:v1:`) passed to `CacheManager::with_secrets`;
  - a failed decrypt means the profile shows as signed out.
- **Build types:**
  - `debug`: `applicationIdSuffix ".debug"`, debug signing, the allowlist;
  - `sandbox`: release settings with minification, `applicationIdSuffix ".sandbox"`, debug signing, the allowlist;
  - `release`: no suffix, the release key, no allowlist.
- **Theme:** core base colours, with a hand-ported `resolve_preset_colors`. Outfit is bundled.
- **Stack:**
  - Kotlin 2.x, the Compose BOM, Navigation Compose, manual dependency injection;
  - Media3 (`exoplayer`, `exoplayer-hls`, `datasource-okhttp`, `session`), Coil 3, OkHttp;
  - JNA 5.18 or later;
  - `tv-material` on TV, Material 3 on phone. The UI is picked by `UiModeManager`/`FEATURE_LEANBACK`, with a debug override.

## 7. Toolchain and build

| Component | Choice |
|---|---|
| JDK | 21 (`%LOCALAPPDATA%\Android\jdk-21`), through `JAVA_HOME`; the system Java is untouched |
| Gradle | 9.9.4 (`%LOCALAPPDATA%\Android\gradle-9.9.4`). The wrapper is committed for CI, but its download fails from this PC, so local builds call the installed copy |
| Android build | AGP 9.5.3, Kotlin 2.5.0, Compose BOM 2026.12.00, Media3 1.11.2, OkHttp 5.5.1, JNA 5.19.1 |
| SDK | `%LOCALAPPDATA%\Android\Sdk`: platform-tools, platforms `android-36` and `android-37.2`, build-tools 36.0.0, emulator. `sdkmanager` is deprecated; packages are installed with the `android` CLI in `cmdline-tools/latest/bin` |
| NDK | 28.2.13676358 |
| Emulators | TV `android-36;google-tv;x86_64`; TV `android-36;google-tv-ps16k;x86_64`; phone `android-36;google_apis;x86_64`; old TV `android-25;android-tv;x86` (debug builds only) |
| Rust | targets `aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`, `i686-linux-android` (debug); `cargo-ndk` |
| UniFFI | 0.33.0 for the runtime and `uniffi-bindgen` |
| Test servers | Jellyfin 12.4.x: the portable Windows zip (`jellyfin_12.4-amd64.zip`), or the Docker image with Docker Desktop started. Data under `%LOCALAPPDATA%\CrustyFinSandbox` |
| Repo hygiene | `.gitignore`: `android/**/build/`, `.gradle/`, `.kotlin/`, `local.properties`, `*.jks`, `*.keystore`. `.gitattributes`: `gradlew eol=lf` |

**Native build.** There's one Gradle task per variant, which builds that variant's ABIs in turn:

```
cargo ndk -t <abi> -P 25 -o <build/generated/rust/<variant>/jniLibs> build --locked --profile <dev|android-release> -p crustyfin-ffi
```

- The output is registered with `sources.jniLibs.addGeneratedSourceDirectory`, with `crates/**`, the root `Cargo.toml` (workspace features and profiles) and `Cargo.lock` as inputs.
- `generateBindings` runs `uniffi-bindgen` in library mode on the first ABI's unstripped cargo output: `target/<triple>/debug/` for `dev`, `target/<triple>/android-release/` otherwise.
- `./gradlew exportRust` writes `<dir>/jniLibs/<abi>/*.so` and `<dir>/kotlin/`. `-PprebuiltRust=<dir>` then uses both and skips cargo and bindgen.

```toml
[profile.android-release]
inherits = "release"
opt-level = "s"
lto = "thin"
codegen-units = 16
strip = "none"   # AGP strips packaged .so files
```

**16 KB checks:**
- every 64-bit `.so` (JNA's included) has LOAD alignment of at least 0x4000;
- `zipalign -c -P 16 -v 4` passes;
- the app boots on the ps16k emulator.

**SDK levels:** minSdk 25, targetSdk 36, compileSdk 37.2 (the current AndroidX and OkHttp releases refuse 36). Fire OS 6 or later (Android-based) only.

## 8. Distribution

**Version codes.** `versionCode = (major*10000 + minor*100 + patch)*10 + digit`, and the build fails if minor or patch is above 99. The digits:
- universal: 0
- armeabi-v7a: 1
- x86_64: 2 (reserved)
- arm64-v8a: 3
- Play AAB: 9

**Assets.** `CrustyFin-<ver>-android-{arm64-v8a,armeabi-v7a,universal}.apk`, with the universal APK covering arm64, armv7 and x86_64. `SHA256SUMS.txt` already includes them through the `CrustyFin*` glob.

**`release.yml` execution paths:**

| Trigger | Android build | Signing secrets | Publish |
|---|---|---|---|
| `push` to `main` | debug | none | no |
| `workflow_dispatch` with `signed_dry_run: true` **and** `github.ref == 'refs/heads/main'` | release artifacts uploaded to the run | yes | **no** |
| `workflow_dispatch` otherwise (no input, or another ref) | debug | none | no |
| `push` of a `v*` tag | release | yes | yes |

- `publish-release` runs only when `github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')`, and `needs` `build-android`.
- **When each change lands:**
  - Phase 1: `cargo test --workspace --locked` in the build jobs, and the `event_name` condition. The filtered libmpv test step stays root-package only.
  - Phase 2: `build-android`, debug only.
  - Phase 4: a `workflow_dispatch` input `signed_dry_run` (boolean, default `false`; today's trigger has no inputs), the signed paths, the APKs added to `files`, and `release_notes.py` (Android downloads and the updated intro).
- **`ci.yml`:** runs on `workflow_dispatch` and on pushes to `android/**` branches: `cargo test --workspace` on three systems, plus the Android debug build. Pushing to GitHub needs the user's OK.

**Signing.** The user-owned keystore lives outside the repo, with a backup, and is stored in GitHub secrets. The same key is used for Play App Signing later. Developer verification happens before the first public release.

**Updates in v1:** the app's own updater (§29), Obtainium, or manual download.

## 9. Phases and gates

Evidence goes in `docs/android/gates/phase-N.md`.

### Phase 0: toolchain, test servers, spike

**Steps:**

1. **Toolchain** from §7.
2. **`tools/test-servers/`:**
   - A fake Jellyfin (Python standard library) with:
     - a scale library of 5,000 movies and 1,000 shows, with realistic payloads (MediaSources, three or more MediaStreams, overviews);
     - injectable faults: offline, slow, a 401 on the initial call, and **a 401 on page 2 of a paginated catalog**;
     - two-server mode;
     - a redirect endpoint pointing at the counter;
     - a request log.
   - A segment-injection proxy.
   - Sandbox scripts. They pin and fetch 12.4.x and run instance A on 8097 and instance **B on 8098 with network `BaseUrl=/jf`**, each with its own data. They then:
     - run the startup wizard through the API;
     - create one user per instance;
     - enable Quick Connect through `/System/Configuration`;
     - add the same media folder to both, and check whether item ids overlap;
     - generate trickplay.
   - A TCP counter.
3. **Media (ffmpeg):**
   - H.264/AAC MP4 with an SRT;
   - H.264/AC3 MKV;
   - H.264/DTS MKV;
   - HEVC Main10/AAC;
   - multi-audio MKV;
   - an MKV with an ASS track;
   - a two-episode series;
   - a 10-minute low-resolution clip, for resume;
   - PGS through the Subtitle Edit command line if available, otherwise recorded as untested.
4. **Fixtures:**
   - `capture_playbackinfo` saves PlaybackInfo for each file under each caps fixture, from **both** instances (including `/jf`).
   - Each capture is sanitized recursively: token query parameters, `AccessToken` and `ApiKey` fields, paths, ids and names are replaced.
   - A check refuses live tokens.
5. **Spike (throwaway):** `crustyfin-ffi` with `init`, `ping` and raw `plan_playback`, plus a minimal Compose and ExoPlayer app.

**Gate** (minified `sandbox` build, TV API 36):

- **TLS:** checked over **both** Rust and OkHttp:
  - HTTP works;
  - HTTPS with a user-installed private CA (no OCSP or CRL) works;
  - an untrusted certificate fails;
  - a hostname mismatch fails.
- **Playback:** DirectPlay and an HLS transcode play to the end on both instances, with URLs from `resolve_server_url` and header auth only. The no-token interceptor stays silent.
- **Cancellation:** behaviour recorded.
- **Builds:** armv7 and x86 link; the 16 KB checks pass and the app boots on ps16k; the dependency audit is clean.
- **Old Android:** the API 25 x86 TV image boots the debug spike and pings over HTTP.
- **Isolation:** the positive control passes, then the counter stays at 0.
- **Fixtures:** the sanitizer check passes.
- **Decision table:** the provisional table is confirmed or corrected from the captures.

### Phase 1: extract `crustyfin-core` (desktop behaviour unchanged)

**Steps:**

1. **Baseline.** Write `cargo test -- --list` and `cargo test -- --list --ignored` on Windows to `docs/android/gates/phase-1-baseline.txt`. macOS and Linux follow through CI when allowed.
2. §3.1 Stage A, with goldens committed.
3. Stage B.
4. The Phase 1 `release.yml` changes.
5. `ci.yml`.

**Gate:**

- **Tests:**
  - Every baseline test name (last path segment) still exists. Non-ignored tests pass; ignored tests stay ignored.
  - The goldens match: merge (three fixtures), search (six sources), `playback_selection`, the catalog functions, `playback_target`, error-message text with the typed status, the hwdec empty-database default, and header identity.
  - The staged-loader equivalence test passes.
  - The member-error-sink tests (§3.1 step 6) pass, and the status-site grep (§3.1 step 5) is recorded.
  - The desktop DPAPI unit test passes.
- **Dependencies:** desktop's resolved reqwest features match the pre-change baseline (`cargo tree -p crustyfin -e features -i reqwest --target x86_64-pc-windows-msvc`); the audits pass; `cargo tree -p crustyfin-core --target x86_64-pc-windows-msvc -e normal --prefix none` has no line matching `^(gpui|windows) v` (exact crate names; `windows-sys` from tokio is expected), and `cargo ndk -t arm64-v8a build -p crustyfin-core` succeeds.
- **Desktop smoke test:** copy the release build to `CrustyFin.exe` and run it on an **isolated `LOCALAPPDATA` copy seeded only with fake-server credentials**: boot, home, details, inbuilt play start and stop. Report bodies and the Authorization Device and Version must be unchanged in the fake-server log.
- **macOS and Linux:** run in `ci.yml` after the user approves a push; otherwise the gap is reported.

### Phase 2: browse

**Gate** (TV and phone emulators, sandbox A and B, and the fake server):

- **Sign-in:** password and Quick Connect, including on the `/jf` instance.
- **Merged library:**
  - artwork shows;
  - Recently Added has no YouTube items;
  - details show one origin first, then both versions;
  - search finds item 500+ once loaded, and says "still loading" before.
- **Server failures:**
  - **offline:** the member's items stay, and `plan_playback` **selects** the online copy (actually playing it is in Phase 3);
  - **recovery** reloads within 15 s;
  - **401 cases:**
    - on page 2 during catalog loading, the 401 is detected;
    - a 401 while opening a merged details page or marking an item watched (reported through the member error sink) is detected;
    - a secondary member's 401 removes its items;
    - the primary's sends `SessionExpired`;
    - a delayed 401 from the previous account after an account switch changes nothing.
- **Stale plans:** a stale plan is rejected after an account switch.
- **TV focus:** the rules hold, checked with Compose focus tests and screenshots.
- **Process death:** background the app, `am kill`, confirm a new PID, and the same details page comes back.
- **Scale:** on the phone emulator with the fake scale library:
  - first home row in under 3 s;
  - steady memory under 250 MB;
  - peak during the merge under 350 MB.

  If either limit is missed, switch to the lazy fallback and re-run.
- **Kotlin:** ViewModel tests against a fake core.
- **CI:** `build-android` (debug) is green.

### Phase 3: play

**Steps:** first record goldens of today's reporter JSON, then build:
- the §6.2 reporter;
- DeviceCaps and DeviceProfile;
- the decision table;
- the player and track handling;
- renegotiation;
- segments, Up Next and trickplay.

**Gate** (sandbox A and B):

- **Delivery method:** H.264/AAC plays as DirectPlay. H.264/DTS plays as Transcode with the video copied. AC3 and HEVC Main10 follow the emulator's caps. The server's session view matches each.
- **Subtitles:** SRT and ASS work, and PGS if a sample exists. A forced burn-in switch renegotiates: the old encoding disappears and the position is kept.
- **Tracks:** an audio switch updates the reported index.
- **Reports:**
  - they use the server's `PlaySessionId`;
  - Start, progress (paused on Home) and Stop are correct;
  - stopping a transcode removes it;
  - all five `FirstFrame` reporter tests in §6.2 pass, plus Home and Back during buffering on a device.
- **Resume and Up Next:** resume works on the 10-minute clip, and Up Next moves to episode 2.
- **Segments:** skip and auto-skip work with injected segments.
- **Failover:** when one server is offline, the shared item **plays** from the online copy and reports to that server. A `/jf` item plays with a clean URL.
- **Desktop:** the reporter goldens are unchanged.
- **The user's phone**, with the user's help, over `adb reverse tcp:8097 tcp:8097`: HEVC hardware DirectPlay and one transcode both work.

### Phase 4: release

**Gate:**

- **Signed dry run:** a `signed_dry_run` on `main` produces signed APKs that pass the 16 KB checks, and `gh release list` shows no new release.
- **Install:** the universal APK installs on the API 36 emulators and the user's phone, signed in to sandbox servers only (the phone through `adb reverse`). The API 25 emulator takes debug builds only.
- **Upgrade:** reinstalling over the previous dry-run build keeps sign-in and settings.
- **Desktop updater:** a fixture release JSON with desktop and Android assets shows that `app_updater` still picks the desktop asset.
- **First public release:** the user decides.

## 10. Testing and the home server

- Every gate uses only the sandbox and fake servers. The phone reaches them through `adb reverse`.
- The desktop smoke test uses isolated data with fake credentials.
- Debug and sandbox builds enforce the allowlist before connecting. Endpoint confinement for authenticated, server-relative URLs applies in every build.
- Release APKs are tested on fresh profiles against the sandbox only.
- Real-library browsing is a later opt-in (an identity-pinning read-only proxy), not v1.
- Rust tests: the existing suite, the goldens, the equivalence test, URL resolver tests, reporter-transition tests, and profile and decision-table fixtures. Kotlin tests: ViewModels and focus.

## 11. Risks

| Risk | Mitigation |
|---|---|
| TLS on Android | pinned verifier, `ring`, NSC, Phase 0 matrix over both stacks |
| Token leakage | `resolve_server_url` in all builds, no-token interceptor, sanitized fixtures |
| Runtime and cancellation | abort guard; behaviour measured; short polls |
| Desktop regressions | goldens before the move; `load_member_snapshot` left unchanged; per-OS baselines; isolated smoke test; CI on three OSes; reporter changes behind `ReporterPolicy::DesktopLegacy` with goldens |
| Auth expiry not noticed | typed HTTP status; generation-tagged confirmation; injected 401 tests |
| `LibraryStore` duplicating desktop logic | shared pure functions; 3–4k lines budgeted |
| Playback gaps vs mpv | negotiated delivery, audio transcode, burn-in, v1.1 decoders |
| Jellyfin version behaviour | decision table from 12.4 captures, including `/jf` |
| No TV hardware | features cut; emulators at API 36, ps16k and API 25; checks on the phone |
| Memory | mmap, realistic payloads, steady and peak gates, lazy fallback |
| Licences | no GPL in v1; licence report in Phase 0 |
| Home server | never contacted; allowlist before connecting; isolated desktop data; no discovery |
| Accidental publish | the `event_name == push` condition; dry run checked |
| Keystore and backup | backup off; a failed decrypt means signed out |

## 12. Open questions

None blocking.

## 13–15. Earlier revisions

- **Revision 2** (after round 1: 6/7/6):
  - corrected emulators and injected version;
  - sandboxes and the allowlist;
  - a full extraction inventory;
  - `LibraryStore` with events, and explicit runtime spawning;
  - TLS wiring;
  - reporter fields and HLS;
  - no GPL decoder;
  - per-origin auth;
  - release wiring and 16 KB checks;
  - trimmed scope; targetSdk 36.
- **Revision 3** (after round 2: 7/8/7):
  - the hwdec split;
  - secrets outside the lock;
  - staged loading, search and details;
  - identity carrying `user_id`, `SourceKey` and a generation;
  - a decision table from fixtures;
  - `WAKE_MODE_NONE`; backup off; TLS policy; the sandbox build type;
  - native build fixes.
- **Revision 4** (after round 3: 8/8/8):
  - per-cache secret store;
  - extract in place, then move;
  - `MergeInputs`; six-source search;
  - init order; health driver;
  - a provisional 12.4 table;
  - manual redirect following and TCP counting;
  - three release paths;
  - fixture sanitizing;
  - NSC;
  - reporter redesign moved to Phase 3.

## 16. Revision 5 (after round 4: Fable 8.5, Astra 8, Helium 8)

- **DPAPI test.** It's now a `#[cfg(all(test, target_os = "windows"))]` unit test in desktop `src/platform/secrets.rs`, reading the row with its own `rusqlite` connection. An integration test couldn't import from a binary-only crate.
- **`load_member_snapshot`.** It moves to the core unchanged, and desktop keeps calling it. The staged loaders are new Android-only functions, checked by a mock-server equivalence test that ignores `ping_ms`. No desktop request behaviour changes.
- **Server-relative URLs.** `resolve_server_url` validates, joins keeping the base path, enforces the boundary, strips tokens and rejects on failure, in **all builds**. Tests cover `/jf`, mixed-case keys, subtitles and preserved parameters. A no-token interceptor guards outgoing URLs, and sandbox B runs at `/jf`.
- **Reporter.** A `ReporterPolicy` keeps `DesktopLegacy` exactly as today. Android's `FirstFrame` tracks `observed` separately from `start_acked`, adds an `abort_before_start` command, retries Start, and has tests for each transition.
- **401 handling.** A typed `HttpStatusError` stays in the error chain without changing message text. `LibraryStore` confirms per member with generation tags. Tests inject a 401 mid-pagination and a delayed 401 from the previous account.
- **TLS wiring.** The core builds the Android rustls config itself, with reqwest declared per target in the core manifest. The ffi crate only does the JNI init. The dependency audit also excludes `native-tls` and `openssl-sys`.
- **Module layout.** Core modules include `library` for the app-state pieces. `crate::backend` paths are rewritten, re-exports are listed, `default_cache_dir` stays in the core, and shared crates come from `[workspace.dependencies]`.
- **Visibility.** Everything crossing the boundary is listed: `linked_profile`, `UserChange`, `PositionWrite` and `TICKS_PER_SECOND`, `mirror_targets` (behind `test-support`), `shuffle_slice_deterministic` and `format_date_ymd`.
- **Correctness fixes:**
  - `hidden_next_up: &[HiddenNextUp]`;
  - the hwdec call-site wording;
  - pre-init `sqlite_mmap_bytes`;
  - the primary id is stored separately from `PoolView`;
  - the health driver details (5 s/10 s gaps, in-flight guard, skip during loads, 15 s recovery gate).
- **Gates:**
  - the listener binds `127.0.0.1` with a positive control;
  - ignored tests are kept separately in the baseline;
  - the forward-tree audit;
  - offline selection moves to Phase 2 and playback to Phase 3;
  - a forced burn-in fixture.
- **Build:**
  - `.debug` and `.sandbox` application id suffixes with debug signing;
  - the `exportRust`/`prebuiltRust` contract;
  - the `debug/` output path.
- **Release.** Every dispatch path is defined, and each change is tied to the phase it lands in. The libmpv filtered step stays root-only.
- **Verified line fixes after drafting:** `TICKS_PER_SECOND` is at `home_rows.rs:19`, `shuffle_slice_deterministic` at `app_state.rs:4399`, and the typed-status helper covers every status site in `jellyfin.rs` rather than only `send_json` (revision 6 corrects the count to 40).
- **Nits.** The XML header is added, `auth_header_for` rejects userinfo, `ClientIdentity.version` comes from `BuildConfig` on Android, and the UniFFI cancellation note is corrected.

## 17. Revision 6 (after round 5: Helium 9.0, Fable 8.8; Astra cut off by a usage limit)

- **Member errors no longer lost (Astra, partial review).** Pool helpers that drop or flatten a member's error (`fan_out`, details, seasons, episodes, `send_changes`, `send_positions`) report it first to an optional **member error sink** (§3.1 step 6). Desktop passes none, so its behaviour and return types don't change. Android's sink carries the account generation. Staged loaders return a `Result` per list.
- **Workspace reqwest features (Helium).** The workspace entry has `default-features = false`. Desktop and the core's non-Android target add `features = ["default"]`, and a Phase 1 gate compares desktop's resolved reqwest features with the baseline.
- **Status-error count (Helium).** There are 40 sites, including 4 multi-line ones. The four credential checks stay plain so a wrong password never reads as an expired session. A Phase 1 grep confirms no raw site is left.
- **Clarity (Helium).** Both `federation.rs` files are named in full; `write_targets` and `playback_target` are listed as `pub`; `mirror_targets` stays `#[cfg(test)]` and the `test-support` feature is dropped; the 2 s monitor loop is cited at `app_state.rs:652`.
- **Release (Helium).** Phase 4 adds the `signed_dry_run` input; today's `workflow_dispatch` has none.
- **v1.1 note (Helium).** Live TV moves `live_stream_from_playback_info` onto `resolve_server_url`.
- **Error rendering unchanged (Fable B1).** `HttpStatusError` is the root error with today's message as its `Display` and no context layer, so `{:#}` toasts (`app_state.rs:2611`) don't change; goldens cover `{}`, `{:#}`, `{:?}` and `user_facing_error`. Coverage is every status branch except the four credential checks, which stay untyped (41 today; see the note below).
- **Member errors (Fable B2).** Answered by the member error sink above, with Fable's test: a 401 on `set_favorite` to a secondary member removes it, and a stale-generation one does nothing.
- **Fable non-blocking:** in-memory cache fallback gets the same secret store; `playback_selection` takes `TrackOverrides`; `is_transient_status`, `record_transient_image_failure` and inherent `impl` blocks are listed; the equivalence test uses a projection (the field is `ping`), adds a YouTube view, and YouTube is fetched once in the home stage; `resolve_server_url` adds traversal, backslash and absolute-URL rejections and is scoped to Android, with desktop Live TV untouched; the Phase 3 gate says five reporter tests; the Phase 1 gate matches exact crate names; verifier init is confirmed at pin time and `System.loadLibrary` runs before the JNI call.

### Revision 6, after Fable's round-6 check (9.3)

- The status-site count is stated as every status branch except the four credential checks (41 today), and the grep check exempts `describe_net_error` (`:595`).
- `MemberErrorSink` is a newtype with a manual `Debug` (`PoolView` derives `Debug`). The sink only queues `(server_id, generation)`, and the store coalesces confirmations per member.
- `fetch_merged_episodes` reports every error with its server id. `tagged_seasons` takes the sink as a parameter, which also covers `fetch_merged_seasons`.
- The existing federation tests need mechanical edits (five `PoolView` literals and one `send_changes` call).
- `LibraryStore` lives in `crustyfin_core::store`, and the ffi crate only wraps it.
- The Phase 1 gate adds the sink tests and the status grep. The Merge row names its file. The mock YouTube view id is 32 hex characters.

### Final edits, after Astra's review (9.2, approved)

- The sink also covers the series-episode preview and, from Phase 3, the reporter worker.
- Confirmation outcomes are spelled out: only a 401/403 or a different user id rejects a member.
- The desktop health and primary-rejection descriptions, the test counts and the merge row are corrected.
- Android refuses endpoints that differ only by path case.
- Release confinement names redirects, child playlists, segments and subtitles.
- The root `Cargo.toml` is a native-build input.

## 18. Changes from Phase 0 findings

- `AudioStreamIndex` is always sent with PlaybackInfo (§6.1).
- The decision table is confirmed, with no DirectStream branch (§6.1).
- The base path is always added to server-relative URLs (§3.3).
- Token stripping applies to every player request, because the server still writes a token into the playlist's trickplay line (§3.3).
- External subtitles need an explicit MIME type (§6.1).
- compileSdk is 37.2, and the exact tool versions are pinned (§7).
- A private CA can't be used on Google TV (§3.3).
- The UniFFI cancellation behaviour and the verifier's init function are confirmed (§3.2, §3.3).
- rustls refuses a response that ends without a TLS `close_notify`, which OkHttp accepts. A server behind a proxy that does this fails at sign-in with a TLS error.
- The two sandboxes give the same item ids to the same files, so Unified Library tests must tell items apart by server, not id.

## 19. Changes from Phase 1

- **`CorePlatform` has no `data_dir`** (§3.1 step 4). Only the cache needs the folder, and it already takes it.
- **`HostPolicy`** (§3.3) is `HostPolicy::any_host()` for releases and `HostPolicy::only(origins)` for debug and sandbox builds. `set_bases` replaces the bound server addresses at sign-in and sign-out. Android always passes one, so redirects are confined to the server's base path in releases too. The first address is checked where every API request is sent; a refused one contacts nothing, and the log names the origin.
- **`resolve_server_url`** moves to Phase 3 with the player, since nothing uses it before then. It will share `host_policy::is_under`.
- **In-memory cache:** the core has only `new_in_memory_with_secrets`; the plain version is for tests.
- **Names:** the staged loaders return `ValidatedMember` or `MemberUnavailable`, `HomeLists` and `CatalogLists`. The episode preview reports its error through `fetch_typed_item_details_noting`.
- **Lockfile:** adding a dependency can move `windows-sys` to a newer version for unrelated desktop crates. After any `Cargo.toml` change, compare with `docs/android/gates/baseline/` and restore the entries that moved.
- **`serde_json` key order** differs between the full workspace and the core alone, because GPUI turns on `preserve_order`. Tests and Android code must not rely on it, and CI runs the core's tests both ways.

## 20. Changes from Phase 2

- **No `tv-material`** (§6.4). One set of Compose widgets serves phone and TV; the focus ring shows only when a remote or keyboard is used.
- **Base colours** (§6.4) come from the core's `theme.rs`, which the desktop now uses too. Nothing is hand-ported.
- **Details** load in two calls, `details(.., merged)`: the opened server first, then every version.
- **Playback selection:** Phase 2 has `playback_copy`, which picks the online copy and rejects a stale generation. Phase 3 turns it into `plan_playback`. There is no Play button until then.
- **One 401 isn't enough.** A refused request is checked with `/Users/Me` before the sign-in counts as expired. A healthy server is probed only after a request to it fails.
- **"Add a server"** links the new server to the current profile and turns the Unified Library on.
- **Next Up** is off by default, as on the desktop.
- **Undo takes the focus on TV** after half a second. An arrow, Back or the timeout returns it to the screen.
- **Failed pictures** are tried again when the set of reachable servers changes.
- **UniFFI** needs `java_8_compatible = true` for Android 7.1 and 8. Lint covers the generated code (`checkGeneratedSources`), because that's what found the next such call.
- **CI:** the Android job is a reusable `android.yml`, called from `ci.yml` and `release.yml`. The prebuilt-Rust Gradle switch (`-PprebuiltRust`) wasn't needed.
- **Fake server:** a new fault, `expires_on_page2`.

## 21. Changes from Phase 3

- **Media3 `ui`** is a fourth Media3 dependency, only for `SubtitleView`. The controls are Compose.
- **Reporter** (§6.2): `can_seek` and `abort_before_start` are gone. `stop` before the first frame already does what `abort_before_start` was for.
- **Which copy plays** (§6.3): only a version picked by hand is named. Otherwise the opened copy plays if its server answers, and the first copy that does if not. Shows always follow the second rule.
- **Bitrate:** a constant limit of 120 Mbps. There is no quality setting in v1.
- **Automatic skip** has one switch in Settings. It doesn't ask per show.
- **Seeking** stops 5 s before the end, so holding the button doesn't finish the video.
- **Subtitles** rise above the controls while those are open. After three failed loads the app turns them off and says so, because Media3 retries forever without telling anyone.
- **Media session:** other apps can play, pause and seek, and nothing else.
- **Back:** Android 12 and older send the key to Compose, which only moves the focus out of a button, so the player handles the key itself there. From Android 13 the system calls the back handler. Tests press the real key.
- **Test servers:** a 10-minute clip that needs converting, and a second season. Proxies for test builds must use an allowed port (18096 or 18097).

## 22. Changes from Phase 4

- **A switch for the first release** (§8). A version tag builds signed APKs only once the repository variable `ANDROID_RELEASES` is `true`. Until then a tag releases the desktop apps as before, and the release notes don't mention Android. Without this, the next desktop release would have failed for want of a signing key.
- **`publish-release` waits for the Android build** either way, so a release never leaves with an Android half that doesn't compile.
- **One Gradle build for each APK**, with `-Pabis`, instead of ABI splits. The version code's last digit follows from the same setting.
- **`android_release.py`** builds and checks the APKs, on GitHub and on any computer. It refuses a build that only reaches the test servers.
- **Themed launcher icon** added.

## 23. Merge with desktop 0.9.7

Phases 0–4 were built on 0.9.6. Desktop 0.9.7 was released from a separate branch meanwhile, and both were merged on 2026-12-22 (branch `android/port`).

- **New in the shared core**, moved from the desktop app: `i18n` (French), `credits`, `languages`, `PoolView::fetch_person_page`, and the Unified Library choices "by kind" and "best quality only". A server that turns the sign-in down while a person's page loads is reported like any other.
- **The French check** reads the desktop's source and the core's, so a new text in either needs a translation.
- **The store follows both Unified Library choices**, but the Android app has no switch for them yet, so both stay off there.
- **The desktop app looks and works as in 0.9.7.** Home, details, a person, search, library tabs, settings, profiles and the player were compared with the released 0.9.7, in English and French, with one server and with two: the same to the pixel, except for the spotlight (its order is random) and the moment a playing video was captured.

**In desktop 0.9.7 and not on Android:**
- hiding Next Up on the Shows tab, since Android doesn't have that row
- info on hover, which needs a pointer

Everything else in 0.9.7 came to Android on 2026-12-22, see §24.

## 24. The 0.9.7 features on Android

- **French.** Both apps use one table, `crates/crustyfin-core/src/i18n/fr.rs`, keyed by the English text. Kotlin has the same two calls as Rust, `tr("…")` and `trf("… {} …", …)`, and gets the table from `CrustyCore.language`. The core's test for missing translations reads the Kotlin sources too, so a new text without French fails `cargo test`. The app follows the device's language until another one is chosen in Settings.
- **Credits and people.** The details page names directors, writers and cinematographers, and the cast row no longer has the crew in it. Each name opens a page with the picture, birth, biography and the titles on every signed-in server. The core keeps the last four pages, so going back is instant.
- **Settings.** "Combine libraries of a kind", "Best quality only", "Language" and "Card size" (50 to 130 %, for Home's rows).
- **Moved to the core** for both apps: the birth line (`credits::born_line`) and messages of the core in the app's language. On the desktop this also puts the skip button and "Intro skipped" in French, which 0.9.7 left in English.
- **"Add a profile"** starts from the servers that are known already. It asked for an address before, also for a second person on the same server.
- **Test data.** `make_media.py` gives two sandbox films a cast and crew. `sandbox.py setup` counts the episodes itself; it still expected two after Phase 3 added a second season.

## 25. Playing without a server that converts

A real phone and a real library showed that §6 leaned too much on the server. The phone had no decoder for AC3, E-AC3, DTS or TrueHD. The server's account may not convert, or the server can't. Then most films didn't play: 335 of 445 were refused, for their sound alone.

- **The app decodes these sounds itself**, with FFmpeg's decoders (LGPL, sound only) behind Media3's own extension. It prefers the device's decoder where there is one. See `android/ffmpeg/README.md`. GPL builds, such as the ready-made ones, don't fit the app's licence.
- **Two-layer Dolby Vision (profile 7, from discs)** plays as the HDR10 in its first layer. Media3 gives up on it, so `FileReaders.kt` renames the track.
- **No bitrate limit.** It was 120 Mbit/s, and 4K discs go to 150.
- **DVD subtitles** are read from the file. When the subtitles that the settings ask for can only be drawn by the server, and it doesn't, the film plays without them and a message says so.
- **The size setting** also counts for styled (ASS) subtitles, as on the desktop.
- **Messages** are shown by the screen in front. The page under the player could take them while the player opened.

See §27 and §28 for how much of a real library opens. **Not playable without a server that converts:** VC-1, 10-bit H.264, HEVC 4:2:2 and 4:4:4, Dolby Vision profile 5 on a screen without it, Xvid with B-frames (Android's decoder stops).

## 26. Swipes and a lock on the phone

On a touch screen the player also takes swipes over the video (`player/Swipes.kt`):

- **Sideways seeks.** A slow swipe only counts its way: a short one is precise (a tenth of the screen is about 25 seconds in a film), and it speeds up until the whole screen is the whole video. A fast finger (more than 400 dp per second) goes further on the way out, up to six times as far. Going back takes all of it back, however fast it went, and near the start it is called off. The video jumps when the finger lets go.
- **Up and down on the left** changes the brightness, only in the player. The phone's own brightness comes back when it closes.
- **Up and down on the right** changes the phone's media volume.
- **The outer 32 dp** belong to the system: its bars, and going back.

**The lock button** at the top right shuts everything off, the back button too, and keeps the screen the way it is turned. A tap then only shows "Unlock" for three seconds. When the video fails, the lock opens by itself, so the message can be answered.

A video whose length isn't known can't be sought in any more. It went back to its start, with every way to seek.

## 27. After the first days on a phone

**The player shows less.** Icons without circles, one thin bar, and shade only at the top and bottom. The controls go after three seconds. Offers ("Skip intro", "Next episode in 9 s") are small and in the corner. Swipes and double taps show only what they change.

- **Double taps** go 10 seconds, and each further tap adds 10. The sum stands on that side.
- **For TalkBack** the video itself can show the controls and jump 10 seconds either way.
- **Chapters** are gaps in the bar. The current one has its name by the bar, and pressing that opens the list.
- **Menus** (`PlayerMenu.kt`) are cards above the bar, near the button that opens them, and look like those of the desktop's player. The bar stays in view. Subtitles and sound have a tab each. A list opens at what is chosen, and fades out where there is more. A tap beside the card only closes it.
- **Tracks** are named by their language, with the title and format below, as titles are often only "DD 5.1" or "Forced". Those with neither a title nor a language, as in raw Blu-ray files, are numbered (`track_name` in the FFI crate). A track chosen while the next episode loads isn't chosen in that one.
- **Seeking** shows the picture, the time, how far it is and the chapter. Letting go far above the bar calls it off.
- **Picture-in-picture:** leaving a playing video for the home screen keeps it in a small window (Android 8 and later, not on a TV). Playing something else ends it, and so does another profile, also one for a linked server.

**Skipping without Intro Skipper.** When the server has no marks for an episode, chapters named like "Intro" or "Credits" stand in for them (`chapters.rs`, on the desktop too). Credits only count when no more of the story follows, since the next episode starts during them. Films are left alone. With neither, the next episode is offered in the last 25 seconds, as before. An intro at 0:00 is skipped too: marks that arrive after the start count as a fresh start, as on the desktop. What the viewer goes to themselves plays: an intro only offers its button then, and a preview after the credits runs to its end before the next episode starts. The app tells the core where they went (`went_to`), since choosing the intro and skipping the recap before it lead to the same place. Nothing moves by itself while the video is paused or someone is seeking.

**MKV files with packed tracks.** MKVToolNix packs picture subtitles with zlib unless told not to, and Media3 refuses the whole file for it. `PackedTracks.kt` unpacks them. A subtitle that can't be unpacked is left out; for picture or sound the player falls back as with any file it can't play. A survey of 947 files opened 837 before and 926 now. Opening isn't playing: the phone still needs a decoder for the picture (§25). Of the other 21, 18 are raw Blu-ray streams (see §28), two are damaged, and one has 183 MB of attachments before the film and starts very late.

**Card size** counts everywhere, not only on Home. Phones start at 130 %, TVs and the desktop at 100 %.

**Settings** are in groups. Home's rows are dragged by a handle. With a remote, press the handle, move with up and down, and press again; the row says so meanwhile.

**What is loaded early:** pictures one screen ahead in every list of titles, episodes and people, the next Spotlight picture, the seek pictures for the next half minute, and with the start of a video its marks, its chapters and which episode comes next. That episode's video isn't, and starts after about two seconds. Loading it would open a second play session on the server, often for nothing.

## 28. Raw Blu-ray files

`.m2ts` files, and `.ts` files made from them, are what is on the disc. Media3 reads neither their 192-byte packets nor most of their streams. `BluRay.kt` and `DiscPackets.kt` put that around Media3's own reader; other `.ts` files still go to that reader alone.

- **Packets.** The four bytes in front of each are left out on the way, and places in the file are converted.
- **Sound.** PCM, Dolby TrueHD with the plain Dolby Digital inside it, DTS and DTS-HD. Dolby Digital Plus for 7.1 comes as two frames, and decoders need both at once.
- **Subtitles.** Picture subtitles (PGS), joined from their packets.
- **Video.** H.264, HEVC and MPEG-2. Many discs have hardly any of the pictures that Media3 looks for to start at, so the video's parameters mark them. Dolby Vision's second layer is left out. VC-1 is read, but few devices have a decoder.
- **Seeking.** There is no list of places, only a clock every tenth of a second, up to 1.3 MB apart in the films below. Media3's search took 5 to 11 requests for each jump and ended up where no picture was yet. The app's own takes 3 to 5, reads less, and ends about a second early, so the picture is there at once.

All 21 such files of a real library open, with every track the server lists. Three of them opened before too, but without their DTS. One is VC-1. Each was played at four or more places with each of its sound tracks, from the network, on emulators. Those can't decode 4K HEVC, so of the two 4K films only the sound and the subtitles were tried. On a disc the picture comes about a second before its sound, so a buffer of 13 MB isn't enough for 4K. The app's smallest is 32 MB.

**Choosing a sound track.** The player lists tracks by what decodes them, and the app took them for the order of the file. A film with tracks for both the device's decoders and the app's own could play another one than chosen. They are in the file's order now.

## 29. The app's own updater

The user asked for it before 0.9.8, the first release with Android, so that nobody has to come back for the second one by hand.

- **Looking.** When the app comes on screen, at most once a day, `crates/crustyfin-ffi/src/update.rs` asks GitHub for the latest release. The request names the app and its version, and nothing about the person or their server. Without an answer the app says nothing and asks at the next start. **Settings → Look for new versions** turns it off; **Check for updates** asks at once and does say what went wrong.
- **Telling.** A card shows the version, its size and the headlines of its changelog, up to eight on a phone and six on a TV. It comes by itself once for each version, and again after a week if that isn't installed. Until then it is behind **Update to …** in Settings.
- **The changelog in brief** is what stands in bold at the start of each entry, by heading. It is in English, as the changelog is. Entries marked "(desktop)" are left out.
- **Downloading.** The APK of the kind that is installed, or the universal one if a release has no other, from GitHub's own hosts over HTTPS only. It has to match the release's `SHA256SUMS.txt`; a release without that, or without an APK, isn't offered. Closing the card doesn't stop the download, and nothing opens by itself then.
- **Installing** is Android's part. It asks each time, and refuses an APK that isn't signed with the same key. Its dialog runs in a task of its own. In the app's task, its **Open** put the new version on top of the installer's pages, and `MainActivity` closed itself as it does for launchers that start it twice.
- **After it** the download is deleted at the next start.

Checked from 0.9.8 to a made-up 0.9.9 with `tools/test-servers/releases.py`, on emulators: a phone with Android 16, and TVs with Android 16 and 7.1, with the remote only. Also a damaged download, no connection, **Not now**, **Cancel** in Android's dialog, closing the card during a download, turning the phone, and all three languages.

**Google Play** doesn't allow apps that update themselves. A build for it has to leave out `REQUEST_INSTALL_PACKAGES`, the card and the two lines in Settings.

## 30. The second round from the phone

After 0.9.8 the user sent a list of nine things.

**The place in a video.** A film of 2 h 25 was left after six minutes, twice, and was in Continue Watching neither time. The server's log had both stops. Jellyfin drops a place in the first 5 % (`MinResumePct`), and an app can't change that for one title, but it can set the place afterwards. So when a stop was heard and the server then has no place, the app sets it: from one minute on, for videos longer than five minutes, up to 90 %. The desktop app still goes by Jellyfin's rule.

What plays is also noted on the device (`store/unfinished.rs`), with each report to the server. Android can end the app without a word, and then the note is still there at the next start. Before Home is loaded the server is told that the title stopped, and where. Home waits three seconds for that at most. It isn't told when it knows better, that is when the title was played or marked as watched elsewhere since, or when the server's place is as far or further. The same goes for a stop that didn't get through. Notes go after 30 days, and with the profile or the server.

**The spotlight** was built from the newest titles, so it was always the same few. Each server now picks 40 unwatched films and shows at random, and the banner is built from those, anew with each refresh, also after half an hour in the background. It is a pager without an end. The pictures stay in place and fade into each other while only the texts move, as far as the finger does. It goes on after 6.5 seconds, as on the desktop, but not under a finger or the focus, nor while it is scrolled away. Its size is the profile's setting that the desktop has too (50 to 100 %).

**Swiping back.** Pages had no background of their own. Two of them at once, as while a finger swipes back, showed through each other. Each has one now. The page follows the finger to the side, and the one behind it moves in a little.

**Show pages.** The episodes waited for the show's details, those for a preview of ten episodes, and all of it for every server with a copy. Now the seasons and the episodes are asked for at the same time as the details, and are shown as they come (`PageArrived`). Only the server of the copy that was opened is waited for. Pages of shows that stay on screen for 0.4 seconds are loaded ahead, two at a time, on a TV that of the title with the focus. Once a page is there, so are the episodes of the seasons next to it. What was loaded in the last five minutes isn't loaded ahead again. A season is 150 to 200 KB, mostly the tracks of each episode's file. Both apps now ask for compressed answers, which makes that about an eighth where the server compresses.

**The player.** Pinching makes the picture up to twice as large, or 1.25 times what fills the screen if that is more. It sticks within 6 % of the two sizes that fit. Only the video is larger, not the subtitles. A finger that is held on the left or right third for 0.65 seconds goes a chapter back or ahead. The other side, within ten seconds of that spot, goes back to exactly where it began. Before that a tap or a swipe is what it always was. A second finger that comes within 0.3 seconds turns a swipe into a pinch, and what the swipe did is taken back.

**Settings.** The user sent another app's lists. Taken from them: a switch for each gesture, how far steps go, remembering the brightness, starting without black bars, chapter marks, for what and how long the skip button shows, skipping credits, and preview pictures also while swiping. They are kept on the device (`player_prefs.rs`), and what a new user gets is what the app did before. Not taken: the settings of mpv, which the Android app doesn't use, and those for downloads, as it has none.

**Servers.** A tap on a server opens what can be changed about it. One with two addresses can be told to use only one of them. That is kept on the device and shown in the list of servers, and an address that was changed since doesn't count.
