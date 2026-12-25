import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

val repo: File = rootDir.parentFile
val rustAbis = (property("abis") as String).split(",")

/** Desktop and Android are released together, so the version is the root package's. */
val version = Regex("(?m)^version = \"(\\d+)\\.(\\d+)\\.(\\d+)\"")
    .find(repo.resolve("Cargo.toml").readText())!!.groupValues.drop(1).map(String::toInt)

/** The checker's Java half must match the crate in Cargo.lock. */
val verifierVersion = Regex("name = \"rustls-platform-verifier-android\"\\s+version = \"([^\"]+)\"")
    .find(repo.resolve("Cargo.lock").readText())!!.groupValues[1]

/** The only servers test builds may reach: tools/test-servers, from an emulator or over adb reverse. */
val testServers = listOf("10.0.2.2", "127.0.0.1").flatMap { host ->
    listOf(8097, 8098, 8099, 18096, 18097).map { "http://$host:$it" } + listOf(8443, 8444, 8445).map { "https://$host:$it" }
}

/** Where they look for new versions: tools/test-servers/releases.py, over adb reverse. */
val testReleases = "http://127.0.0.1:8099/releases/latest"

android {
    namespace = "io.github.denindavis01.crustyfin"
    compileSdk { version = release(37) { minorApiLevel = 2 } }
    ndkVersion = "28.2.13676358"
    defaultConfig {
        applicationId = "io.github.denindavis01.crustyfin"
        minSdk = 25
        targetSdk = 36
        val (major, minor, patch) = version
        check(minor < 100 && patch < 100) { "The version code has no room for $major.$minor.$patch" }
        // Each APK of a release needs its own code. 0 is the one for every processor; 9 is kept for Google Play.
        val part = mapOf("armeabi-v7a" to 1, "x86_64" to 2, "arm64-v8a" to 3)[rustAbis.singleOrNull()] ?: 0
        versionCode = (major * 10_000 + minor * 100 + patch) * 10 + part
        versionName = version.joinToString(".")
        ndk { abiFilters += rustAbis }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        buildConfigField("String", "TEST_SERVERS", "\"\"")
        buildConfigField("String", "TEST_RELEASES", "\"\"")
    }
    // Only a release has the key: see docs/android/RELEASING.md. Without it the APK comes out unsigned.
    val key = System.getenv("CRUSTYFIN_KEYSTORE")
    if (key != null) {
        signingConfigs.create("release") {
            storeFile = File(key)
            storePassword = System.getenv("CRUSTYFIN_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("CRUSTYFIN_KEY_ALIAS")
            keyPassword = System.getenv("CRUSTYFIN_KEY_PASSWORD")
        }
    }
    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
            buildConfigField("String", "TEST_SERVERS", "\"${testServers.joinToString(",")}\"")
            buildConfigField("String", "TEST_RELEASES", "\"$testReleases\"")
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release")
        }
        // The release build as testing sees it: only the test servers, signed with the debug key.
        create("sandbox") {
            initWith(getByName("release"))
            applicationIdSuffix = ".sandbox"
            signingConfig = signingConfigs.getByName("debug")
            buildConfigField("String", "TEST_SERVERS", "\"${testServers.joinToString(",")}\"")
            buildConfigField("String", "TEST_RELEASES", "\"$testReleases\"")
        }
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    testOptions { unitTests.isReturnDefaultValues = true }
    // Sound decoders that many phones lack.
    sourceSets.getByName("main") {
        java.directories += "../ffmpeg/java"
        assets.directories += "../ffmpeg/assets"
        jniLibs.directories += "../ffmpeg/libs"
    }
    // The fake core.
    listOf("test", "androidTest").forEach { sourceSets.getByName(it).kotlin.directories += "src/sharedTest/kotlin" }
    // Above all for calls that the oldest Android doesn't have, also in what UniFFI generates.
    lint {
        checkGeneratedSources = true
        checkReleaseBuilds = false
        // Many home servers have no certificate, or one of their own. And nothing is backed up.
        disable += listOf("InsecureBaseConfiguration", "AcceptsUserCertificates", "DataExtractionRules")
    }
    packaging { resources.excludes += listOf("META-INF/{AL2.0,LGPL2.1}", "META-INF/versions/9/**") }
}

/** Builds crustyfin-ffi for each processor and writes its Kotlin half. */
abstract class CargoBuild @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:Internal abstract val workspace: DirectoryProperty
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:Input abstract val abis: ListProperty<String>
    @get:Input abstract val profile: Property<String>
    @get:Input abstract val ndk: Property<String>
    @get:OutputDirectory abstract val jniLibs: DirectoryProperty
    @get:OutputDirectory abstract val bindings: DirectoryProperty

    @TaskAction
    fun build() {
        val dir = workspace.get().asFile
        jniLibs.get().asFile.deleteRecursively()
        exec.exec {
            workingDir = dir
            environment("ANDROID_NDK_HOME", ndk.get())
            commandLine(
                listOf("cargo", "ndk") + abis.get().flatMap { listOf("-t", it) } +
                    listOf("-P", "25", "-o", jniLibs.get().asFile.path) +
                    listOf("build", "--locked", "--profile", profile.get(), "-p", "crustyfin-ffi", "--lib")
            )
        }
        // The Kotlin half is read from a library that still has its symbols: cargo's own output.
        val target = mapOf(
            "arm64-v8a" to "aarch64-linux-android",
            "armeabi-v7a" to "armv7-linux-androideabi",
            "x86_64" to "x86_64-linux-android",
            "x86" to "i686-linux-android",
        ).getValue(abis.get().first())
        val folder = if (profile.get() == "dev") "debug" else profile.get()
        bindings.get().asFile.deleteRecursively()
        exec.exec {
            workingDir = dir
            commandLine(
                "cargo", "run", "--quiet", "--locked", "-p", "crustyfin-ffi", "--features", "bindgen",
                "--bin", "uniffi-bindgen", "--", "generate", "--library", "target/$target/$folder/libcrustyfin_ffi.so",
                "--language", "kotlin", "--no-format", "--out-dir", bindings.get().asFile.path,
            )
        }
    }
}

// Not in the repository, like every other built library.
val soundDecoders = rustAbis.map { rootDir.resolve("ffmpeg/libs/$it/libffmpegJNI.so") }
tasks.named("preBuild") {
    val needed = soundDecoders
    doFirst {
        val missing = needed.filterNot(File::exists).map { it.parentFile.name }
        check(missing.isEmpty()) { "No sound decoders for ${missing.joinToString()}. Run once: bash android/ffmpeg/build.sh ${missing.joinToString(" ")}" }
    }
}

androidComponents {
    onVariants { variant ->
        val task = tasks.register<CargoBuild>("cargoBuild${variant.name.replaceFirstChar(Char::uppercase)}") {
            workspace.set(repo)
            sources.from(repo.resolve("Cargo.toml"), repo.resolve("Cargo.lock"), fileTree(repo.resolve("crates")))
            abis.set(rustAbis)
            profile.set(if (variant.buildType == "debug") "dev" else "android-release")
            ndk.set(sdkComponents.ndkDirectory.map { it.asFile.path })
        }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(task, CargoBuild::jniLibs)
        variant.sources.kotlin?.addGeneratedSourceDirectory(task, CargoBuild::bindings)
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.navigation:navigation-compose:2.10.2")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-core:1.11.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("io.coil-kt.coil3:coil-compose:3.7.0")
    implementation("io.coil-kt.coil3:coil-network-okhttp:3.7.0")
    implementation("com.squareup.okhttp3:okhttp:5.5.1")
    listOf("exoplayer", "exoplayer-hls", "datasource-okhttp", "session", "ui").forEach {
        implementation("androidx.media3:media3-$it:1.11.2")
    }
    // Only for the notes in android/ffmpeg/java.
    compileOnly("org.checkerframework:checker-qual:4.5.0")
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    implementation("org.rustls:rustls-platform-verifier:$verifierVersion")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.11.0")
    androidTestImplementation(platform("androidx.compose:compose-bom:2026.12.00"))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test:runner:1.7.0")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
