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

subprojects {
    plugins.withId("com.android.application") {
        configure<ApplicationExtension> {
            compileSdk { version = release(37) { minorApiLevel = 2 } }
            defaultConfig {
                minSdk = 26
                targetSdk = 36
                versionCode = 1
                versionName = "0.1"
                ndk { abiFilters += abis }
            }
            // Made for these test apps and open to anyone: it only lets a new build replace an
            // older one on the phone.
            signingConfigs.create("test") {
                storeFile = rootProject.file("test-apps.keystore")
                storePassword = "android"
                keyAlias = "test"
                keyPassword = "android"
            }
            buildTypes.getByName("release") {
                signingConfig = signingConfigs.getByName("test")
            }
            compileOptions {
                sourceCompatibility = JavaVersion.VERSION_17
                targetCompatibility = JavaVersion.VERSION_17
            }
            androidResources { noCompress += "mkv" }
            // The package's own way into mpv, which the engine doesn't use.
            packaging { jniLibs.excludes += "**/libplayer.so" }
            sourceSets.getByName("main") {
                kotlin.directories.add(rootProject.file("shared/src").path)
                assets.directories.add(rootProject.file("sample").path)
                // From build-rust.sh.
                jniLibs.directories.add(layout.buildDirectory.dir("rust").get().asFile.path)
            }
        }
        dependencies.add("implementation", "dev.jdtech.mpv:libmpv:1.1.0")
    }
}
