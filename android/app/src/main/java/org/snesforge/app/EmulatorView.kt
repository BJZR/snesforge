package org.snesforge.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.util.AttributeSet
import android.view.SurfaceHolder
import android.view.SurfaceView

/**
 * Software-rendered emulator surface.
 *
 * The Rust core writes 32-bit ARGB pixels into an IntArray. A dedicated thread
 * runs frames at 60 Hz, converts the buffer into a bitmap and blits it to the
 * surface, letterboxing the 256x224 picture to a 4:3 display area. SurfaceView
 * keeps the render thread off the UI thread without requiring a GL context.
 */
class EmulatorView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null
) : SurfaceView(context, attrs), SurfaceHolder.Callback {

    private val pixels = IntArray(WIDTH * HEIGHT)
    private val bitmap = Bitmap.createBitmap(WIDTH, HEIGHT, Bitmap.Config.ARGB_8888)
    private val sourceRect = Rect(0, 0, WIDTH, HEIGHT)
    private val destinationRect = Rect()
    private val paint = Paint(Paint.FILTER_BITMAP_FLAG)

    @Volatile
    private var running = false

    private var renderThread: Thread? = null

    init {
        holder.addCallback(this)
        isFocusable = true
        isFocusableInTouchMode = true
        keepScreenOn = true
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        start()
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        updateDestination(width, height)
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        stop()
    }

    fun start() {
        if (running || !SnesForgeNative.isAvailable) return
        running = true
        renderThread = Thread(::renderLoop, "snesforge-render").apply { start() }
    }

    fun stop() {
        running = false
        val thread = renderThread
        renderThread = null
        if (thread != null && thread !== Thread.currentThread()) {
            try {
                thread.join(500)
            } catch (interrupted: InterruptedException) {
                Thread.currentThread().interrupt()
            }
        }
    }

    private fun renderLoop() {
        var nextFrame = System.nanoTime()
        while (running) {
            val produced = SnesForgeNative.nativeRunFrame(pixels)
            if (produced) drawFrame()

            nextFrame += FRAME_NANOS
            val sleepNanos = nextFrame - System.nanoTime()
            if (sleepNanos > 0) {
                try {
                    Thread.sleep(sleepNanos / 1_000_000L, (sleepNanos % 1_000_000L).toInt())
                } catch (interrupted: InterruptedException) {
                    Thread.currentThread().interrupt()
                    return
                }
            } else {
                nextFrame = System.nanoTime()
            }
        }
    }

    private fun drawFrame() {
        val surface = holder.surface
        if (!surface.isValid) return

        bitmap.setPixels(pixels, 0, WIDTH, 0, 0, WIDTH, HEIGHT)
        val canvas: Canvas = holder.lockCanvas() ?: return
        try {
            canvas.drawColor(Color.BLACK)
            updateDestination(canvas.width, canvas.height)
            canvas.drawBitmap(bitmap, sourceRect, destinationRect, paint)
        } finally {
            holder.unlockCanvasAndPost(canvas)
        }
    }

    private fun updateDestination(width: Int, height: Int) {
        if (width <= 0 || height <= 0) return
        val targetAspect = 4f / 3f
        var drawWidth = width
        var drawHeight = (width / targetAspect).toInt()
        if (drawHeight > height) {
            drawHeight = height
            drawWidth = (height * targetAspect).toInt()
        }
        val left = (width - drawWidth) / 2
        val top = (height - drawHeight) / 2
        destinationRect.set(left, top, left + drawWidth, top + drawHeight)
    }

    private companion object {
        const val WIDTH = 256
        const val HEIGHT = 224
        const val FRAME_NANOS = 1_000_000_000L / 60L
    }
}
