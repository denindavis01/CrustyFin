# Reached only from native code.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
-keep class io.github.denindavis01.crustyfin.NativeInit { *; }
# JNA maps these by reflection.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.Structure { *; }
-dontwarn java.awt.**
