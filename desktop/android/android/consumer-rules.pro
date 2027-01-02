# The verifier's Kotlin half is only called over JNI.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
-keep class io.github.palantarr.android.ServingService { *; }
# Rust answers it by name (src/certificates.rs).
-keep class io.github.palantarr.android.Certificates { *; }
