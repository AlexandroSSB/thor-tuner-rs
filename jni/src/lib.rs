// Zero-dependency raw JNI bridge exposing thor-core to Android Java shims (libthor_core.so).
// Uses native UTF-16 JNI string slots (163..=166 from OpenJDK jni.h) so Unicode/Spanish chars
// never suffer Modified UTF-8 corruption.
#![allow(clippy::missing_safety_doc)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use thor_core::ipc_client::IpcClient;
use thor_core::{chart, color, filters, gyro, i18n, keys, theme, touchpad, viewmodel};

type JniEnv = *mut *const *const c_void;
type JObject = *mut c_void;
type JString = *mut c_void;
type JIntArray = *mut c_void;
type JFloatArray = *mut c_void;
type JInt = i32;
type JLong = i64;
type JFloat = f32;
type JBoolean = u8;

type NewStringFn = unsafe extern "C" fn(JniEnv, *const u16, JInt) -> JString;
type GetStringLengthFn = unsafe extern "C" fn(JniEnv, JString) -> JInt;
type GetStringCharsFn = unsafe extern "C" fn(JniEnv, JString, *mut JBoolean) -> *const u16;
type ReleaseStringCharsFn = unsafe extern "C" fn(JniEnv, JString, *const u16);
type GetArrayLengthFn = unsafe extern "C" fn(JniEnv, JObject) -> JInt;
type GetIntArrayElemsFn = unsafe extern "C" fn(JniEnv, JIntArray, *mut JBoolean) -> *mut JInt;
type ReleaseIntArrayElemsFn = unsafe extern "C" fn(JniEnv, JIntArray, *mut JInt, JInt);
type GetFloatArrayElemsFn = unsafe extern "C" fn(JniEnv, JFloatArray, *mut JBoolean) -> *mut JFloat;
type ReleaseFloatArrayElemsFn = unsafe extern "C" fn(JniEnv, JFloatArray, *mut JFloat, JInt);

const SLOT_NEW_STRING: usize = 163;
const SLOT_GET_STRING_LENGTH: usize = 164;
const SLOT_GET_STRING_CHARS: usize = 165;
const SLOT_RELEASE_STRING_CHARS: usize = 166;
const SLOT_GET_ARRAY_LENGTH: usize = 171;
const SLOT_GET_INT_ARRAY_ELEMENTS: usize = 187;
const SLOT_GET_FLOAT_ARRAY_ELEMENTS: usize = 189;
const SLOT_RELEASE_INT_ARRAY_ELEMENTS: usize = 195;
const SLOT_RELEASE_FLOAT_ARRAY_ELEMENTS: usize = 197;

unsafe fn jstring_to_string(env: JniEnv, s: JString) -> String {
    if env.is_null() || s.is_null() {
        return String::new();
    }
    let tbl = *env;
    let get_len: GetStringLengthFn = std::mem::transmute(*tbl.add(SLOT_GET_STRING_LENGTH));
    let get_chars: GetStringCharsFn = std::mem::transmute(*tbl.add(SLOT_GET_STRING_CHARS));
    let rel_chars: ReleaseStringCharsFn = std::mem::transmute(*tbl.add(SLOT_RELEASE_STRING_CHARS));
    let len = get_len(env, s);
    if len <= 0 {
        return String::new();
    }
    let ptr = get_chars(env, s, std::ptr::null_mut());
    if ptr.is_null() {
        return String::new();
    }
    let slice = std::slice::from_raw_parts(ptr, len as usize);
    let out = String::from_utf16_lossy(slice);
    rel_chars(env, s, ptr);
    out
}

unsafe fn string_to_jstring(env: JniEnv, s: &str) -> JString {
    if env.is_null() {
        return std::ptr::null_mut();
    }
    let utf16: Vec<u16> = s.encode_utf16().collect();
    let tbl = *env;
    let new_str: NewStringFn = std::mem::transmute(*tbl.add(SLOT_NEW_STRING));
    new_str(env, utf16.as_ptr(), utf16.len() as JInt)
}

static NEXT_CLIENT: AtomicI64 = AtomicI64::new(1);
static CLIENTS: OnceLock<Mutex<HashMap<i64, Arc<IpcClient>>>> = OnceLock::new();
static NEXT_TP: AtomicI64 = AtomicI64::new(1);
static TOUCHPADS: OnceLock<Mutex<HashMap<i64, Mutex<touchpad::TouchpadState>>>> = OnceLock::new();

fn touchpads() -> &'static Mutex<HashMap<i64, Mutex<touchpad::TouchpadState>>> {
    TOUCHPADS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn clients() -> &'static Mutex<HashMap<i64, Arc<IpcClient>>> {
    CLIENTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_client(handle: i64) -> Option<Arc<IpcClient>> {
    clients().lock().ok()?.get(&handle).cloned()
}

// ---- Theme & Heat Color ----

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_accentColor(
    env: JniEnv,
    _cls: JObject,
    name: JString,
) -> JInt {
    let n = jstring_to_string(env, name);
    theme::accent_color(&n) as JInt
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_onAccentColor(
    _env: JniEnv,
    _cls: JObject,
    argb: JInt,
) -> JInt {
    theme::on_accent(argb as u32) as JInt
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_heatColor(
    _env: JniEnv,
    _cls: JObject,
    t: JInt,
    g: JInt,
    o: JInt,
    r: JInt,
) -> JInt {
    theme::heat_color(t, g, o, r) as JInt
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_surfaceColors(
    env: JniEnv,
    _cls: JObject,
    accent_argb: JInt,
    mode: JString,
    out5: JIntArray,
) {
    if env.is_null() || out5.is_null() {
        return;
    }
    let m = jstring_to_string(env, mode);
    let cols = theme::surface_colors(accent_argb as u32, &m);
    let tbl = *env;
    let get_len: GetArrayLengthFn = std::mem::transmute(*tbl.add(SLOT_GET_ARRAY_LENGTH));
    let get_elems: GetIntArrayElemsFn = std::mem::transmute(*tbl.add(SLOT_GET_INT_ARRAY_ELEMENTS));
    let rel_elems: ReleaseIntArrayElemsFn = std::mem::transmute(*tbl.add(SLOT_RELEASE_INT_ARRAY_ELEMENTS));
    if get_len(env, out5) < 5 {
        return;
    }
    let ptr = get_elems(env, out5, std::ptr::null_mut());
    if ptr.is_null() {
        return;
    }
    let slice = std::slice::from_raw_parts_mut(ptr, 5);
    for i in 0..5 {
        slice[i] = cols[i] as JInt;
    }
    rel_elems(env, out5, ptr, 0);
}

// ---- Color Picker Math ----

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_hsvToRgb(
    _env: JniEnv,
    _cls: JObject,
    h: JFloat,
    s: JFloat,
    v: JFloat,
) -> JInt {
    color::hsv_to_rgb(h, s, v) as JInt
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_rgbToHue(
    _env: JniEnv,
    _cls: JObject,
    r: JInt,
    g: JInt,
    b: JInt,
) -> JFloat {
    color::rgb_to_hue(r.clamp(0, 255) as u8, g.clamp(0, 255) as u8, b.clamp(0, 255) as u8)
}

// ---- I18n ----

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_tr(
    env: JniEnv,
    _cls: JObject,
    en: JString,
    es: JBoolean,
) -> JString {
    if es == 0 {
        return en;
    }
    let key = jstring_to_string(env, en);
    let val = i18n::tr_es(&key);
    if val == key {
        en
    } else {
        string_to_jstring(env, val)
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_boundLabel(
    env: JniEnv,
    _cls: JObject,
    b: JString,
    es: JBoolean,
) -> JString {
    let key = jstring_to_string(env, b);
    string_to_jstring(env, i18n::bound_label(&key, es != 0))
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_limitLabel(
    env: JniEnv,
    _cls: JObject,
    c: JInt,
    es: JBoolean,
) -> JString {
    string_to_jstring(env, &i18n::limit_label(c, es != 0))
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_busyLabel(
    env: JniEnv,
    _cls: JObject,
    pct: JInt,
    es: JBoolean,
) -> JString {
    string_to_jstring(env, &i18n::busy_label(pct, es != 0))
}

// ---- Persistent IPC Client ----

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_ipcNew(
    env: JniEnv,
    _cls: JObject,
    token: JString,
) -> JLong {
    let tok = jstring_to_string(env, token);
    let id = NEXT_CLIENT.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut m) = clients().lock() {
        m.insert(id, Arc::new(IpcClient::new(tok)));
    }
    id
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_ipcConnect(
    _env: JniEnv,
    _cls: JObject,
    handle: JLong,
) -> JBoolean {
    match get_client(handle) {
        Some(c) if c.connect() => 1,
        _ => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_ipcServerVer(
    env: JniEnv,
    _cls: JObject,
    handle: JLong,
) -> JString {
    let v = get_client(handle).map(|c| c.server_ver()).unwrap_or_default();
    string_to_jstring(env, &v)
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_ipcCall(
    env: JniEnv,
    _cls: JObject,
    handle: JLong,
    cmd: JString,
) -> JString {
    let Some(c) = get_client(handle) else {
        return std::ptr::null_mut();
    };
    let s = jstring_to_string(env, cmd);
    match c.call(&s) {
        Some(resp) => string_to_jstring(env, &resp),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_ipcClose(
    _env: JniEnv,
    _cls: JObject,
    handle: JLong,
) {
    if let Some(c) = get_client(handle) {
        c.close();
    }
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_ipcFree(
    _env: JniEnv,
    _cls: JObject,
    handle: JLong,
) {
    let removed = clients().lock().ok().and_then(|mut m| m.remove(&handle));
    if let Some(c) = removed {
        c.close();
    }
}

// ---- Phase 2: Gyro, LED/Chart, Filter Tile, KeysIme ----

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_gyroSens(
    env: JniEnv,
    _cls: JObject,
    mode: JString,
) -> JFloat {
    let m = jstring_to_string(env, mode);
    gyro::sens_for_mode(&m)
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_gyroPack(
    _env: JniEnv,
    _cls: JObject,
    yaw: JFloat,
    pitch: JFloat,
    sens: JFloat,
) -> JLong {
    let (rx, ry) = gyro::compute_stick(yaw, pitch, sens);
    ((rx as i64) << 32) | ((ry as u32) as i64)
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_parseLedPair(
    env: JniEnv,
    _cls: JObject,
    s: JString,
) -> JLong {
    let text = jstring_to_string(env, s);
    let (l, r) = chart::parse_led_pair(&text);
    ((l as i64) << 32) | (r as i64)
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_normY(
    _env: JniEnv,
    _cls: JObject,
    val: JFloat,
    lo: JFloat,
    hi: JFloat,
) -> JFloat {
    chart::norm_y(val, lo, hi)
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_filterTile12(
    env: JniEnv,
    _cls: JObject,
    name: JString,
    out_arr: JIntArray,
) -> JInt {
    if env.is_null() || out_arr.is_null() {
        return 0;
    }
    let tbl = *env;
    let get_len: GetArrayLengthFn = std::mem::transmute(*tbl.add(SLOT_GET_ARRAY_LENGTH));
    if get_len(env, out_arr) < 144 {
        return 0;
    }
    let n = jstring_to_string(env, name);
    let get_elems: GetIntArrayElemsFn = std::mem::transmute(*tbl.add(SLOT_GET_INT_ARRAY_ELEMENTS));
    let rel_elems: ReleaseIntArrayElemsFn = std::mem::transmute(*tbl.add(SLOT_RELEASE_INT_ARRAY_ELEMENTS));
    let ptr = get_elems(env, out_arr, std::ptr::null_mut());
    if ptr.is_null() {
        return 0;
    }
    let slice = std::slice::from_raw_parts_mut(ptr, 144);
    let (any, vig) = filters::build_tile_12x12(&n, slice);
    rel_elems(env, out_arr, ptr, 0);
    ((any as i32) << 8) | (vig as i32)
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_enterLabel(
    env: JniEnv,
    _cls: JObject,
    action: JInt,
) -> JString {
    string_to_jstring(env, keys::enter_label(action))
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_keysHitTest(
    env: JniEnv,
    _cls: JObject,
    boxes: JFloatArray,
    n: JInt,
    x: JFloat,
    y: JFloat,
) -> JInt {
    if env.is_null() || boxes.is_null() || n <= 0 {
        return -1;
    }
    let tbl = *env;
    let get_len: GetArrayLengthFn = std::mem::transmute(*tbl.add(SLOT_GET_ARRAY_LENGTH));
    let arr_len = get_len(env, boxes);
    if arr_len < 4 {
        return -1;
    }
    let get_elems: GetFloatArrayElemsFn = std::mem::transmute(*tbl.add(SLOT_GET_FLOAT_ARRAY_ELEMENTS));
    let rel_elems: ReleaseFloatArrayElemsFn = std::mem::transmute(*tbl.add(SLOT_RELEASE_FLOAT_ARRAY_ELEMENTS));
    let ptr = get_elems(env, boxes, std::ptr::null_mut());
    if ptr.is_null() {
        return -1;
    }
    let slice = std::slice::from_raw_parts(ptr, arr_len as usize);
    let res = keys::hit_test(slice, n as usize, x, y);
    rel_elems(env, boxes, ptr, 2); // JNI_ABORT (read-only)
    res
}

// ---- Phase 3: Shared ViewModel (MainActivity & ThorManagerView) ----

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_navStep(
    env: JniEnv,
    _cls: JObject,
    cur: JString,
    dir: JInt,
) -> JString {
    let c = jstring_to_string(env, cur);
    string_to_jstring(env, viewmodel::nav_step(&c, dir))
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_nextPerfMode(
    env: JniEnv,
    _cls: JObject,
    engine_mode: JString,
    perf_style: JString,
    cur: JString,
) -> JString {
    let em = jstring_to_string(env, engine_mode);
    let ps = jstring_to_string(env, perf_style);
    let c = jstring_to_string(env, cur);
    string_to_jstring(env, viewmodel::next_perf_mode(&em, &ps, &c))
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_nextFanProfile(
    env: JniEnv,
    _cls: JObject,
    fan_manual: JInt,
    cur: JString,
) -> JString {
    let c = jstring_to_string(env, cur);
    string_to_jstring(env, viewmodel::next_fan_profile(fan_manual, &c))
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_nextFpsCap(
    _env: JniEnv,
    _cls: JObject,
    cur: JInt,
) -> JInt {
    viewmodel::next_fps_cap(cur)
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_fmtGameLine(
    env: JniEnv,
    _cls: JObject,
    game: JString,
    fps: JFloat,
    target_fps: JInt,
    hz: JInt,
    bound: JString,
    u0: JInt,
    u1: JInt,
    u2: JInt,
    has_util: JBoolean,
    es: JBoolean,
) -> JString {
    let g = jstring_to_string(env, game);
    let b = jstring_to_string(env, bound);
    let out = viewmodel::fmt_game_line(&g, fps, target_fps, hz, &b, u0, u1, u2, has_util != 0, es != 0);
    string_to_jstring(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_fmtMemLine(
    env: JniEnv,
    _cls: JObject,
    ram_u: JLong,
    ram_t: JLong,
    ram_a: JLong,
    swp: JLong,
    psi: JFloat,
    es: JBoolean,
) -> JString {
    string_to_jstring(env, &viewmodel::fmt_mem_line(ram_u, ram_t, ram_a, swp, psi, es != 0))
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_fmtNetLine(
    env: JniEnv,
    _cls: JObject,
    qdisc: JString,
    io_sched: JString,
    free_gb: JFloat,
    es: JBoolean,
) -> JString {
    let q = jstring_to_string(env, qdisc);
    let io = jstring_to_string(env, io_sched);
    string_to_jstring(env, &viewmodel::fmt_net_line(&q, &io, free_gb, es != 0))
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_searchPages(
    env: JniEnv,
    _cls: JObject,
    query: JString,
    es: JBoolean,
) -> JString {
    let q = jstring_to_string(env, query);
    string_to_jstring(env, &viewmodel::search_pages(&q, es != 0))
}

// ---- Pack A: Live Touchpad Bridge ----

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_tpNew(_env: JniEnv, _cls: JObject) -> JLong {
    let id = NEXT_TP.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut m) = touchpads().lock() {
        m.insert(id, Mutex::new(touchpad::TouchpadState::new()));
    }
    id
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_tpEvent(
    env: JniEnv,
    _cls: JObject,
    handle: JLong,
    kind: JInt, // 0=down, 1=move, 2=up
    id: JInt,
    x: JFloat,
    y: JFloat,
    time_ms: JLong,
) -> JString {
    let mut out = String::new();
    if let Ok(m) = touchpads().lock() {
        if let Some(tp_mtx) = m.get(&handle) {
            if let Ok(mut tp) = tp_mtx.lock() {
                let acts = match kind {
                    0 => tp.down(id, x, y, time_ms as u64),
                    1 => tp.mov(id, x, y),
                    _ => tp.up(id, time_ms as u64),
                };
                for a in acts {
                    if !out.is_empty() { out.push(';'); }
                    match a {
                        touchpad::TouchAction::Move(dx, dy) => out.push_str(&format!("m {} {}", dx, dy)),
                        touchpad::TouchAction::Button { left, down } => {
                            out.push_str(&format!("b {} {}", if left { "l" } else { "r" }, if down { 1 } else { 0 }));
                        }
                        touchpad::TouchAction::Wheel { horizontal, steps } => {
                            out.push_str(&format!("w {} {}", if horizontal { "h" } else { "v" }, steps));
                        }
                    }
                }
            }
        }
    }
    string_to_jstring(env, &out)
}

#[no_mangle]
pub unsafe extern "C" fn Java_dev_thortuner_rs_ThorCore_tpFree(
    _env: JniEnv,
    _cls: JObject,
    handle: JLong,
) {
    if let Ok(mut m) = touchpads().lock() {
        m.remove(&handle);
    }
}
