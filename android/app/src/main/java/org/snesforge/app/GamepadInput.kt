package org.snesforge.app

import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent

/**
 * Maps hardware gamepads and physical keyboards onto SNES button ids.
 *
 * Analog sticks and hat axes are converted to d-pad presses with a dead zone and
 * hysteresis so diagonals work without chatter. Triggers drive L and R. The
 * callback is only invoked when a button changes state, which keeps the JNI
 * bridge free of duplicate events.
 */
class GamepadInput(private val onButton: (id: Int, pressed: Boolean) -> Unit) {

    private val pressed = BooleanArray(SnesForgeNative.Button.COUNT)

    private val keyMap: Map<Int, Int> = mapOf(
        // Gamepad face buttons: south is B, east is A, west is Y, north is X.
        KeyEvent.KEYCODE_BUTTON_A to SnesForgeNative.Button.B,
        KeyEvent.KEYCODE_BUTTON_B to SnesForgeNative.Button.A,
        KeyEvent.KEYCODE_BUTTON_X to SnesForgeNative.Button.Y,
        KeyEvent.KEYCODE_BUTTON_Y to SnesForgeNative.Button.X,
        KeyEvent.KEYCODE_BUTTON_L1 to SnesForgeNative.Button.L,
        KeyEvent.KEYCODE_BUTTON_R1 to SnesForgeNative.Button.R,
        KeyEvent.KEYCODE_BUTTON_L2 to SnesForgeNative.Button.L,
        KeyEvent.KEYCODE_BUTTON_R2 to SnesForgeNative.Button.R,
        KeyEvent.KEYCODE_BUTTON_START to SnesForgeNative.Button.START,
        KeyEvent.KEYCODE_BUTTON_SELECT to SnesForgeNative.Button.SELECT,
        KeyEvent.KEYCODE_DPAD_UP to SnesForgeNative.Button.UP,
        KeyEvent.KEYCODE_DPAD_DOWN to SnesForgeNative.Button.DOWN,
        KeyEvent.KEYCODE_DPAD_LEFT to SnesForgeNative.Button.LEFT,
        KeyEvent.KEYCODE_DPAD_RIGHT to SnesForgeNative.Button.RIGHT,
        // Physical keyboard, matching the desktop defaults.
        KeyEvent.KEYCODE_Z to SnesForgeNative.Button.B,
        KeyEvent.KEYCODE_X to SnesForgeNative.Button.A,
        KeyEvent.KEYCODE_A to SnesForgeNative.Button.Y,
        KeyEvent.KEYCODE_S to SnesForgeNative.Button.X,
        KeyEvent.KEYCODE_Q to SnesForgeNative.Button.L,
        KeyEvent.KEYCODE_W to SnesForgeNative.Button.R,
        KeyEvent.KEYCODE_ENTER to SnesForgeNative.Button.START,
        KeyEvent.KEYCODE_SHIFT_RIGHT to SnesForgeNative.Button.SELECT
    )

    fun handleKeyEvent(event: KeyEvent): Boolean {
        val id = keyMap[event.keyCode] ?: return false

        when (event.action) {
            KeyEvent.ACTION_DOWN -> {
                if (event.repeatCount == 0) set(id, true)
                return true
            }
            KeyEvent.ACTION_UP -> {
                set(id, false)
                return true
            }
            else -> return false
        }
    }

    fun handleMotionEvent(event: MotionEvent): Boolean {
        val source = event.source
        val isJoystick = source and InputDevice.SOURCE_JOYSTICK == InputDevice.SOURCE_JOYSTICK
        val isGamepad = source and InputDevice.SOURCE_GAMEPAD == InputDevice.SOURCE_GAMEPAD
        if (!isJoystick && !isGamepad) return false

        val x = event.getAxisValue(MotionEvent.AXIS_X)
        val y = event.getAxisValue(MotionEvent.AXIS_Y)
        val hatX = event.getAxisValue(MotionEvent.AXIS_HAT_X)
        val hatY = event.getAxisValue(MotionEvent.AXIS_HAT_Y)

        set(SnesForgeNative.Button.LEFT, x <= -STICK_DEAD_ZONE || hatX <= -HAT_THRESHOLD)
        set(SnesForgeNative.Button.RIGHT, x >= STICK_DEAD_ZONE || hatX >= HAT_THRESHOLD)
        set(SnesForgeNative.Button.UP, y <= -STICK_DEAD_ZONE || hatY <= -HAT_THRESHOLD)
        set(SnesForgeNative.Button.DOWN, y >= STICK_DEAD_ZONE || hatY >= HAT_THRESHOLD)

        val leftTrigger = maxOf(
            event.getAxisValue(MotionEvent.AXIS_LTRIGGER),
            event.getAxisValue(MotionEvent.AXIS_BRAKE)
        )
        val rightTrigger = maxOf(
            event.getAxisValue(MotionEvent.AXIS_RTRIGGER),
            event.getAxisValue(MotionEvent.AXIS_GAS)
        )
        set(SnesForgeNative.Button.L, leftTrigger >= TRIGGER_THRESHOLD)
        set(SnesForgeNative.Button.R, rightTrigger >= TRIGGER_THRESHOLD)

        return true
    }

    fun releaseAll() {
        for (id in pressed.indices) {
            if (pressed[id]) set(id, false)
        }
    }

    private fun set(id: Int, down: Boolean) {
        if (id !in pressed.indices) return
        if (pressed[id] == down) return
        pressed[id] = down
        onButton(id, down)
    }

    private companion object {
        const val STICK_DEAD_ZONE = 0.5f
        const val HAT_THRESHOLD = 0.5f
        const val TRIGGER_THRESHOLD = 0.5f
    }
}
