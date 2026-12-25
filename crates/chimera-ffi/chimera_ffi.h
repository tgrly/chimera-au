// CHIMERA engine — C ABI for the AU plug-in host.
// Implemented by the Rust crate `chimera-ffi` (crates/chimera-ffi); keep this header and
// src/lib.rs in step.
//
// Ownership: a handle comes from chimera_new() and is freed by chimera_free(). Nothing else
// crosses the boundary but numbers and one UTF-8 string (the lyrics, copied on entry).
//
// Threading: chimera_render, chimera_note_on/off, chimera_set_mode, chimera_set_param,
// chimera_reset_lyrics, chimera_set_cursor and chimera_cursor all belong on the host's
// audio thread. chimera_set_lyrics (conversion
// runs on the caller's thread; the swap lands at the next chimera_render) and the readers
// chimera_syllable_count / chimera_syllable_range / chimera_current_syllable are safe to
// call from the UI thread.

#ifndef CHIMERA_FFI_H
#define CHIMERA_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ChimeraHandle ChimeraHandle;

// Voice selection for chimera_set_mode.
enum {
    CHIMERA_MODE_HUMAN = 0,
    CHIMERA_MODE_SONGBIRD = 1,
    CHIMERA_MODE_SEAL = 2,
    CHIMERA_MODE_ALLIGATOR = 3,
    CHIMERA_MODE_ELEPHANT = 4
};

// Create a voice at the given sample rate (Hz). Free with chimera_free().
ChimeraHandle* chimera_new(double sample_rate);
void chimera_free(ChimeraHandle* h);

// Render `frames` mono samples into `out`. Pending lyrics are applied first.
void chimera_render(ChimeraHandle* h, float* out, size_t frames);

// Key down / key up. `velocity` is normalized 0..1; a note-on with velocity 0 acts as a
// note-off. Human mode sings the next syllable per key; a creature plays its first call at
// the key's pitch.
void chimera_note_on(ChimeraHandle* h, uint8_t midi, float velocity);
void chimera_note_off(ChimeraHandle* h, uint8_t midi);

// Select the voice (CHIMERA_MODE_* above).
void chimera_set_mode(ChimeraHandle* h, uint8_t mode);

// Set parameter `index` (0..3), normalized 0..1.
// Human:    0 body (male -> female -> child), 1 breathiness, 2 tension, 3 vibrato depth.
// Creature: the creature's first four non-pitch parameters, each across its own range.
void chimera_set_param(ChimeraHandle* h, uint8_t index, double value);

// Replace the lyrics (NUL-terminated UTF-8; at most 10,000 syllables are kept).
// Conversion happens on this call; the new lyrics — and a reset to the first
// syllable — take effect at the next chimera_render().
void chimera_set_lyrics(ChimeraHandle* h, const char* text_utf8);

// Select the language Latin-script lyrics are read as: 0 English (default),
// 1 Turkish, 2 Finnish, 3 Spanish. Other scripts (kana, Cyrillic, Hangul, Han, toned
// pinyin) route by script regardless. Takes effect at the next
// chimera_set_lyrics(); re-apply the current lyrics after a change.
void chimera_set_language(ChimeraHandle* h, uint8_t code);

// Syllables in the applied lyrics, and the UTF-8 byte range (start, end) of syllable `i` in
// its source text — best-effort, for the editor's highlight. chimera_syllable_range returns
// false when `i` is out of range.
size_t chimera_syllable_count(ChimeraHandle* h);
bool chimera_syllable_range(ChimeraHandle* h, size_t i, uint32_t* start, uint32_t* end);

// Index of the syllable being sung now, or -1 when none is.
int64_t chimera_current_syllable(ChimeraHandle* h);

// Back to the first syllable; nothing is current until the next note-on.
void chimera_reset_lyrics(ChimeraHandle* h);

// Choose the syllable the next note-on sings (the index wraps around the lyrics,
// exactly as the cursor's own advance does). Audio thread, like chimera_note_on.
void chimera_set_cursor(ChimeraHandle* h, size_t index);

// The syllable the next note-on will sing, or -1 when the lyrics are empty.
// Audio thread, like chimera_note_on.
int64_t chimera_cursor(ChimeraHandle* h);

#ifdef __cplusplus
}
#endif

#endif // CHIMERA_FFI_H
