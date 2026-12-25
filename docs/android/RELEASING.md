# Releasing the Android app

Desktop and Android share one version and one GitHub release. Until you finish the steps under "Once", a version tag releases the desktop apps only, as before.

## Once

**1. Make the signing key.** Every update must be signed with this same key. If you lose it, people have to uninstall the app before they can install a new version, and they lose their sign-in.

```
keytool -genkeypair -keystore crustyfin-release.jks -storetype PKCS12 -alias crustyfin -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=CrustyFin"
```

`keytool` comes with Java. It asks for a password, which is the key's password too. Keep the file **outside the repository**, with a second copy and the password in a safe place.

**2. Add the secrets.** On GitHub, under **Settings → Secrets and variables → Actions → Secrets**:

| Secret | Value |
|---|---|
| `ANDROID_KEYSTORE_BASE64` | the key file as text: `base64 -w0 crustyfin-release.jks` (on a Mac: `base64 -i crustyfin-release.jks`) |
| `ANDROID_KEYSTORE_PASSWORD` | the password |
| `ANDROID_KEY_ALIAS` | `crustyfin` |
| `ANDROID_KEY_PASSWORD` | the same password |

**3. Do a dry run.** Under **Actions → Build & Release → Run workflow**, pick `main` and tick **signed_dry_run**. It builds and checks the signed APKs and publishes nothing. They're at the bottom of the run's page, in `CrustyFin-android`. The app ID can't change once people have the app, so this is the last moment for that (`applicationId` in `android/app/build.gradle.kts`).

**4. Register the app with Google.** Google now checks who makes an app, also for apps outside the Play Store. Since 30 September 2026 this applies in Brazil, Indonesia, Singapore and Thailand, for apps from the stores that take part. The rest of the world follows in 2027. A free account for hobbyists covers up to 50 devices; a public release needs the full one. See [Android developer verification](https://developer.android.com/developer-verification).

**5. Switch it on.** Under **Settings → Secrets and variables → Actions → Variables**, add `ANDROID_RELEASES` with the value `true`. From then on, a version tag also releases the Android apps, and stops if they can't be built or signed.

## Every release

Nothing extra. Change the version in `Cargo.toml`, write the changelog and push the tag. The minor and patch numbers must stay below 100.

The app offers the new version to everyone who has an older one, within a day. Its card shows what each changelog entry has in bold at the start, so keep that short and clear on its own. Entries that aren't for Android get "(desktop)" after the bold part, and the app leaves them out:

```
- **Tray icon** (desktop): CrustyFin can stay next to the clock.
```

The app looks for the APKs by the names below and needs them in `SHA256SUMS.txt`, which the workflow takes care of. To see the card before a release, use `tools/test-servers/releases.py`.

| File | For | Version code ends in |
|---|---|---|
| `CrustyFin-<version>-android-arm64-v8a.apk` | most phones, newer TVs | 3 |
| `CrustyFin-<version>-android-armeabi-v7a.apk` | many TV boxes and sticks | 1 |
| `CrustyFin-<version>-android-universal.apk` | everything, and the largest | 0 |

Someone who has the arm64 APK can't install the universal APK of the same version over it, because Android takes that for an older one. The next version works either way.

## Google Play

Google Play doesn't allow apps that update themselves. Before the app goes there, that build needs to leave out the updater and `REQUEST_INSTALL_PACKAGES`.

## On your own computer

`python .github/scripts/android_release.py` builds the same three APKs into `dist/android` and checks them. Run `bash android/ffmpeg/build.sh` once before it. Its header lists what it needs.
