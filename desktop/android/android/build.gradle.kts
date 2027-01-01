// The palantarr app's Android library: included in the generated project
// by tauri-build, beside Tauri's own (`:tauri-android`).
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

// rustls-platform-verifier's Kotlin half, at the version of its
// `rustls-platform-verifier-android` crate in Cargo.lock: the two must match
// (the crate's README, "Gradle Setup").
abstract class RustlsVersion : ValueSource<String, RustlsVersion.Params> {
    interface Params : ValueSourceParameters {
        val lockFile: RegularFileProperty
    }

    override fun obtain(): String {
        val lines = parameters.lockFile.get().asFile.readLines()
        val at = lines.indexOfFirst { it.trim() == "name = \"rustls-platform-verifier-android\"" }
        return lines.drop(at + 1).firstOrNull { it.trimStart().startsWith("version = ") }
            ?.substringAfter('"')?.substringBefore('"')
            ?.takeIf { at >= 0 && it.isNotEmpty() }
            ?: error("rustls-platform-verifier-android isn't in Cargo.lock")
    }
}

val rustlsVersion = providers.of(RustlsVersion::class.java) {
    parameters.lockFile.set(layout.projectDirectory.file("../../../Cargo.lock"))
}

// The verifier's own Maven archive. Gradle resolves the app's dependencies,
// this library's among them, with the app's repositories: so it's every
// project's, for its group only.
rootProject.allprojects {
    repositories {
        maven {
            url = uri("https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/")
            content { includeGroup("org.rustls") }
        }
    }
}

android {
    namespace = "io.github.palantarr.android"
    compileSdk = 37

    defaultConfig {
        minSdk = 24
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

dependencies {
    // The activity Tauri's plugin events give, at Tauri's version.
    implementation("androidx.appcompat:appcompat:1.6.0")
    implementation("androidx.core:core-ktx:1.13.1")
    // What the page plays, handed over (MediaControls.kt): at wry's version.
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("org.rustls:rustls-platform-verifier:${rustlsVersion.get()}")
    implementation(project(":tauri-android"))
}
