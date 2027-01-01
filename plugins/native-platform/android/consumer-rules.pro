# Only called from Rust, so the shrinker can't see that it's used.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
-keep class viewonce.platform.Native { *; }
-keep class viewonce.platform.Phone { *; }
