# Native methods are resolved by name, so the class and its native methods must
# survive R8 shrinking and obfuscation.
-keepclasseswithmembernames,includedescriptorclasses class * {
    native <methods>;
}
-keep class org.snesforge.app.SnesForgeNative { *; }
-keepclassmembers class org.snesforge.app.SnesForgeNative$Button {
    public static final int *;
}

-keepattributes SourceFile,LineNumberTable
-renamesourcefileattribute SourceFile
