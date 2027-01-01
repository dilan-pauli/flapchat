import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "viewonce.platform"
    compileSdk = 37

    defaultConfig {
        minSdk = 24
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_11
    }
}

/** The Kotlin half of the TLS verifier has to match the Rust half, so take it from Cargo.lock. */
val verifierVersion = providers
    .fileContents(layout.projectDirectory.file("../../../Cargo.lock"))
    .asText
    .map { lock ->
        Regex("name = \"rustls-platform-verifier-android\"\\s+version = \"([^\"]+)\"")
            .find(lock)?.groupValues?.get(1)
            ?: error("rustls-platform-verifier-android is missing from Cargo.lock")
    }

dependencies {
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.browser:browser:1.10.0")
    implementation("androidx.core:core-ktx:1.17.0")
    implementation("org.unifiedpush.android:connector:3.3.6")
    implementation("org.unifiedpush.android:embedded-fcm-distributor:3.1.0")
    implementation("org.rustls:rustls-platform-verifier:${verifierVersion.get()}")
    implementation(project(":tauri-android"))
}
