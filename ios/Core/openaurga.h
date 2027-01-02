// The part of the app that is written in Rust. See crates/openaurga-ios.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#pragma clang assume_nonnull begin

// Something to give back with oa_free. `bytes` is NULL if there is nothing.
// Where it holds texts, each of them ends with a zero byte. So do texts in `const uint8_t *` arguments.
typedef struct { uint8_t *_Nullable bytes; size_t size; } OaData;
void oa_free(OaData data);
OaData oa_copy(const uint8_t *bytes, size_t size);

// Uses the language with the code `choice`, or the first of `locales` that there is. Returns its code, then
// its texts in pairs of the English one and its translation.
OaData oa_language(const char *choice, const uint8_t *locales, size_t size);
// Code and own name of every language.
OaData oa_languages(void);

// Searches addresses and networks such as 192.168.2.* for some seconds. Each text is a device: its address, then
// fields such as id=..., split by tabs.
OaData oa_discover(const uint8_t *places, size_t size);
bool oa_is_place(const char *place);
bool oa_is_mac(const char *mac);
OaData oa_tidy_mac(const char *mac);
// An empty `mac` stands for the computer saved in the device. Returns what went wrong, if anything.
OaData oa_wake(const char *ip, const char *id, const char *mac);

// A Bluetooth connection. Both functions are called from the thread that called oa_manage.
typedef struct {
    void *_Nullable context;
    // Returns once the device has the piece. If it fails, `problem` can get the reason.
    bool (*write)(void *_Nullable context, const uint8_t *piece, size_t size, OaData *problem);
    // Waits that many milliseconds for a piece. Returns 1, 0 if none came, or -1 if the connection is lost.
    int32_t (*next)(void *_Nullable context, int32_t wait, OaData *piece);
} OaBluetooth;

// Does something with the AURGA's own settings, for up to a minute. `bluetooth` is NULL to do it over the network.
// What `what` and the result hold is in crates/openaurga-mobile/src/manage.rs.
OaData oa_manage(const char *ip, const OaBluetooth *_Nullable bluetooth, const char *passcode, const uint8_t *what, size_t size);
// What is wrong with settings to save, or with a network to join. `bytes` is NULL if they are fine.
OaData oa_problem(const uint8_t *settings, size_t size);
OaData oa_join_problem(const uint8_t *what, size_t size);
// Code, name and channels of every country, the channels split by spaces.
OaData oa_regions(void);
// The id of a device, from what it broadcasts after its company number. `bytes` is NULL if it is something else.
OaData oa_advert(const uint8_t *bytes, size_t size);
bool oa_is_command_characteristic(const char *uuid);

typedef struct {
    void *_Nullable context;
    bool (*fetch)(void *_Nullable context, const char *host, const char *path, OaData *data);
    // `kind` is 0 while downloading, 1 while sending, and 2 while the device installs it.
    void (*step)(void *_Nullable context, int32_t kind, int32_t percent);
} OaFirmware;
// Takes minutes. Returns "done", "before" or "unclear", and the build or a reason.
OaData oa_update_firmware(const char *ip, const char *passcode, const OaFirmware *source);

typedef struct OaSession OaSession;
// Returns NULL if there is no network to use.
OaSession *_Nullable oa_start(const char *ip, const char *id, const char *passcode, bool sound, bool input, int32_t quality);
// Ends the session, for up to a tenth of a second. Everything that waits for something from it returns.
void oa_stop(const OaSession *s);
// Call it after oa_stop, when nothing uses the session any more.
void oa_release(OaSession *s);
void oa_set_options(const OaSession *s, bool sound, bool input, int32_t quality);

// Functions that wait return 1 if there is something, 0 if nothing came in time, and -1 once the session has ended.
int32_t oa_next_news(const OaSession *s, int32_t wait, OaData *line);

typedef struct {
    // Parameter sets, if the frame came with some, and the picture. Each unit follows its length in four bytes.
    OaData sets, picture;
    bool hevc;
} OaFrame;
int32_t oa_next_video(const OaSession *s, int32_t wait, OaFrame *frame);
void oa_restart_video(const OaSession *s);

// Returns the size of the 16-bit sound, -1 once the session has ended, or -2 if there is a new format.
int32_t oa_next_sound(const OaSession *s, uint8_t *to, size_t size, int32_t wait);
void oa_sound_format(const OaSession *s, uint32_t *channels, uint32_t *rate);

// Keys have the numbers that USB gives them.
void oa_key(const OaSession *s, int32_t key, bool down);
void oa_stroke(const OaSession *s, int32_t modifiers, int32_t key);
// Modifiers times 256 plus the key that types a character, or -1.
int32_t oa_stroke_for(uint32_t character);
void oa_release_keys(const OaSession *s);
// `x` and `y` go from 0 to 32767.
void oa_mouse(const OaSession *s, int32_t buttons, int32_t x, int32_t y, int32_t wheel);
void oa_mouse_move(const OaSession *s, int32_t buttons, int32_t dx, int32_t dy, int32_t wheel);
// Passes on a report of a touchscreen as it is.
void oa_report(const OaSession *s, const uint8_t *bytes, size_t size);
// Returns how many characters the device can't type.
int32_t oa_paste(const OaSession *s, const char *text);
void oa_restart_device(const OaSession *s);

void oa_forget_bars(void);
// Looks for black bars. `area` gets left, top, width and height of the desktop.
void oa_find_bars(const uint8_t *_Nullable luma, size_t stride, size_t width, size_t height, uint8_t black, int32_t *area);

#pragma clang assume_nonnull end
