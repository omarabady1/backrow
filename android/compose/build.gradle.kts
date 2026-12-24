plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "app.backrow.compose"
    defaultConfig { applicationId = "app.backrow.test.compose" }
    buildFeatures { compose = true }
    // The Windows app's letters.
    sourceSets.getByName("main") { assets.directories.add(rootProject.file("../rust/fonts").path) }
    buildTypes {
        release {
            // Compose is only as quick as it can be once it's gone through this.
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "keep.pro")
        }
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
}
