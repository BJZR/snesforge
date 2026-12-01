package org.snesforge.app

/**
 * JNI entry points for the Rust emulation core.
 *
 * The native library is produced by cargo-ndk from android/jni and packaged as
 * libsnesforge.so. Keep these declarations in sync with the exported symbols in
 * android/jni/src/lib.rs; the class and package names are part of the JNI
 * symbol name.
 */
object SnesForgeNative {

    val isAvailable: Boolean = try {
        System.loadLibrary("snesforge")
        true
    } catch (error: UnsatisfiedLinkError) {
        false
    }

    external fun nativeInit()

    external fun nativeLoadRom(rom: ByteArray, name: String): Boolean

    external fun nativeRunFrame(frame: IntArray): Boolean

    external fun nativeSetButton(button: Int, pressed: Boolean)

    external fun nativeSaveState(): ByteArray?

    external fun nativeLoadState(state: ByteArray): Boolean

    external fun nativeReset()

    /** Button ids follow the SNES controller order and match the web player. */
    object Button {
        const val B = 0
        const val Y = 1
        const val SELECT = 2
        const val START = 3
        const val UP = 4
        const val DOWN = 5
        const val LEFT = 6
        const val RIGHT = 7
        const val A = 8
        const val X = 9
        const val L = 10
        const val R = 11
        const val COUNT = 12
    }
}
