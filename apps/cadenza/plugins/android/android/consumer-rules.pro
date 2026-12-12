# MediaBridge's native methods are found by class and method name (JNI), and the plugin class by
# name: neither may be renamed or removed by minification.
-keep class app.cadenza.android.** { *; }

# The wake word: Vosk calls into native code through JNA, which finds classes by name.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class org.vosk.** { *; }
-dontwarn java.awt.**
