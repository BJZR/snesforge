//! JNI bridge for `org.snesforge.app.SnesForgeNative`.
//!
//! The exported symbol names are derived from the Kotlin class and package and
//! must match `android/app/src/main/java/org/snesforge/app/SnesForgeNative.kt`.
//! Every entry point catches panics: unwinding into the JVM is undefined
//! behaviour, so a failing frame is reported as "nothing produced" instead.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard, OnceLock};

use jni::objects::{JByteArray, JIntArray, JObject, JString};
use jni::sys::{jboolean, jbyteArray, jint, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

mod engine;

use engine::{Backend, BUTTONS, FRAMEBUFFER_LEN};

struct Runtime {
    backend: Option<Box<dyn Backend>>,
    /// Reused frame buffer. Stored as `jint` because that is the Java array
    /// element type; it is reinterpreted as `u32` for the core.
    frame: Vec<jint>,
}

static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();

fn runtime() -> MutexGuard<'static, Runtime> {
    RUNTIME
        .get_or_init(|| {
            Mutex::new(Runtime {
                backend: None,
                frame: vec![0; FRAMEBUFFER_LEN],
            })
        })
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Reinterpret the Java `int[]` staging buffer as `u32` pixels.
///
/// `jint` and `u32` are both 32 bits wide and the buffer is zero-initialised,
/// so every bit pattern is a valid `u32`.
fn frame_buffer(frame: &mut [jint]) -> &mut [u32] {
    // SAFETY: `jint` is `i32` and `u32` has the same size and alignment.
    unsafe { std::slice::from_raw_parts_mut(frame.as_mut_ptr() as *mut u32, frame.len()) }
}

/// Copy a Java `byte[]` into a `Vec<u8>`.
fn read_bytes(env: &mut JNIEnv, array: &JByteArray) -> Option<Vec<u8>> {
    let length = env.get_array_length(array).ok()?.max(0) as usize;
    let mut raw = vec![0i8; length];
    env.get_byte_array_region(array, 0, &mut raw).ok()?;
    // SAFETY: `i8` and `u8` have identical size and alignment; all bit patterns
    // are valid for both.
    let bytes = unsafe { std::slice::from_raw_parts(raw.as_ptr() as *const u8, length) };
    Some(bytes.to_vec())
}

#[no_mangle]
pub extern "system" fn Java_org_snesforge_app_SnesForgeNative_nativeInit(
    _env: JNIEnv,
    _this: JObject,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let mut state = runtime();
        state.backend = engine::create();
    }));
}

#[no_mangle]
pub extern "system" fn Java_org_snesforge_app_SnesForgeNative_nativeLoadRom(
    mut env: JNIEnv,
    _this: JObject,
    rom: JByteArray,
    name: JString,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(bytes) = read_bytes(&mut env, &rom) else {
            return JNI_FALSE;
        };
        let label = env
            .get_string(&name)
            .ok()
            .and_then(|value| value.to_str().ok().map(str::to_owned))
            .unwrap_or_else(|| "rom.sfc".to_owned());

        let mut state = runtime();
        let Some(backend) = state.backend.as_mut() else {
            return JNI_FALSE;
        };
        match backend.load_rom(&bytes, &label) {
            Ok(()) => JNI_TRUE,
            Err(_) => JNI_FALSE,
        }
    }))
    .unwrap_or(JNI_FALSE)
}

#[no_mangle]
pub extern "system" fn Java_org_snesforge_app_SnesForgeNative_nativeRunFrame(
    env: JNIEnv,
    _this: JObject,
    framebuffer: JIntArray,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let length = match env.get_array_length(&framebuffer) {
            Ok(length) => length.max(0) as usize,
            Err(_) => return JNI_FALSE,
        };
        if length != FRAMEBUFFER_LEN {
            return JNI_FALSE;
        }

        let mut state = runtime();
        let Runtime { backend, frame } = &mut *state;
        let Some(backend) = backend.as_mut() else {
            return JNI_FALSE;
        };
        if !backend.run_frame(frame_buffer(frame)) {
            return JNI_FALSE;
        }

        if env.set_int_array_region(&framebuffer, 0, frame).is_err() {
            return JNI_FALSE;
        }
        JNI_TRUE
    }))
    .unwrap_or(JNI_FALSE)
}

#[no_mangle]
pub extern "system" fn Java_org_snesforge_app_SnesForgeNative_nativeSetButton(
    _env: JNIEnv,
    _this: JObject,
    button: jint,
    pressed: jboolean,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if button < 0 || button as usize >= BUTTONS {
            return;
        }
        let mut state = runtime();
        if let Some(backend) = state.backend.as_mut() {
            backend.set_button(button as usize, pressed != JNI_FALSE);
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_org_snesforge_app_SnesForgeNative_nativeSaveState(
    env: JNIEnv,
    _this: JObject,
) -> jbyteArray {
    catch_unwind(AssertUnwindSafe(|| {
        let state = {
            let mut state = runtime();
            let Some(backend) = state.backend.as_mut() else {
                return std::ptr::null_mut();
            };
            backend.save_state()
        };

        match state {
            Some(bytes) if !bytes.is_empty() => match env.byte_array_from_slice(&bytes) {
                Ok(array) => array.into_raw(),
                Err(_) => std::ptr::null_mut(),
            },
            _ => std::ptr::null_mut(),
        }
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_org_snesforge_app_SnesForgeNative_nativeLoadState(
    mut env: JNIEnv,
    _this: JObject,
    state: JByteArray,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(bytes) = read_bytes(&mut env, &state) else {
            return JNI_FALSE;
        };
        let mut runtime = runtime();
        let Some(backend) = runtime.backend.as_mut() else {
            return JNI_FALSE;
        };
        if backend.load_state(&bytes) {
            JNI_TRUE
        } else {
            JNI_FALSE
        }
    }))
    .unwrap_or(JNI_FALSE)
}

#[no_mangle]
pub extern "system" fn Java_org_snesforge_app_SnesForgeNative_nativeReset(
    _env: JNIEnv,
    _this: JObject,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let mut state = runtime();
        if let Some(backend) = state.backend.as_mut() {
            backend.reset();
        }
    }));
}
