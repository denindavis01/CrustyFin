plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

val rustRoot = rootDir.parentFile?.parentFile ?: error("CrustyFin Rust root not found")
val jniLibsDir = layout.projectDirectory.dir("src/main/jniLibs")
val releaseStoreFile = providers.environmentVariable("CRUSTYFIN_RELEASE_STORE_FILE").orNull
val releaseStorePassword = providers.environmentVariable("CRUSTYFIN_RELEASE_STORE_PASSWORD").orNull
val releaseKeyAlias = providers.environmentVariable("CRUSTYFIN_RELEASE_KEY_ALIAS").orNull
val releaseKeyPassword = providers.environmentVariable("CRUSTYFIN_RELEASE_KEY_PASSWORD").orNull
val hasReleaseSigning = listOf(releaseStoreFile, releaseStorePassword, releaseKeyAlias, releaseKeyPassword).all { !it.isNullOrBlank() }

android {
    namespace = "com.crustyfin.mobile"
    compileSdk {
        version = release(37) {
            minorApiLevel = 1
        }
    }

    defaultConfig {
        applicationId = "com.crustyfin.mobile"
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = "1.2.0"
    }

    signingConfigs {
        if (hasReleaseSigning) {
            create("release") {
                storeFile = file(releaseStoreFile!!)
                storePassword = releaseStorePassword!!
                keyAlias = releaseKeyAlias!!
                keyPassword = releaseKeyPassword!!
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            if (hasReleaseSigning) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
        debug {
            applicationIdSuffix = ".debug"
        }
    }

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        resources.excludes += setOf("META-INF/DEPENDENCIES", "META-INF/LICENSE", "META-INF/LICENSE.txt", "META-INF/NOTICE", "META-INF/NOTICE.txt")
    }
}

tasks.register("buildRustMobile") {
    group = "build"
    description = "Builds the shared Rust Jellyfin core for Android ABIs"
    inputs.files(
        rustRoot.resolve("Cargo.toml"),
        rustRoot.resolve("Cargo.lock"),
    )
    inputs.dir(rustRoot.resolve("src"))
    outputs.dir(jniLibsDir)

    doLast {
        val process = ProcessBuilder(
            "cargo", "ndk",
            "-t", "arm64-v8a",
            "-t", "armeabi-v7a",
            "-t", "x86_64",
            "--platform", "26",
            "-o", jniLibsDir.asFile.absolutePath,
            "build", "--release", "--locked", "--lib",
        )
            .directory(rustRoot)
            .inheritIO()
            .start()
        if (process.waitFor() != 0) {
            error("Rust Android core build failed")
        }
    }
}

tasks.named("preBuild") {
    dependsOn("buildRustMobile")
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.11.01"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")

    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.13.0")
    implementation("io.coil-kt.coil3:coil-compose:3.6.3")
    implementation("io.coil-kt.coil3:coil-network-okhttp:3.6.3")

    implementation("androidx.media3:media3-exoplayer:1.11.1")
    implementation("androidx.media3:media3-exoplayer-hls:1.11.1")
    implementation("androidx.media3:media3-ui:1.11.1")
    implementation("androidx.media3:media3-common:1.11.1")

    debugImplementation("androidx.compose.ui:ui-tooling")
}
