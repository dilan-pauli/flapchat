import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

/**
 * Who this build says it is. Never written in the source: each value comes from an environment
 * variable, then app.local.properties (git-ignored), then the neutral app.example.properties.
 */
val identityFiles = listOf("app.local.properties", "app.example.properties").map { name ->
    val file = rootProject.layout.projectDirectory.file("../../../$name")
    Properties().apply { providers.fileContents(file).asText.orNull?.reader()?.use { load(it) } }
}

fun identity(key: String): String =
    providers.environmentVariable(key).orNull?.takeIf { it.isNotBlank() }
        ?: identityFiles.firstNotNullOfOrNull { it.getProperty(key)?.trim()?.takeIf(String::isNotEmpty) }
        ?: error("$key is not set")

val appId = identity("APP_ID")
val appWebsite = identity("APP_WEBSITE")
/**
 * OAuth servers only accept a return link whose scheme is the website's host, reversed.
 * It's derived rather than set, so the two can't drift apart.
 */
val returnScheme = run {
    val host = Regex("^https://([a-z0-9.-]+)").find(appWebsite)?.groupValues?.get(1)
        ?: error("APP_WEBSITE must be an https:// address in lower case")
    val prefix = host.split('.').reversed().joinToString(".")
    require(appId.replace('_', '-').startsWith("$prefix.")) {
        "APP_ID must start with the website's reversed host, like ${prefix.replace('-', '_')}.client"
    }
    "$prefix.${appId.substringAfterLast('.').replace('_', '-').lowercase()}"
}

android {
    compileSdk = 37
    namespace = "example.viewonce.client"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = appId
        manifestPlaceholders["appName"] = identity("APP_NAME")
        manifestPlaceholders["appWebsite"] = appWebsite
        manifestPlaceholders["returnScheme"] = returnScheme
        manifestPlaceholders["pushRelay"] = identity("PUSH_RELAY")
        manifestPlaceholders["googleRelay"] = identity("GOOGLE_RELAY")
        manifestPlaceholders["googleRelayKey"] = identity("GOOGLE_RELAY_KEY")
        minSdk = 24
        targetSdk = 37
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    signingConfigs {
        // Shared on purpose, so builds from any machine install over each other. Replacing the app
        // instead would wipe its encryption keys.
        create("testing") {
            storeFile = rootProject.file("testing.keystore")
            storePassword = "testing"
            keyAlias = "testing"
            keyPassword = "testing"
        }
        // A key of your own, so that nobody else can make an update your phone would accept.
        providers.environmentVariable("SIGNING_KEYSTORE").orNull?.takeIf { it.isNotBlank() }?.let { path ->
            create("private") {
                storeFile = file(path)
                storePassword = System.getenv("SIGNING_PASSWORD")
                keyAlias = System.getenv("SIGNING_ALIAS")
                keyPassword = System.getenv("SIGNING_PASSWORD")
            }
        }
    }
    buildTypes {
        getByName("debug") {
            signingConfig = signingConfigs.getByName("testing")
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {
                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            signingConfig = signingConfigs.findByName("private") ?: signingConfigs.getByName("testing")
            optimization {
               enable = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_11
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))
