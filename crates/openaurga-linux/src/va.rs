//! Stands in for libva, which passes video to Intel and AMD graphics cards, and loads the real one when needed.
//!
//! FFmpeg expects to be linked with it, and then the program wouldn't start on computers that lack it.
//! So each function here jumps to the address found for it in the computer's own library.

use std::ffi::CStr;
use std::ptr::null_mut;
use std::sync::OnceLock;

macro_rules! functions {
    ($($name:literal)*) => {
        const NAMES: &[&CStr] = &[$(match CStr::from_bytes_with_nul(concat!($name, "\0").as_bytes()) {
            Ok(n) => n,
            Err(_) => panic!(),
        }),*];
        // Each one is a jump through the next entry of the table.
        std::arch::global_asm!(
            ".set openaurga_va_at, 0",
            $(
                concat!(".globl ", $name),
                concat!(".hidden ", $name),
                concat!(".type ", $name, ", @function"),
                concat!($name, ":"),
                "jmp *openaurga_va_table+openaurga_va_at(%rip)",
                ".set openaurga_va_at, openaurga_va_at + 8",
            )*
            options(att_syntax)
        );
    };
}

functions! {
    "vaBeginPicture" "vaCreateBuffer" "vaCreateConfig" "vaCreateContext" "vaCreateImage" "vaCreateSurfaces"
    "vaDeriveImage" "vaDestroyBuffer" "vaDestroyConfig" "vaDestroyContext" "vaDestroyImage" "vaDestroySurfaces"
    "vaEndPicture" "vaErrorStr" "vaGetImage" "vaInitialize" "vaMapBuffer" "vaMaxNumImageFormats"
    "vaMaxNumProfiles" "vaPutImage" "vaQueryConfigProfiles" "vaQueryImageFormats" "vaQuerySurfaceAttributes"
    "vaQueryVendorString" "vaRenderPicture" "vaSetDriverName" "vaSetErrorCallback" "vaSetInfoCallback"
    "vaSyncSurface" "vaTerminate" "vaUnmapBuffer" "vaGetDisplayDRM"
}

const COUNT: usize = 32;
const _: () = assert!(NAMES.len() == COUNT);

#[no_mangle]
static mut openaurga_va_table: [*mut libc::c_void; COUNT] = [null_mut(); COUNT];

/// Whether the computer has the library. Until this returned true, nothing may use it.
pub fn load() -> bool {
    static LOADED: OnceLock<bool> = OnceLock::new();
    *LOADED.get_or_init(|| unsafe {
        let open = |name: &CStr| libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        let (main, drm) = (open(c"libva.so.2"), open(c"libva-drm.so.2"));
        if main.is_null() || drm.is_null() {
            return false;
        }
        let mut table = [null_mut(); COUNT];
        for (to, name) in table.iter_mut().zip(NAMES) {
            *to = libc::dlsym(if *name == c"vaGetDisplayDRM" { drm } else { main }, name.as_ptr());
            if to.is_null() {
                return false;
            }
        }
        (&raw mut openaurga_va_table).write(table);
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    extern "C" {
        fn vaErrorStr(status: i32) -> *const libc::c_char;
    }

    #[test]
    fn calls_arrive_at_the_right_function() {
        if load() {
            let text = unsafe { CStr::from_ptr(vaErrorStr(0)) };
            assert_eq!(text, c"success (no error)");
        }
    }
}
