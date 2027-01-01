# The verifier's Kotlin half is only called over JNI.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
-keep class io.github.palantarr.android.ServingService { *; }
