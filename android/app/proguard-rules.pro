# Names stay as they are written: the code is open, a stack trace can be read, and the Rust library finds the
# methods of Native by their names. What is not used still goes.
-dontobfuscate

# Called from Kotlin and implemented in android/core. The library calls back what hears how far an upload is.
-keep class dev.nyx.android.link.real.Native { *; }
-keep interface dev.nyx.android.link.real.Native$Progress { *; }
-keepclassmembers class * implements dev.nyx.android.link.real.Native$Progress { boolean goesOn(long); }
