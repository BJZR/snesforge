package org.snesforge.app

import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.WindowManager
import android.widget.Button
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import java.io.File
import java.io.IOException
import java.util.Locale

/**
 * Single-activity frontend.
 *
 * A ROM is chosen through the Storage Access Framework, read into memory and
 * handed to the native core. Video is drawn by [EmulatorView]; gamepad and
 * keyboard events are routed by [GamepadInput]. Save states live in the app's
 * private files directory so no storage permission is needed.
 */
class MainActivity : AppCompatActivity() {

    private lateinit var emulatorView: EmulatorView
    private lateinit var statusText: TextView

    @Volatile
    private var romLoaded = false

    private var romName = "game"

    private val input = GamepadInput { id, down ->
        if (SnesForgeNative.isAvailable) {
            SnesForgeNative.nativeSetButton(id, down)
        }
    }

    private val openRom = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri?.let { loadRom(it) }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        WindowCompat.setDecorFitsSystemWindows(window, false)
        WindowInsetsControllerCompat(window, window.decorView).apply {
            hide(WindowInsetsCompat.Type.systemBars())
            systemBarsBehavior =
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        }
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)

        setContentView(R.layout.activity_main)

        emulatorView = findViewById(R.id.emulator_view)
        statusText = findViewById(R.id.status_text)

        findViewById<Button>(R.id.open_rom).setOnClickListener {
            openRom.launch(arrayOf("*/*"))
        }
        findViewById<Button>(R.id.save_state).setOnClickListener { saveState() }
        findViewById<Button>(R.id.load_state).setOnClickListener { loadState() }

        if (SnesForgeNative.isAvailable) {
            SnesForgeNative.nativeInit()
            setStatus(getString(R.string.status_ready))
        } else {
            setStatus(getString(R.string.status_no_native))
        }
    }

    override fun onResume() {
        super.onResume()
        if (SnesForgeNative.isAvailable) emulatorView.start()
    }

    override fun onPause() {
        emulatorView.stop()
        input.releaseAll()
        super.onPause()
    }

    override fun onDestroy() {
        emulatorView.stop()
        super.onDestroy()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus) input.releaseAll()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (input.handleKeyEvent(event)) return true
        return super.dispatchKeyEvent(event)
    }

    override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
        if (input.handleMotionEvent(event)) return true
        return super.dispatchGenericMotionEvent(event)
    }

    private fun loadRom(uri: Uri) {
        if (!SnesForgeNative.isAvailable) {
            setStatus(getString(R.string.status_no_native))
            return
        }

        val name = displayName(uri)
        val lower = name.lowercase(Locale.ROOT)
        if (!lower.endsWith(".sfc") && !lower.endsWith(".smc")) {
            setStatus(getString(R.string.status_not_rom))
            return
        }

        setStatus(getString(R.string.status_loading, name))

        Thread({
            try {
                val bytes = contentResolver.openInputStream(uri)?.use { it.readBytes() }
                    ?: throw IOException("empty input stream")

                if (bytes.size < MIN_ROM_SIZE) {
                    postStatus(getString(R.string.status_rom_too_small))
                } else if (bytes.size > MAX_ROM_SIZE) {
                    postStatus(getString(R.string.status_rom_too_large))
                } else {
                    val loaded = SnesForgeNative.nativeLoadRom(bytes, name)
                    runOnUiThread {
                        if (loaded) {
                            romName = name
                            romLoaded = true
                            setStatus(
                                getString(R.string.status_loaded, name, bytes.size / 1024)
                            )
                            emulatorView.start()
                            emulatorView.requestFocus()
                        } else {
                            setStatus(getString(R.string.status_rejected, name))
                        }
                    }
                }
            } catch (error: Exception) {
                postStatus(
                    getString(
                        R.string.status_load_failed,
                        error.message ?: getString(R.string.unknown_error)
                    )
                )
            }
        }, "snesforge-rom-loader").start()
    }

    private fun saveState() {
        if (!SnesForgeNative.isAvailable) return
        if (!romLoaded) {
            setStatus(getString(R.string.status_no_rom))
            return
        }

        try {
            val bytes = SnesForgeNative.nativeSaveState()
            if (bytes == null || bytes.isEmpty()) {
                setStatus(getString(R.string.status_state_empty))
                return
            }
            val file = stateFile()
            file.writeBytes(bytes)
            setStatus(getString(R.string.status_state_saved, file.name))
        } catch (error: Exception) {
            setStatus(
                getString(
                    R.string.status_state_save_failed,
                    error.message ?: getString(R.string.unknown_error)
                )
            )
        }
    }

    private fun loadState() {
        if (!SnesForgeNative.isAvailable) return
        if (!romLoaded) {
            setStatus(getString(R.string.status_no_rom))
            return
        }

        val file = stateFile()
        if (!file.isFile) {
            setStatus(getString(R.string.status_state_missing, file.name))
            return
        }

        try {
            val loaded = SnesForgeNative.nativeLoadState(file.readBytes())
            setStatus(
                if (loaded) {
                    getString(R.string.status_state_loaded, file.name)
                } else {
                    getString(R.string.status_state_invalid, file.name)
                }
            )
        } catch (error: Exception) {
            setStatus(
                getString(
                    R.string.status_state_load_failed,
                    error.message ?: getString(R.string.unknown_error)
                )
            )
        }
    }

    private fun stateFile(): File {
        val base = romName
            .substringBeforeLast('.')
            .ifBlank { "game" }
            .replace(Regex("[^A-Za-z0-9._-]"), "_")
        val directory = File(filesDir, "states")
        if (!directory.isDirectory && !directory.mkdirs()) {
            throw IOException("could not create the state directory")
        }
        return File(directory, "$base.state")
    }

    private fun displayName(uri: Uri): String {
        try {
            contentResolver.query(
                uri,
                arrayOf(OpenableColumns.DISPLAY_NAME),
                null,
                null,
                null
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (index >= 0) {
                        val value = cursor.getString(index)
                        if (!value.isNullOrBlank()) return value
                    }
                }
            }
        } catch (error: Exception) {
            // Fall back to the path segment below.
        }
        return uri.lastPathSegment ?: "rom.sfc"
    }

    private fun postStatus(message: String) {
        runOnUiThread {
            if (!isFinishing && !isDestroyed) setStatus(message)
        }
    }

    private fun setStatus(message: String) {
        statusText.text = message
    }

    private companion object {
        const val MIN_ROM_SIZE = 0x8000
        const val MAX_ROM_SIZE = 16 * 1024 * 1024
    }
}
