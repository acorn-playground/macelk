// The Electron's C API (written in Rust: see ../src). ElkCore's Swift
// classes are written on it; nothing else uses it.
//
// - Nothing here is thread-safe but the sample ring, the TV, the drive
//   sounds and the tape recorder: a machine is one thread's at a time.
// - Text goes in and out as UTF-8 with its length, and structured values as
//   binary property lists, encoded as Swift's Codable does.
// - What a function gives back is the caller's to free, unless it says it's
//   lent.

#ifndef ELK_H
#define ELK_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct elk_machine elk_machine;
typedef struct elk_tv elk_tv;
typedef struct elk_ring elk_ring;
typedef struct elk_sounds elk_sounds;
typedef struct elk_recorder elk_recorder;
typedef struct elk_disc elk_disc;
typedef struct elk_volume elk_volume;
typedef struct elk_tape elk_tape;
typedef struct elk_tape_position elk_tape_position;
typedef struct elk_tape_load elk_tape_load;
typedef struct elk_snapshot elk_snapshot;
typedef struct elk_file elk_file;

// Bytes the caller now owns. `data` is null if there's nothing (which isn't
// the same as no bytes).
typedef struct {
    uint8_t *_Nullable data;
    size_t length;
} elk_bytes;

void elk_bytes_free(elk_bytes bytes);

#pragma clang assume_nonnull begin

// MARK: The machine

// Now, for a clock's chip: the month from 1, the weekday from 1 (Sunday).
typedef struct {
    int64_t year, month, day, weekday, hour, minute, second;
} elk_date;

// A machine, switched on; null, with an error, if the configuration can't be
// read.
// (ffi/src/wire.rs has how it's encoded.)
elk_machine *_Nullable elk_machine_new(const uint8_t *configuration, size_t length, elk_date now,
                                         elk_bytes *_Nullable error);
void elk_machine_free(elk_machine *m);
elk_bytes elk_machine_configuration(const elk_machine *m);
// A ROM as a ROMBox's socket holds it: 16K.
elk_bytes elk_rom_box_image(const uint8_t *_Nullable bytes, size_t length);

// Runs up to `cycles` 2MHz cycles, stopping early if a watch or the debugger
// says so. Returns how many it ran.
uint64_t elk_machine_run(elk_machine *m, uint64_t cycles);
uint64_t elk_machine_cycles(const elk_machine *m);
void elk_machine_power_on(elk_machine *m);
void elk_machine_reset(elk_machine *m);
bool elk_machine_run_until_idle(elk_machine *m, double max_seconds);
bool elk_machine_run_until_address(elk_machine *m, uint16_t address, double max_seconds);
void elk_machine_watch_for_idle(elk_machine *m, bool enabled);
bool elk_machine_reached_idle(const elk_machine *m);
// (An address of -1 stops watching.)
void elk_machine_watch(elk_machine *m, int32_t address);
bool elk_machine_reached_watch_address(const elk_machine *m);

// Watches for a tape to have been loaded: the caller runs the machine for
// `step` seconds, then checks, until it's finished.
elk_tape_load *elk_tape_load_new(const elk_machine *m);
double elk_tape_load_step(void);
bool elk_tape_load_check(elk_tape_load *load, const elk_machine *m);
bool elk_tape_load_started(const elk_tape_load *load);
void elk_tape_load_free(elk_tape_load *load);

uint8_t elk_machine_peek(const elk_machine *m, uint16_t address);
void elk_machine_poke(elk_machine *m, uint16_t address, uint8_t value);
uint8_t elk_machine_peek_screen(const elk_machine *m, uint16_t address);
void elk_machine_load(elk_machine *m, const uint8_t *_Nullable bytes, size_t length, uint16_t address);
void elk_machine_load_basic(elk_machine *m, const uint8_t *_Nullable program, size_t length);

// MARK: Input

void elk_machine_set_key(elk_machine *m, uint8_t key, bool down);
bool elk_machine_is_key_down(const elk_machine *m, uint8_t key);
void elk_machine_release_all_keys(elk_machine *m);
void elk_machine_type(elk_machine *m, const uint8_t *_Nullable text, size_t length);
bool elk_machine_is_typing(const elk_machine *m);
void elk_machine_paste(elk_machine *m, const uint8_t *_Nullable text, size_t length);
bool elk_machine_is_pasting(const elk_machine *m);
void elk_machine_press_break(elk_machine *m);
void elk_machine_break_holding(elk_machine *m, uint8_t key);
void elk_machine_set_joystick(elk_machine *m, int32_t index, double x, double y, bool fire);
void elk_machine_set_click_button(elk_machine *m, bool down);
elk_bytes elk_machine_input_description(const elk_machine *m);

typedef struct {
    uint8_t key;
    bool shift, ctrl;
} elk_typing;

// How a Unicode scalar is typed; false if it can't be.
bool elk_key_for_character(uint32_t character, elk_typing *typing);
// A key by name, or -1.
int32_t elk_key_named(const uint8_t *_Nullable name, size_t length);

// MARK: What it shows

// (A line for each row.)
elk_bytes elk_machine_screen_text(const elk_machine *m);
void elk_machine_set_capture_output(elk_machine *m, bool on);
elk_bytes elk_machine_captured_output(const elk_machine *m);
void elk_machine_set_captured_output(elk_machine *m, const uint8_t *_Nullable bytes, size_t length);

typedef struct {
    bool caps_lock, cassette_motor, disc;
} elk_lights;

elk_lights elk_machine_lights(const elk_machine *m);

typedef struct {
    uint8_t screen_mode, rom_page, counter, comms_mode;
    bool motor_on, caps_lock_light;
} elk_ula;

elk_ula elk_machine_ula(const elk_machine *m);

typedef struct {
    uint16_t pc, abus;
    uint8_t a, x, y, s, p;
    bool about_to_execute;
} elk_cpu;

elk_cpu elk_machine_cpu(const elk_machine *m);
void elk_machine_halt_cpu(elk_machine *m);

// MARK: What it tells its host

// Whether to keep events for `elk_machine_take_events`.
void elk_machine_set_listening(elk_machine *m, bool on);
// Tells `event` what's happened since this was last asked, and the cycle it
// happened at: 0 and a byte printed, or 1 and whether the cassette motor's
// on.
void elk_machine_take_events(elk_machine *m, void *_Nullable context,
                             void (*event)(void *_Nullable context, uint64_t cycle, uint8_t kind, uint8_t value));
// Tells `changed` of each battery-backed store that's changed since this was
// last asked; if it's null, forgets them.
void elk_machine_take_battery_ram(elk_machine *m, void *_Nullable context,
                                  void (*_Nullable changed)(void *_Nullable context, int32_t store,
                                                            const uint8_t *bytes, size_t length));

// An SD card: 512-byte blocks, which the host keeps.
typedef struct {
    void *context;
    size_t (*block_count)(void *context);
    void (*read)(void *context, size_t index, uint8_t *block);
    void (*write)(void *context, size_t index, const uint8_t *block);
} elk_sd_card;

// Puts a card in an SD cartridge (null takes it out). `context` must last
// until it's out, or the machine's gone.
void elk_machine_set_sd_card(elk_machine *m, const elk_sd_card *_Nullable card);

// MARK: The TV, sound and the tape recorder

// These are shared: the machine keeps what it's given for as long as it
// wants it, whether or not the host has freed its own.

elk_tv *elk_tv_new(void);
void elk_tv_free(elk_tv *tv);
int32_t elk_tv_width(void);
int32_t elk_tv_height(void);
uint64_t elk_tv_frame_count(const elk_tv *tv);
// Copies the last whole frame, or the one being drawn, to `pixels`, which
// has room for one.
void elk_tv_copy_frame(const elk_tv *tv, bool current, uint32_t *pixels);
void elk_machine_set_tv(elk_machine *m, const elk_tv *_Nullable tv);

elk_ring *elk_ring_new(size_t capacity);
void elk_ring_free(elk_ring *ring);
size_t elk_ring_count(const elk_ring *ring);
void elk_ring_write(const elk_ring *ring, float sample);
size_t elk_ring_read(const elk_ring *ring, float *_Nullable samples, size_t count);
void elk_ring_discard_all(const elk_ring *ring);
void elk_machine_attach_audio(elk_machine *m, int32_t sample_rate, const elk_ring *ring);
void elk_machine_detach_audio(elk_machine *m);
void elk_machine_set_recording_audio(elk_machine *m, const elk_ring *_Nullable ring);

// Disc drives' noises: each sound's samples, one after another, and how many
// each has. Null if there aren't the right number, or one's empty.
elk_sounds *_Nullable elk_sounds_new(double rate, const float *_Nullable samples, const size_t *_Nullable counts, size_t sounds);
void elk_sounds_free(elk_sounds *sounds);
// A WAV file's samples, as floats; nothing if it isn't one.
elk_bytes elk_sounds_decode_wav(const uint8_t *_Nullable bytes, size_t length, double *rate);
void elk_machine_set_drive_sounds(elk_machine *m, const elk_sounds *_Nullable sounds);

elk_recorder *elk_recorder_new(void);
void elk_recorder_free(elk_recorder *recorder);
size_t elk_recorder_byte_count(const elk_recorder *recorder);
elk_bytes elk_recorder_uef(const elk_recorder *recorder);
void elk_machine_set_tape_recorder(elk_machine *m, const elk_recorder *_Nullable recorder);

// MARK: Discs

// Image formats: 0 ssd, 1 dsd, 2 adf, 3 adl, 4 img, 5 dos.
//
// `status`: 0, or why not: 1 too large, 2 the wrong size, 3 the disc holds
// sectors the format can't (`shortfalls` gets which, a line each).

// The format a file name's extension says, or -1.
int32_t elk_disc_format(const uint8_t *_Nullable path, size_t length);
elk_disc *_Nullable elk_disc_from_image(const uint8_t *_Nullable bytes, size_t length, int32_t format, int32_t *status,
                                        elk_bytes *_Nullable shortfalls);
void elk_disc_free(elk_disc *disc);
elk_disc *elk_disc_clone(const elk_disc *disc);
elk_bytes elk_disc_image(const elk_disc *disc, int32_t format, int32_t *status, elk_bytes *_Nullable shortfalls);
// Whether it's been written to since this was last asked.
bool elk_disc_take_written(elk_disc *disc);

int32_t elk_machine_drive_count(const elk_machine *m);
// The disc in a drive, lent until the machine's next used.
elk_disc *_Nullable elk_machine_disc(elk_machine *m, int32_t drive);
// Puts a disc in (null takes it out), which is then the machine's, and gives
// back the one that was there. If there's no such drive, that's `disc`.
elk_disc *_Nullable elk_machine_insert_disc(elk_machine *m, elk_disc *_Nullable disc, int32_t drive);

// Blank discs, by kind: DFS of 40 and 80 tracks, the same double-sided, then
// ADFS S, M and L.
int32_t elk_blank_format(int32_t kind);
bool elk_blank_is_adfs(int32_t kind);
int32_t elk_blank_max_title_length(int32_t kind);
elk_bytes elk_blank_image(int32_t kind, const uint8_t *_Nullable title, size_t length);

// A disc's files. Null if they can't be read, with `status` 1 if it isn't
// DFS or ADFS, 2 if it's protected.
elk_volume *_Nullable elk_volume_new(const elk_disc *disc, int32_t *status);
void elk_volume_free(elk_volume *volume);
bool elk_volume_is_adfs(const elk_volume *volume);
int32_t elk_volume_side_count(const elk_volume *volume);
elk_bytes elk_volume_title(const elk_volume *volume, int32_t side);
int32_t elk_volume_boot_option(const elk_volume *volume, int32_t side);
elk_bytes elk_volume_items(const elk_volume *volume, int32_t side, int64_t directory, elk_bytes *_Nullable error);
// The contents of one of the items, by its place among them.
elk_bytes elk_volume_contents(const elk_volume *volume, int32_t side, int64_t directory, size_t index);

// MARK: Tapes

// `status`: 1 not a UEF, 2 bad compression, 3 cut short (in `chunk`).
elk_tape *_Nullable elk_tape_from_uef(const uint8_t *_Nullable bytes, size_t length, int32_t *status, uint16_t *chunk);
// `status`: 1 not a CSW, 2 an unsupported kind, 3 damaged.
elk_tape *_Nullable elk_tape_from_csw(const uint8_t *_Nullable bytes, size_t length, int32_t *status);
void elk_tape_free(elk_tape *tape);
double elk_tape_duration(const elk_tape *tape);
double elk_tape_elapsed(const elk_tape *tape);
bool elk_tape_is_at_end(const elk_tape *tape);

// A tape as a value: what's on it, and where it's got to. (It can be read
// from any thread.)
elk_tape_position *elk_tape_state(const elk_tape *tape);
void elk_tape_state_free(elk_tape_position *state);
elk_tape *elk_tape_from_state(const elk_tape_position *state);

// The tape in the recorder, lent until the machine's next used.
const elk_tape *_Nullable elk_machine_tape(const elk_machine *m);
// Puts a tape in (null takes it out), which is then the machine's, and gives
// back the one that was there.
elk_tape *_Nullable elk_machine_insert_tape(elk_machine *m, elk_tape *_Nullable tape);
void elk_machine_rewind_tape(elk_machine *m);

// MARK: The debugger

// Why the machine's stopped: `kind` 0 it hasn't, 1 a breakpoint (its ID, the
// address and the kind of access), 2 a step finished, 3 it was asked to.
typedef struct {
    int64_t id;
    uint16_t address;
    uint8_t kind, access;
} elk_stop;

void elk_debug_create(elk_machine *m);
bool elk_debug_exists(const elk_machine *m);
elk_stop elk_debug_stop(const elk_machine *m);
int64_t elk_debug_stop_count(const elk_machine *m);
bool elk_debug_is_running_command(const elk_machine *m);
bool elk_debug_is_stopped(const elk_machine *m);
bool elk_debug_is_watching(const elk_machine *m);

elk_bytes elk_debug_breakpoints(const elk_machine *m);
// Adds a breakpoint and gives it back with its ID; nothing, with an error,
// if its condition doesn't parse.
elk_bytes elk_debug_add(elk_machine *m, const uint8_t *breakpoint, size_t length, elk_bytes *_Nullable error);
bool elk_debug_update(elk_machine *m, const uint8_t *breakpoint, size_t length, elk_bytes *_Nullable error);
void elk_debug_remove(elk_machine *m, int64_t id);
void elk_debug_remove_all(elk_machine *m);
void elk_debug_toggle(elk_machine *m, uint16_t address);
void elk_debug_adopt(elk_machine *m, const elk_machine *other);

// Commands: 0 continue, 1 step into, 2 over, 3 out, 4 run to `address`,
// 5 pause.
void elk_debug_resume(elk_machine *m);
void elk_debug_begin(elk_machine *m, int32_t command, uint16_t address);
void elk_debug_pause(elk_machine *m);
elk_stop elk_debug_run(elk_machine *m, int32_t command, uint16_t address, uint64_t max_cycles);

typedef struct {
    uint64_t cycle;
    uint16_t pc;
    uint8_t a, x, y, s, p, length;
    uint8_t bytes[3];
} elk_trace;

void elk_debug_set_tracing(elk_machine *m, size_t capacity);
bool elk_debug_is_tracing(const elk_machine *m);
size_t elk_debug_trace_count(const elk_machine *m);
size_t elk_debug_trace_capacity(const elk_machine *m);
// The newest `count` entries, oldest first; returns how many there were.
size_t elk_debug_trace(const elk_machine *m, elk_trace *_Nullable entries, size_t count);

bool elk_debug_evaluate(const elk_machine *m, const uint8_t *_Nullable expression, size_t length, int64_t *value,
                        elk_bytes *_Nullable error);
bool elk_debug_register(const elk_machine *m, const uint8_t *_Nullable name, size_t length, int64_t *value);
bool elk_debug_set_register(elk_machine *m, const uint8_t *_Nullable name, size_t length, int64_t value,
                            elk_bytes *_Nullable error);
uint16_t elk_debug_instruction_address(const elk_machine *m);
// The stack from `first` up, which is its top.
elk_bytes elk_debug_stack(const elk_machine *m, uint16_t *first);
elk_bytes elk_debug_hardware(const elk_machine *m);
elk_bytes elk_debug_rom_page_name(const elk_machine *m, uint8_t page);
elk_bytes elk_debug_snapshot(elk_machine *m, const uint8_t *view, size_t length);
elk_bytes elk_os_entry_name(uint16_t address);
// `variant`: 0 NMOS, 1 CMOS, 2 Rockwell.
elk_bytes elk_disassemble(int32_t variant, uint16_t address, uint8_t first, uint8_t second, uint8_t third,
                          int32_t *length);

// MARK: Saving and restoring

elk_snapshot *elk_machine_snapshot(const elk_machine *m);
void elk_snapshot_free(elk_snapshot *snapshot);
int64_t elk_snapshot_current_version(void);
int64_t elk_snapshot_version(const elk_snapshot *snapshot);
uint64_t elk_snapshot_cycles(const elk_snapshot *snapshot);
bool elk_snapshot_has_tape(const elk_snapshot *snapshot);
// 0, or why not: 1 it's another version's, 2 the expansions are different,
// 3 it's damaged.
int32_t elk_machine_restore(elk_machine *m, const elk_snapshot *snapshot, int64_t *version);

// Save state files. (Times are seconds since 1970 began.)
elk_file *elk_file_new(const elk_machine *m, double created);
// `status`: 1 it isn't a save state, 2 it can't be read (`error` says why).
elk_file *_Nullable elk_file_read(const uint8_t *_Nullable data, size_t length, int32_t *status, elk_bytes *_Nullable error);
void elk_file_free(elk_file *file);
double elk_file_created(const elk_file *file);
elk_bytes elk_file_configuration(const elk_file *file);
elk_snapshot *elk_file_snapshot(const elk_file *file);
// Null if it can't be, with `status` as `elk_machine_restore`'s.
elk_machine *_Nullable elk_file_make_machine(const elk_file *file, elk_date now, int32_t *status, int64_t *version);
elk_bytes elk_file_data(const elk_file *file, bool compressed, elk_bytes *_Nullable error);

void elk_rewind_enable(elk_machine *m, double seconds, double interval);
bool elk_rewind_is_enabled(const elk_machine *m);
int32_t elk_rewind_thumbnail_width(void);
int32_t elk_rewind_thumbnail_height(void);
size_t elk_rewind_point_count(const elk_machine *m);
void elk_rewind_cycles(const elk_machine *m, uint64_t *_Nullable cycles, size_t count);
// The picture at the point at `cycle`, to a buffer with room for one;
// returns how many pixels there were.
size_t elk_rewind_thumbnail(const elk_machine *m, uint64_t cycle, uint32_t *pixels);
// 0, or if it's too early 1 (`earliest` is how far back there is) or 2
// (there's no history).
int32_t elk_rewind_seek(elk_machine *m, uint64_t cycle, uint64_t *earliest);

#pragma clang assume_nonnull end

#endif
