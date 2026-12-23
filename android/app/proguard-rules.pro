# Reached only from native code.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
-keep class io.github.denindavis01.crustyfin.NativeInit { *; }
# From Media3's own rules for its FFmpeg decoder.
-keep, includedescriptorclasses class androidx.media3.decoder.ffmpeg.** { native <methods>; }
-keep, includedescriptorclasses class androidx.media3.decoder.ffmpeg.FfmpegAudioDecoder {
    private java.nio.ByteBuffer growOutputBuffer(androidx.media3.decoder.SimpleDecoderOutputBuffer, int);
}
# JNA maps these by reflection.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.Structure { *; }
-dontwarn java.awt.**
