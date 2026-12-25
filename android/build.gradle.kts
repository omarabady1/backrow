import com.android.build.api.dsl.ApplicationExtension

buildscript {
    dependencies {
        // The Kotlin the Android plugin uses, the same as the Compose compiler's.
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.4.21")
    }
}

plugins {
    id("com.android.application") version "9.5.3" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.4.21" apply false
}

/** `-Pabis=arm64-v8a` for phones only. */
val abis = (findProperty("abis") as String? ?: "arm64-v8a,x86_64").split(",")

/** From gradle.properties, or `-PbackrowVersion=0.2.0`. */
val appVersion = findProperty("backrowVersion") as String

/** `-Preal` for the app that's released. It comes out unsigned: only "Release Android" has its key. */
val real = hasProperty("real")

subprojects {
    plugins.withId("com.android.application") {
        configure<ApplicationExtension> {
            compileSdk { version = release(37) { minorApiLevel = 2 } }
            defaultConfig {
                minSdk = 26
                targetSdk = 36
                applicationId = if (real) "app.backrow" else "app.backrow.test"
                manifestPlaceholders["label"] = if (real) "BackRow" else "BackRow test"
                versionName = appVersion
                // 0.2.1 is 2001: Android only updates to a higher one.
                versionCode = appVersion.split(".").fold(0) { all, part -> all * 1000 + part.toInt() }
                ndk { abiFilters += abis }
            }
            // Made for this test app and open to anyone: it only lets a new build replace an
            // older one on the phone.
            signingConfigs.create("test") {
                storeFile = rootProject.file("test-apps.keystore")
                storePassword = "android"
                keyAlias = "test"
                keyPassword = "android"
            }
            buildTypes.getByName("release") {
                signingConfig = signingConfigs.getByName("test").takeUnless { real }
            }
            compileOptions {
                sourceCompatibility = JavaVersion.VERSION_17
                targetCompatibility = JavaVersion.VERSION_17
            }
            sourceSets.getByName("main") {
                kotlin.directories.add(rootProject.file("shared/src").path)
                // From build-rust.sh and build-mpv.sh.
                jniLibs.directories.add(layout.buildDirectory.dir("rust").get().asFile.path)
                jniLibs.directories.add(layout.buildDirectory.dir("mpv").get().asFile.path)
                assets.directories.add(rootProject.file("licenses").path)
                assets.directories.add(rootProject.file("../rust/installer/licenses").path)
                assets.directories.add(layout.buildDirectory.dir("licenses").get().asFile.path)
            }
        }
    }
}
