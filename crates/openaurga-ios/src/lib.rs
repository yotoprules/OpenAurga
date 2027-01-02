//! The functions of `ios/Core/openaurga.h`, which also describes them.

mod nal;

use openaurga_client::bars::{Area, BarFinder, Luma};
use openaurga_client::discover::{discover, parse_place};
use openaurga_client::firmware::{self, Step};
use openaurga_client::input::{InputEvent, Report};
use openaurga_client::link::Link;
use openaurga_client::manage::*;
use openaurga_client::{parse_mac, wake_computer, Options, Target};
use openaurga_mobile::manage::{answer, installed, operation, progress, settings};
use openaurga_mobile::session::{Next, Session};
use openaurga_mobile::typing;
use openaurga_text::{mark, t};
use std::collections::HashSet;
use std::ffi::{c_char, c_void, CStr, CString};
use std::net::IpAddr;
use std::ptr::null_mut;
use std::slice::from_raw_parts;
use std::sync::Mutex;
use std::time::Duration;

const LOST: &str = mark("the Bluetooth connection was lost");
/// There is only one picture at a time.
static BARS: Mutex<Option<BarFinder>> = Mutex::new(None);

#[repr(C)]
pub struct Data {
    bytes: *mut u8,
    size: usize,
}

impl Data {
    const NONE: Self = Data { bytes: null_mut(), size: 0 };

    fn new(data: Vec<u8>) -> Self {
        let size = data.len();
        Data { bytes: Box::into_raw(data.into_boxed_slice()) as *mut u8, size }
    }

    /// Each text ends with a zero byte.
    fn texts<S: AsRef<str>>(all: impl IntoIterator<Item = S>) -> Self {
        let mut data = Vec::new();
        for t in all {
            data.extend(t.as_ref().bytes().filter(|b| *b != 0));
            data.push(0);
        }
        Self::new(data)
    }

    fn maybe(text: Option<&str>) -> Self {
        text.map_or(Self::NONE, |t| Self::texts([t]))
    }

    fn take(self) -> Option<Vec<u8>> {
        // Made by `new`, so the size is that of the allocation.
        (!self.bytes.is_null()).then(|| unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(self.bytes, self.size)) }.into_vec())
    }
}

/// Texts that the app passes in, each ended by a zero byte.
unsafe fn texts(bytes: *const u8, size: usize) -> Vec<String> {
    if bytes.is_null() || size == 0 {
        return Vec::new();
    }
    let all = from_raw_parts(bytes, size);
    let all = all.strip_suffix(&[0]).unwrap_or(all);
    all.split(|b| *b == 0).map(|t| String::from_utf8_lossy(t).into_owned()).collect()
}

unsafe fn text(s: *const c_char) -> String {
    if s.is_null() { String::new() } else { CStr::from_ptr(s).to_string_lossy().into_owned() }
}

fn millis(n: i32) -> Duration {
    Duration::from_millis(n.max(0) as u64)
}

fn options(sound: bool, input: bool, quality: i32) -> Options {
    Options { sound, input, quality: u8::try_from(quality).ok().filter(|q| *q < 4) }
}

/// # Safety
/// `data` must come from one of these functions, and not be used again.
#[no_mangle]
pub unsafe extern "C" fn oa_free(data: Data) {
    drop(data.take());
}

/// # Safety
/// As in the header, like for all functions below.
#[no_mangle]
pub unsafe extern "C" fn oa_copy(bytes: *const u8, size: usize) -> Data {
    Data::new(if size == 0 || bytes.is_null() { Vec::new() } else { from_raw_parts(bytes, size).to_vec() })
}

#[no_mangle]
pub unsafe extern "C" fn oa_language(choice: *const c_char, locales: *const u8, size: usize) -> Data {
    openaurga_text::set(&text(choice), &texts(locales, size));
    Data::texts([openaurga_text::current().code].into_iter().chain(openaurga_text::pairs().flat_map(|(a, b)| [a, b])))
}

#[no_mangle]
pub extern "C" fn oa_languages() -> Data {
    Data::texts(openaurga_text::LANGUAGES.iter().flat_map(|l| [l.code, l.name]))
}

#[no_mangle]
pub unsafe extern "C" fn oa_discover(places: *const u8, size: usize) -> Data {
    let mut seen = HashSet::new();
    let targets: Vec<IpAddr> = texts(places, size).iter().filter_map(|p| parse_place(p)).flatten().filter(|t| seen.insert(*t)).collect();
    let found = Link::<()>::open().map(|l| discover(&l, &targets)).unwrap_or_default();
    let clean = |t: &str| t.replace('\t', " ");
    Data::texts(found.iter().map(|d| {
        let fields = d.reply.fields.iter().map(|(k, v)| format!("\t{}={}", clean(k), clean(v)));
        format!("{}{}", d.ip, fields.collect::<String>())
    }))
}

#[no_mangle]
pub unsafe extern "C" fn oa_is_place(place: *const c_char) -> bool {
    parse_place(&text(place)).is_some()
}

#[no_mangle]
pub unsafe extern "C" fn oa_is_mac(mac: *const c_char) -> bool {
    parse_mac(&text(mac)).is_some()
}

#[no_mangle]
pub unsafe extern "C" fn oa_tidy_mac(mac: *const c_char) -> Data {
    Data::texts([tidy_mac(&text(mac))])
}

#[no_mangle]
pub unsafe extern "C" fn oa_wake(ip: *const c_char, id: *const c_char, mac: *const c_char) -> Data {
    let result = match text(ip).parse() {
        Ok(ip) => wake_computer(ip, &text(id), parse_mac(&text(mac))).map_err(|e| e.to_string()),
        Err(_) => Err(t("its address isn't known").into()),
    };
    Data::maybe(result.err().as_deref())
}

/// A Bluetooth connection that the app holds.
#[repr(C)]
pub struct Bluetooth {
    context: *mut c_void,
    write: extern "C" fn(*mut c_void, *const u8, usize, *mut Data) -> bool,
    next: extern "C" fn(*mut c_void, i32, *mut Data) -> i32,
}

impl Pieces for &Bluetooth {
    fn write(&mut self, piece: &[u8]) -> Result<(), String> {
        let mut problem = Data::NONE;
        let done = (self.write)(self.context, piece.as_ptr(), piece.len(), &mut problem);
        let problem = problem.take().map(|p| String::from_utf8_lossy(&p).into_owned());
        if done { Ok(()) } else { Err(problem.unwrap_or_else(|| t(LOST).into())) }
    }

    fn next(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, String> {
        let mut piece = Data::NONE;
        let got = (self.next)(self.context, wait.as_millis().min(60_000) as i32, &mut piece);
        let piece = piece.take();
        if got < 0 { Err(t(LOST).into()) } else { Ok(piece) }
    }
}

#[no_mangle]
pub unsafe extern "C" fn oa_manage(ip: *const c_char, bluetooth: *const Bluetooth, passcode: *const c_char, what: *const u8, size: usize) -> Data {
    let mut passcode = text(passcode);
    let result = match (operation(&texts(what, size)), text(ip).parse(), bluetooth.as_ref()) {
        (Some(op), _, Some(b)) => run(&mut openaurga_client::manage::Bluetooth(b), &mut passcode, &op),
        (Some(op), Ok(ip), None) => run(&mut Direct(ip), &mut passcode, &op),
        _ => Err(Problem::Other(t("this AURGA's address isn't valid").into())),
    };
    Data::texts(answer(result, passcode))
}

#[no_mangle]
pub unsafe extern "C" fn oa_problem(all: *const u8, size: usize) -> Data {
    Data::maybe(settings(&texts(all, size)).map_or(Some(t("The port needs to be a number up to 65535.")), |s| problem(&s)))
}

#[no_mangle]
pub unsafe extern "C" fn oa_join_problem(what: *const u8, size: usize) -> Data {
    Data::maybe(match operation(&texts(what, size)) {
        Some(Op::Join(j)) => join_problem(&j),
        _ => None,
    })
}

#[no_mangle]
pub extern "C" fn oa_regions() -> Data {
    let channels = |r: &Region| r.channels.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
    Data::texts(regions().into_iter().flat_map(|(name, r)| [r.code.to_string(), name.to_string(), channels(r)]))
}

#[no_mangle]
pub unsafe extern "C" fn oa_advert(bytes: *const u8, size: usize) -> Data {
    if bytes.is_null() {
        return Data::NONE;
    }
    Data::maybe(Advert::parse(from_raw_parts(bytes, size)).map(|a| a.id).as_deref())
}

#[no_mangle]
pub unsafe extern "C" fn oa_is_command_characteristic(uuid: *const c_char) -> bool {
    let uuid = text(uuid);
    // iOS shortens the numbers that Bluetooth itself gives out.
    is_command_characteristic(&if uuid.len() == 4 { format!("0000{uuid}-0000-1000-8000-00805f9b34fb") } else { uuid })
}

/// What an update of the firmware needs.
#[repr(C)]
pub struct Firmware {
    context: *mut c_void,
    fetch: extern "C" fn(*mut c_void, *const c_char, *const c_char, *mut Data) -> bool,
    step: extern "C" fn(*mut c_void, i32, i32),
}

#[no_mangle]
pub unsafe extern "C" fn oa_update_firmware(ip: *const c_char, passcode: *const c_char, source: *const Firmware) -> Data {
    let source = &*source;
    let fetch = |host: &str, path: &str, _: &mut dyn FnMut(u8)| -> Result<Vec<u8>, String> {
        let mut data = Data::NONE;
        let (host, path) = (CString::new(host).unwrap_or_default(), CString::new(path).unwrap_or_default());
        let done = (source.fetch)(source.context, host.as_ptr(), path.as_ptr(), &mut data);
        data.take().filter(|_| done).ok_or_else(|| t("AURGA's website didn't answer").into())
    };
    let mut step = |s: Step| {
        let (kind, percent) = progress(s);
        (source.step)(source.context, kind, percent);
    };
    Data::texts(match text(ip).parse() {
        Ok(ip) => installed(firmware::update(ip, &text(passcode), &fetch, &mut step)),
        Err(_) => ["before".into(), t("this AURGA's address isn't valid").into()],
    })
}

#[no_mangle]
pub unsafe extern "C" fn oa_start(ip: *const c_char, id: *const c_char, passcode: *const c_char, sound: bool, input: bool, quality: i32) -> *mut Session {
    let Ok(ip) = text(ip).parse() else { return null_mut() };
    let id = Some(text(id)).filter(|i| !i.is_empty());
    let target = Target { ip, id, passcode: text(passcode) };
    Session::start(target, options(sound, input, quality)).map_or(null_mut(), |s| Box::into_raw(Box::new(s)))
}

#[no_mangle]
pub extern "C" fn oa_stop(s: &Session) {
    s.stop();
}

/// # Safety
/// Nothing may use the session any more.
#[no_mangle]
pub unsafe extern "C" fn oa_release(s: *mut Session) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}

#[no_mangle]
pub extern "C" fn oa_set_options(s: &Session, sound: bool, input: bool, quality: i32) {
    s.with_client(|c| c.set_options(options(sound, input, quality)));
}

#[no_mangle]
pub extern "C" fn oa_next_news(s: &Session, wait: i32, to: &mut Data) -> i32 {
    match s.next_news(millis(wait)) {
        Ok(Some(line)) => {
            *to = Data::texts([line]);
            1
        }
        Ok(None) => 0,
        Err(_) => -1,
    }
}

#[repr(C)]
pub struct Frame {
    sets: Data,
    picture: Data,
    hevc: bool,
}

#[no_mangle]
pub extern "C" fn oa_next_video(s: &Session, wait: i32, to: &mut Frame) -> i32 {
    match s.next_video(millis(wait)) {
        Ok(Some(Next::Frame(data))) => {
            let hevc = s.stream().0;
            let (sets, picture) = nal::split(&data, hevc);
            *to = Frame { sets: Data::new(sets), picture: Data::new(picture), hevc };
            1
        }
        // The first frame of a new stream brings its parameter sets, so there is nothing else to know.
        Ok(Some(Next::Stream) | None) => 0,
        Err(_) => -1,
    }
}

#[no_mangle]
pub extern "C" fn oa_restart_video(s: &Session) {
    s.restart_video();
}

#[no_mangle]
pub unsafe extern "C" fn oa_next_sound(s: &Session, to: *mut u8, size: usize, wait: i32) -> i32 {
    match s.next_sound(std::slice::from_raw_parts_mut(to, size), millis(wait)) {
        Ok(n) => n as i32,
        Err(Some(_)) => -1,
        Err(None) => -2,
    }
}

#[no_mangle]
pub extern "C" fn oa_sound_format(s: &Session, channels: &mut u32, rate: &mut u32) {
    (*channels, *rate) = s.sound_format();
}

#[no_mangle]
pub extern "C" fn oa_key(s: &Session, key: i32, down: bool) {
    if let Ok(key) = u8::try_from(key) {
        s.key(key, down);
    }
}

#[no_mangle]
pub extern "C" fn oa_stroke(s: &Session, modifiers: i32, key: i32) {
    s.stroke(modifiers as u8, key as u8);
}

#[no_mangle]
pub extern "C" fn oa_stroke_for(character: u32) -> i32 {
    char::from_u32(character).and_then(typing::stroke).map_or(-1, |(m, k)| i32::from(m) << 8 | i32::from(k))
}

#[no_mangle]
pub extern "C" fn oa_release_keys(s: &Session) {
    s.release_keys();
}

#[no_mangle]
pub extern "C" fn oa_mouse(s: &Session, buttons: i32, x: i32, y: i32, wheel: i32) {
    let at = |v: i32| v.clamp(0, 32767) as u16;
    s.input(InputEvent::Mouse { buttons: buttons as u8, x: at(x), y: at(y), wheel: wheel.clamp(-127, 127) as i8 });
}

#[no_mangle]
pub extern "C" fn oa_mouse_move(s: &Session, buttons: i32, dx: i32, dy: i32, wheel: i32) {
    s.input(InputEvent::MouseMove { buttons: buttons as u8, dx, dy, wheel: wheel.clamp(-127, 127) as i8 });
}

#[no_mangle]
pub unsafe extern "C" fn oa_report(s: &Session, bytes: *const u8, size: usize) {
    if let Some(r) = Report::new(from_raw_parts(bytes, size)) {
        s.input(InputEvent::Report(r));
    }
}

#[no_mangle]
pub unsafe extern "C" fn oa_paste(s: &Session, what: *const c_char) -> i32 {
    s.release_keys();
    s.with_client(|c| c.paste(&text(what))).unwrap_or(0) as i32
}

#[no_mangle]
pub extern "C" fn oa_restart_device(s: &Session) {
    s.with_client(|c| c.restart_device());
}

#[no_mangle]
pub extern "C" fn oa_forget_bars() {
    *BARS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[no_mangle]
pub unsafe extern "C" fn oa_find_bars(luma: *const u8, stride: usize, width: usize, height: usize, black: u8, to: *mut i32) {
    let mut area = Area { x: 0, y: 0, w: width, h: height };
    if !luma.is_null() && stride >= width && width > 0 && height > 0 {
        let data = from_raw_parts(luma, stride * (height - 1) + width);
        let mut bars = BARS.lock().unwrap_or_else(|e| e.into_inner());
        area = bars.get_or_insert_default().look(&Luma { data, stride, width, height, black });
    }
    for (i, v) in [area.x, area.y, area.w, area.h].into_iter().enumerate() {
        *to.add(i) = v as i32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_go_both_ways() {
        for all in [vec![], vec![""], vec!["a", "", "ä\tb", ""]] {
            let d = Data::texts(all.clone());
            assert_eq!(unsafe { texts(d.bytes, d.size) }, all);
            unsafe { oa_free(d) };
        }
        assert!(Data::maybe(None).take().is_none());
    }

    #[test]
    fn knows_the_characteristic_by_its_short_name_too() {
        let is = |t: &str| unsafe { oa_is_command_characteristic(CString::new(t).unwrap().as_ptr()) };
        assert!(is("9AB0") && is("00009ab0-0000-1000-8000-00805f9b34fb") && !is("180A") && !is(""));
    }
}
