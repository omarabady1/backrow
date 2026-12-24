pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "backrow-android"
// The same small app twice: its screens in Kotlin, and its screens in Rust.
include(":compose", ":rune")
project(":rune").projectDir = file("rune/app")
