//! The functions of `Native.kt`.

mod manage;

use openaurga_text::t;
use jni::objects::{JByteArray, JByteBuffer, JClass, JObject, JObjectArray, JString};
use jni::sys::{jboolean, jbyteArray, jint, jlong, jobjectArray, jstring};
use jni::JNIEnv;
use openaurga_client::bars::{Area, BarFinder, Luma};
use openaurga_client::discover::{discover, parse_place};
use openaurga_client::input::{InputEvent, Report};
use openaurga_client::link::Link;
use openaurga_client::manage::*;
use openaurga_client::{parse_mac, wake_computer, Options, Target};
use openaurga_mobile::manage::{self as shared, answer, operation};
use openaurga_mobile::session::{Next, Session};
use openaurga_mobile::typing;
use std::collections::HashMap;
use std::net::IpAddr;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the functions that hand over data return instead of a size.
const NOTHING: jlong = 0;
const CLOSED: jlong = -1;
const CHANGED: jlong = -2;
const TOO_LARGE: jlong = -3;

/// Sessions by number. A number that is no longer in here does nothing, whichever thread still uses it.
static SESSIONS: Mutex<Option<HashMap<jlong, Arc<Session>>>> = Mutex::new(None);
static LAST: AtomicI64 = AtomicI64::new(0);
/// There is only one picture at a time.
static BARS: Mutex<Option<BarFinder>> = Mutex::new(None);

fn session(number: jlong) -> Option<Arc<Session>> {
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&number).cloned()
}

fn text(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn new_text(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s).map_or(null_mut(), |s| s.into_raw())
}

fn texts(env: &mut JNIEnv, all: &JObjectArray) -> Vec<String> {
    let count = env.get_array_length(all).unwrap_or(0);
    (0..count).map(|i| env.get_object_array_element(all, i).map(|t| text(env, &t.into())).unwrap_or_default()).collect()
}

fn new_texts(env: &mut JNIEnv, all: &[String]) -> jobjectArray {
    let Ok(array) = env.new_object_array(all.len() as jint, "java/lang/String", JObject::null()) else { return null_mut() };
    for (i, t) in all.iter().enumerate() {
        let Ok(t) = env.new_string(t) else { return null_mut() };
        let _ = env.set_object_array_element(&array, i as jint, &t);
        let _ = env.delete_local_ref(t);
    }
    array.into_raw()
}

fn millis(n: jint) -> Duration {
    Duration::from_millis(n.max(0) as u64)
}

fn options(sound: jboolean, input: jboolean, quality: jint) -> Options {
    Options { sound: sound != 0, input: input != 0, quality: u8::try_from(quality).ok().filter(|q| *q < 4) }
}

/// Defines a function of the Kotlin object `Native`.
macro_rules! native {
    ($name:ident($env:ident $(, $arg:ident: $type:ty)*) $(-> $result:ty)? $body:block) => {
        #[no_mangle]
        pub extern "system" fn $name<'a>(#[allow(unused_mut, unused_variables)] mut $env: JNIEnv<'a>, _: JClass<'a> $(, $arg: $type)*) $(-> $result)? $body
    };
}

// Searches the addresses and networks in `places`, one on each line, and takes some seconds. Each line of the
// result is a device: its address, then its fields, split by tabs.
native!(Java_io_github_yotoprules_openaurga_Native_discover(env, places: JString<'a>) -> jstring {
    let mut targets: Vec<IpAddr> = text(&mut env, &places).lines().filter_map(parse_place).flatten().collect();
    let mut seen = std::collections::HashSet::new();
    targets.retain(|t| seen.insert(*t));
    let found = Link::<()>::open().map(|l| discover(&l, &targets)).unwrap_or_default();
    let clean = |t: &str| t.replace(['\t', '\n', '\r'], " ");
    let lines: Vec<String> = found
        .iter()
        .map(|d| {
            let fields = d.reply.fields.iter().map(|(k, v)| format!("\t{}={}", clean(k), clean(v)));
            format!("{}{}", d.ip, fields.collect::<String>())
        })
        .collect();
    new_text(&mut env, &lines.join("\n"))
});

native!(Java_io_github_yotoprules_openaurga_Native_isPlace(env, place: JString<'a>) -> jboolean {
    parse_place(&text(&mut env, &place)).is_some().into()
});

native!(Java_io_github_yotoprules_openaurga_Native_isMac(env, mac: JString<'a>) -> jboolean {
    parse_mac(&text(&mut env, &mac)).is_some().into()
});

// An empty `mac` stands for the computer whose address is saved in the device. Returns what went wrong, if anything.
native!(Java_io_github_yotoprules_openaurga_Native_wake(env, ip: JString<'a>, id: JString<'a>, mac: JString<'a>) -> jstring {
    let (ip, id, mac) = (text(&mut env, &ip), text(&mut env, &id), text(&mut env, &mac));
    let result = match ip.parse() {
        Ok(ip) => wake_computer(ip, &id, parse_mac(&mac)).map_err(|e| e.to_string()),
        Err(_) => Err(t("its address isn't known").into()),
    };
    result.map_or_else(|e| new_text(&mut env, &e), |()| null_mut())
});

// Does something with the AURGA's own settings, over Bluetooth if there is a `link`, and takes up to a minute.
// What `what` and the result hold is in manage.rs.
native!(Java_io_github_yotoprules_openaurga_Native_manage(env, ip: JString<'a>, link: JObject<'a>, passcode: JString<'a>, what: JObjectArray<'a>) -> jobjectArray {
    let mut passcode = text(&mut env, &passcode);
    let what = texts(&mut env, &what);
    let ip = text(&mut env, &ip).parse();
    let result = match (operation(&what), ip, link.is_null()) {
        (Some(op), _, false) => {
            // Used on this thread only, and gone before this returns.
            let mut to = Bluetooth(manage::Link { env: unsafe { env.unsafe_clone() }, object: &link });
            run(&mut to, &mut passcode, &op)
        }
        (Some(op), Ok(ip), true) => run(&mut Direct(ip), &mut passcode, &op),
        _ => Err(Problem::Other(t("this AURGA's address isn't valid").into())),
    };
    new_texts(&mut env, &answer(result, passcode))
});

// Returns what is wrong with settings that are about to be saved, or null.
native!(Java_io_github_yotoprules_openaurga_Native_problem(env, settings: JObjectArray<'a>) -> jstring {
    let all = texts(&mut env, &settings);
    let wrong = shared::settings(&all).map_or(Some(t("The port needs to be a number up to 65535.")), |s| problem(&s));
    wrong.map_or(null_mut(), |p| new_text(&mut env, p))
});

// Uses the language with this code, or the first of the user's that there is. Returns its code, and then its texts
// in pairs of the English one and its translation.
native!(Java_io_github_yotoprules_openaurga_Native_language(env, choice: JString<'a>, locales: JObjectArray<'a>) -> jobjectArray {
    openaurga_text::set(&text(&mut env, &choice), &texts(&mut env, &locales));
    let all: Vec<String> = [openaurga_text::current().code].into_iter().chain(openaurga_text::pairs().flat_map(|(a, b)| [a, b])).map(Into::into).collect();
    new_texts(&mut env, &all)
});

// Code and own name of every language.
native!(Java_io_github_yotoprules_openaurga_Native_languages(env) -> jobjectArray {
    let all: Vec<String> = openaurga_text::LANGUAGES.iter().flat_map(|l| [l.code, l.name]).map(Into::into).collect();
    new_texts(&mut env, &all)
});

// What is wrong with a network to join, given like for `manage`, or null.
native!(Java_io_github_yotoprules_openaurga_Native_joinProblem(env, what: JObjectArray<'a>) -> jstring {
    let all = texts(&mut env, &what);
    let wrong = match operation(&all) {
        Some(Op::Join(j)) => join_problem(&j),
        _ => None,
    };
    wrong.map_or(null_mut(), |p| new_text(&mut env, p))
});

native!(Java_io_github_yotoprules_openaurga_Native_tidyMac(env, mac: JString<'a>) -> jstring {
    let mac = tidy_mac(&text(&mut env, &mac));
    new_text(&mut env, &mac)
});

// Countries: code, name and channels for each, the channels split by spaces.
native!(Java_io_github_yotoprules_openaurga_Native_regions(env) -> jobjectArray {
    let channels = |r: &Region| r.channels.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
    let all: Vec<String> = regions().into_iter().flat_map(|(name, r)| [r.code.into(), name.into(), channels(r)]).collect();
    new_texts(&mut env, &all)
});

// The id of a device from what it broadcasts under its Bluetooth company number, or null if it's something else.
native!(Java_io_github_yotoprules_openaurga_Native_advert(env, data: JByteArray<'a>) -> jstring {
    let data = env.convert_byte_array(&data).unwrap_or_default();
    Advert::parse(&data).map_or(null_mut(), |a| new_text(&mut env, &a.id))
});

native!(Java_io_github_yotoprules_openaurga_Native_isCommandCharacteristic(env, uuid: JString<'a>) -> jboolean {
    is_command_characteristic(&text(&mut env, &uuid)).into()
});

// Installs the newest firmware, which takes minutes. Returns "done", "before" or "unclear", and the build or a reason.
native!(Java_io_github_yotoprules_openaurga_Native_updateFirmware(env, ip: JString<'a>, passcode: JString<'a>, source: JObject<'a>) -> jobjectArray {
    let passcode = text(&mut env, &passcode);
    let result = match text(&mut env, &ip).parse() {
        Ok(ip) => manage::update(&mut env, ip, &passcode, &source),
        Err(_) => ["before".into(), t("this AURGA's address isn't valid").into()],
    };
    new_texts(&mut env, &result)
});

// Returns the session's number, or 0 if there is no network connection to use.
native!(Java_io_github_yotoprules_openaurga_Native_start(env, ip: JString<'a>, id: JString<'a>, passcode: JString<'a>, sound: jboolean, input: jboolean, quality: jint) -> jlong {
    let Ok(ip) = text(&mut env, &ip).parse() else { return 0 };
    let id = Some(text(&mut env, &id)).filter(|i| !i.is_empty());
    let target = Target { ip, id, passcode: text(&mut env, &passcode) };
    let Ok(s) = Session::start(target, options(sound, input, quality)) else { return 0 };
    let number = LAST.fetch_add(1, Relaxed) + 1;
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(number, Arc::new(s));
    number
});

// Takes up to a tenth of a second.
native!(Java_io_github_yotoprules_openaurga_Native_stop(env, number: jlong) {
    let s = SESSIONS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|all| all.remove(&number));
    if let Some(s) = s {
        s.stop();
    }
});

native!(Java_io_github_yotoprules_openaurga_Native_setOptions(env, number: jlong, sound: jboolean, input: jboolean, quality: jint) {
    if let Some(s) = session(number) {
        s.with_client(|c| c.set_options(options(sound, input, quality)));
    }
});

// Waits for news. Returns null if there is none, and an empty text once the session has ended.
native!(Java_io_github_yotoprules_openaurga_Native_nextNews(env, number: jlong, wait: jint) -> jstring {
    match session(number).map(|s| s.next_news(millis(wait))) {
        Some(Ok(Some(line))) => new_text(&mut env, &line),
        Some(Ok(None)) => null_mut(),
        _ => new_text(&mut env, ""),
    }
});

// Puts the next frame into `to`, which must be a direct buffer, and returns its size.
native!(Java_io_github_yotoprules_openaurga_Native_nextVideo(env, number: jlong, to: JByteBuffer<'a>, wait: jint) -> jlong {
    let Some(s) = session(number) else { return CLOSED };
    let data = match s.next_video(millis(wait)) {
        Err(_) => return CLOSED,
        Ok(None) => return NOTHING,
        Ok(Some(Next::Stream)) => return CHANGED,
        Ok(Some(Next::Frame(data))) => data,
    };
    let (Ok(start), Ok(size)) = (env.get_direct_buffer_address(&to), env.get_direct_buffer_capacity(&to)) else { return CLOSED };
    if start.is_null() || size < data.len() {
        s.restart_video();
        return TOO_LARGE;
    }
    // The buffer is at least this large, and stays the caller's until this returns.
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), start, data.len()) };
    data.len() as jlong
});

// A byte that is 1 for H.265, then the parameter sets.
native!(Java_io_github_yotoprules_openaurga_Native_stream(env, number: jlong) -> jbyteArray {
    let (hevc, sets) = session(number).map(|s| s.stream()).unwrap_or_default();
    let mut all = vec![hevc as u8];
    all.extend(sets);
    env.byte_array_from_slice(&all).map_or(null_mut(), |a| a.into_raw())
});

native!(Java_io_github_yotoprules_openaurga_Native_restartVideo(env, number: jlong) {
    if let Some(s) = session(number) {
        s.restart_video();
    }
});

native!(Java_io_github_yotoprules_openaurga_Native_nextSound(env, number: jlong, to: JByteArray<'a>, wait: jint) -> jint {
    let Some(s) = session(number) else { return CLOSED as jint };
    let mut data = vec![0; env.get_array_length(&to).unwrap_or(0) as usize];
    match s.next_sound(&mut data, millis(wait)) {
        Ok(n) => {
            let signed: Vec<i8> = data[..n].iter().map(|b| *b as i8).collect();
            if env.set_byte_array_region(&to, 0, &signed).is_err() {
                return CLOSED as jint;
            }
            n as jint
        }
        Err(None) => CHANGED as jint,
        Err(Some(_)) => CLOSED as jint,
    }
});

// The channels, times 2 to the power of 32, plus the rate.
native!(Java_io_github_yotoprules_openaurga_Native_soundFormat(env, number: jlong) -> jlong {
    let (channels, rate) = session(number).map(|s| s.sound_format()).unwrap_or_default();
    jlong::from(channels) << 32 | jlong::from(rate)
});

native!(Java_io_github_yotoprules_openaurga_Native_key(env, number: jlong, key: jint, down: jboolean) {
    if let (Some(s), Ok(key)) = (session(number), u8::try_from(key)) {
        s.key(key, down != 0);
    }
});

native!(Java_io_github_yotoprules_openaurga_Native_stroke(env, number: jlong, modifiers: jint, key: jint) {
    if let Some(s) = session(number) {
        s.stroke(modifiers as u8, key as u8);
    }
});

// Modifiers times 256 plus the key that types a character, or -1.
native!(Java_io_github_yotoprules_openaurga_Native_strokeFor(env, character: jint) -> jint {
    let c = u32::try_from(character).ok().and_then(char::from_u32);
    c.and_then(typing::stroke).map_or(-1, |(m, k)| jint::from(m) << 8 | jint::from(k))
});

native!(Java_io_github_yotoprules_openaurga_Native_releaseKeys(env, number: jlong) {
    if let Some(s) = session(number) {
        s.release_keys();
    }
});

native!(Java_io_github_yotoprules_openaurga_Native_mouse(env, number: jlong, buttons: jint, x: jint, y: jint, wheel: jint) {
    if let Some(s) = session(number) {
        let at = |v: jint| v.clamp(0, 32767) as u16;
        s.input(InputEvent::Mouse { buttons: buttons as u8, x: at(x), y: at(y), wheel: wheel.clamp(-127, 127) as i8 });
    }
});

native!(Java_io_github_yotoprules_openaurga_Native_mouseMove(env, number: jlong, buttons: jint, dx: jint, dy: jint, wheel: jint) {
    if let Some(s) = session(number) {
        s.input(InputEvent::MouseMove { buttons: buttons as u8, dx, dy, wheel: wheel.clamp(-127, 127) as i8 });
    }
});

// Passes on a report of a touchscreen as it is.
native!(Java_io_github_yotoprules_openaurga_Native_report(env, number: jlong, data: JByteArray<'a>) {
    if let (Some(s), Ok(data)) = (session(number), env.convert_byte_array(&data)) {
        if let Some(r) = Report::new(&data) {
            s.input(InputEvent::Report(r));
        }
    }
});

// Returns how many characters the device can't type.
native!(Java_io_github_yotoprules_openaurga_Native_paste(env, number: jlong, what: JString<'a>) -> jint {
    let what = text(&mut env, &what);
    session(number).and_then(|s| {
        s.release_keys();
        s.with_client(|c| c.paste(&what))
    }).unwrap_or(0) as jint
});

native!(Java_io_github_yotoprules_openaurga_Native_restartDevice(env, number: jlong) {
    if let Some(s) = session(number) {
        s.with_client(|c| c.restart_device());
    }
});

native!(Java_io_github_yotoprules_openaurga_Native_forgetBars(env) {
    *BARS.lock().unwrap_or_else(|e| e.into_inner()) = None;
});

// Looks for black bars in a picture with four bytes for each pixel. Returns left, top, width and height of the
// desktop in it, with 16 bits each.
native!(Java_io_github_yotoprules_openaurga_Native_findBars(env, pixels: JByteBuffer<'a>, width: jint, height: jint) -> jlong {
    let (width, height) = (width.clamp(0, 16384) as usize, height.clamp(0, 16384) as usize);
    let pack = |a: Area| ((a.x as jlong) << 48) | ((a.y as jlong) << 32) | ((a.w as jlong) << 16) | a.h as jlong;
    let whole = pack(Area { x: 0, y: 0, w: width, h: height });
    let (Ok(start), Ok(size)) = (env.get_direct_buffer_address(&pixels), env.get_direct_buffer_capacity(&pixels)) else { return whole };
    if start.is_null() || size < width * height * 4 {
        return whole;
    }
    let rgba = unsafe { std::slice::from_raw_parts(start, width * height * 4) };
    let luma = luma(rgba);
    let mut bars = BARS.lock().unwrap_or_else(|e| e.into_inner());
    pack(bars.get_or_insert_default().look(&Luma { data: &luma, stride: width, width, height, black: BLACK }))
});

/// The same as 24 in the video, where black is 16.
const BLACK: u8 = 10;

fn luma(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4).map(|p| ((u32::from(p[0]) * 54 + u32::from(p[1]) * 183 + u32::from(p[2]) * 19) >> 8) as u8).collect()
}
