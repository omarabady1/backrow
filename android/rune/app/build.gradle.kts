plugins { id("com.android.application") }

android {
    namespace = "app.backrow.rune"
    defaultConfig { applicationId = "app.backrow.test.rune" }
    sourceSets.getByName("main") {
        // Rune's own Android part, from the commit Cargo.toml names. build-rust.sh puts it here.
        kotlin.directories.add(layout.buildDirectory.dir("rune-host").get().asFile.path)
    }
}
