# Sound decoders

Many phones and TVs have no decoder for Dolby (AC3, E-AC3, TrueHD) and DTS sound. Without one, a film only plays if the server converts its sound. So the app brings its own, from FFmpeg.

The app can't be built without them. Once, and after a change here:

```
bash android/ffmpeg/build.sh
```

It downloads FFmpeg, checks it and builds `libs/<abi>/libffmpegJNI.so` (about 1.2 MB each). On Windows, use Git Bash with a MinGW `gcc` and `make`; there it takes a few minutes.

| What | From | Licence |
|---|---|---|
| `build.sh` | this project | MIT |
| `java/`, `ffmpeg_jni.cc` | the FFmpeg extension of [Media3](https://github.com/androidx/media) 1.11.2, unmodified | Apache 2.0 |
| FFmpeg 6.1.7, only downloaded | [ffmpeg.org](https://ffmpeg.org), unmodified | LGPL 2.1 or later |
| `assets/` | the notice and licence that go into the APK | |

**Updating Media3:** copy `java/` and `ffmpeg_jni.cc` from the same version (`libraries/decoder_ffmpeg`).
**Updating FFmpeg:** change `VERSION` and `SHA256` in `build.sh`, after checking the signature of the download. Don't add `--enable-gpl` or `--enable-nonfree`: the app is under the MIT licence.
