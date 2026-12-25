// chimera-ffi - C-ABI bindings of the CHIMERA engine for plug-in hosts.
// Copyright (c) 2026  the ChimeraAU contributors
// SPDX-License-Identifier: MIT

//! C-ABI bindings of the CHIMERA engine for the AU plug-in host. The C++ (JUCE) side stays
//! thin: everything musical — the live Sing controller, the body/source parameter mapping and
//! the creatures — lives here, mirroring the browser's behaviour (`src/ui/singing.ts` over
//! `crates/chimera-wasm`), so the plug-in and the web app sing the same way.
//!
//! Ownership: a handle is a `*mut ChimeraHandle` from [`chimera_new`], freed by
//! [`chimera_free`]. Nothing else crosses the boundary but numbers and one UTF-8 string
//! (the lyrics, copied on entry).
//!
//! Threading: the host's audio thread owns the handle — `chimera_render`, `chimera_note_on`,
//! `chimera_note_off`, `chimera_set_mode`, `chimera_set_param`, `chimera_reset_lyrics`,
//! `chimera_set_cursor` and `chimera_cursor` must
//! all be called from that one thread. Two calls are safe from any other thread, because they
//! only touch the mutex/atomic-guarded slots: `chimera_set_lyrics` (the syllable conversion
//! runs on the caller's thread; the new lyrics take effect at the next `chimera_render`) and
//! the readers `chimera_syllable_count`, `chimera_syllable_range`, `chimera_current_syllable`
//! (they read the snapshot the last applied swap published).

use std::ffi::{CStr, c_char};
use std::io::Read;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use chimera::anatomy::human::BodyMix;
use chimera::control::score::{ControlKey, Gesture};
use chimera::creatures::types::{CreatureDef, ParamDef, ParamRole};
use chimera::creatures::creature_by_id;
use chimera::engine::Engine;
use chimera::math::midi_to_hz;
use chimera::phonetics::english::{EnglishG2P, expand_numbers};
use chimera::phonetics::planner::EXHALE_LABEL;
#[cfg(test)]
use chimera::phonetics::planner::is_vowel;
use chimera::phonetics::sing::{LegatoFrom, MelismaOptions, NoteOnOptions, plan_melisma, plan_note_off, plan_note_on};
use chimera::phonetics::mandarin::MandarinLexicon;
use chimera::phonetics::syllables::{Lang, lyrics_in};
use chimera::phonetics::{Segment, Syllable};
use chimera::voice::human_voice::SourcePatch;

/// Live plans are scheduled with this lead (s), the browser's `scheduleGestures` value.
/// Plans are scheduled exactly as the planner lays them out — breath lead, onset
/// consonants, then the vowel — which is the engine's own timing. (1.1.0 re-aligned
/// note-on plans so the vowel started at the note, DAW-grid style; 1.3.0 reverted that
/// at the user's request.)
const LEAD: f64 = 0.006;
/// The design's cap on one lyrics text.
const MAX_SYLLABLES: usize = 10_000;
/// Vibrato depth at the top of P4 (cents), matching the web Sing panel's 0..80 range.
const VIBRATO_MAX_CENTS: f64 = 80.0;
/// The plug-in fixes the vibrato rate here (the web panel's rate slider stays home).
const VIBRATO_RATE: f64 = 5.5;
/// Modes on the wire.
const MODE_HUMAN: u8 = 0;
const CREATURE_IDS: [&str; 4] = ["songbird", "seal", "alligator", "elephant"];

/// The pronouncing dictionary, embedded from the repo's `public/data/` (the same file the
/// browser fetches and the CLI loads). Without it every word falls back to letter-to-sound
/// rules, which give vowel-less readings to words like "the" ([θ] — its e is silent), and a
/// word with no vowel makes no syllable: it silently drops out of the lyrics. That was the
/// plug-in's first lyrics bug — `chimera_new` built `EnglishG2P::new()` and never loaded it.
const CMUDICT_GZ: &[u8] = include_bytes!("../../../public/data/cmudict.txt.gz");

/// The Mandarin (Han character) lexicon, embedded the same way. Upstream's
/// `lyrics_to_syllables` routes Han characters to the Mandarin front end with an
/// empty lexicon, which skips them silently; loading the real lexicon (the file
/// the browser fetches) makes Han lyrics sing, one syllable per character group.
const MANDARIN_GZ: &[u8] = include_bytes!("../../../public/data/mandarin.txt.gz");

/// A Mandarin lexicon with its data loaded (empty if the data somehow fails,
/// which degrades Han lyrics to upstream's skip behaviour, nothing worse).
fn make_mandarin() -> MandarinLexicon {
    let mut zh = MandarinLexicon::new();
    let mut text = String::new();
    if flate2::read::GzDecoder::new(MANDARIN_GZ).read_to_string(&mut text).is_ok() {
        zh.load(&text);
    }
    zh
}

/// A G2P with the dictionary loaded (plain letter-to-sound if the data somehow fails).
fn make_g2p() -> EnglishG2P {
    let mut g2p = EnglishG2P::new();
    let mut text = String::new();
    if flate2::read::GzDecoder::new(CMUDICT_GZ).read_to_string(&mut text).is_ok() {
        g2p.load_dict(&text);
    }
    g2p
}

/// Lyrics text → syllables, the way the plug-in reads them. Numbers are spelled out first
/// ("4" → "four"): the syllable tokenizer only claims letters, so a bare number would
/// otherwise vanish from the lyrics without a sound.
#[cfg(test)]
fn convert_lyrics(g2p: &EnglishG2P, text: &str) -> Vec<Syllable> {
    convert_lyrics_zh(g2p, &MandarinLexicon::new(), text)
}

#[cfg(test)]
fn convert_lyrics_zh(g2p: &EnglishG2P, zh: &MandarinLexicon, text: &str) -> Vec<Syllable> {
    convert_lyrics_lang(g2p, zh, Lang::En, text)
}

/// Convert with an explicit Latin-script language (English / Turkish / Finnish / Spanish). Script-based
/// routing (pinyin, Korean, Russian, kana, Mandarin) works the same under every language;
/// only Latin-script text is read as `lang`.
fn convert_lyrics_lang(g2p: &EnglishG2P, zh: &MandarinLexicon, lang: Lang, text: &str) -> Vec<Syllable> {
    lyrics_in(&expand_numbers(text), g2p, zh, lang)
}

/// Lyrics converted and ranged on the caller's thread, waiting for the next render.
struct PendingLyrics {
    syllables: Vec<Syllable>,
    ranges: Vec<(u32, u32)>,
}

/// What crosses between the UI thread and the audio thread: the not-yet-applied lyrics and
/// the byte ranges of the applied ones (what the highlight reads). Held only for a swap or a
/// copy, never across a render or a conversion.
#[derive(Default)]
struct Ipc {
    pending: Option<PendingLyrics>,
    ranges: Vec<(u32, u32)>,
}

/// The note whose vowel is sounding (the browser controller's `Sounding`, minus the roll).
struct Sounding {
    midi: u8,
    /// the syllable whose vowel sounds (a melisma keeps its parent's)
    syl: Syllable,
    /// this note's gestures carry `tag` (articulation, breath) and `tag + 1` (pitch, vibrato)
    tag: f64,
}

pub struct ChimeraHandle {
    engine: Engine,
    g2p: EnglishG2P,
    zh: MandarinLexicon,
    /// Latin-script lyrics language (English by default; Turkish / Finnish / Spanish selectable)
    lang: Lang,
    ipc: Mutex<Ipc>,
    // ---- audio-thread state (the Sing controller, ported from src/ui/singing.ts)
    syllables: Vec<Syllable>,
    /// the syllable the next note-on sings (wraps around the list, as the browser's does)
    cursor: usize,
    /// index of the syllable being sung, for the highlight (-1: none)
    current: AtomicI64,
    sounding: Option<Sounding>,
    /// keys down, oldest first
    keys: Vec<u8>,
    next_tag: f64,
    /// endings (glide, coda) that may still be playing: their tags
    tails: Vec<f64>,
    /// endings whose breath-out a following note must drop
    exhales_live: bool,
    // ---- parameters
    mode: u8,
    body: BodyMix,
    breathiness: f64,
    tension: f64,
    vibrato_cents: f64,
    /// P1..P4 as normalized values per creature (mode 1..4 in slots 0..3), first filled from
    /// the creature's defaults when the creature is first selected
    creature_norm: [Option<[f64; 4]>; 4],
}

impl ChimeraHandle {
    /// The syllable sung when the lyrics are empty: a plain "ah".
    fn ah() -> Syllable {
        Syllable {
            text: "ah".to_string(),
            onset: Vec::new(),
            nucleus: Segment { ipa: "ɑ".to_string(), stress: Some(1), ..Default::default() },
            coda: Vec::new(),
            melisma: None,
            word_end: true,
            phrase_end: false,
            ..Default::default()
        }
    }

    fn set_current(&self, i: i64) {
        self.current.store(i, Ordering::Relaxed);
    }

    /// Swap in the pending lyrics, if any (render start, audio thread).
    fn apply_pending(&mut self) {
        let pending = {
            let mut ipc = self.ipc.lock().unwrap_or_else(|e| e.into_inner());
            ipc.pending.take()
        };
        let Some(p) = pending else { return };
        self.syllables = p.syllables;
        self.cursor = 0;
        self.set_current(-1);
        let mut ipc = self.ipc.lock().unwrap_or_else(|e| e.into_inner());
        ipc.ranges = p.ranges;
    }

    /// Breath level for a key velocity (MIDI scale), the browser's `breathFor`: 1 at 96.
    fn breath_for(velocity127: f64) -> f64 {
        0.62 + 0.4 * (velocity127 / 96.0).clamp(0.0, 1.0) + 0.12 * ((velocity127 - 96.0) / 31.0).max(0.0)
    }

    fn start_note(&mut self, syl: Syllable, midi: u8, velocity: f32) {
        let tag = self.next_tag;
        self.next_tag += 2.0;
        // earlier codas may finish, but their breath-out must not open the folds on this onset
        if self.exhales_live {
            for t in &self.tails {
                self.engine.release(t + 1.0);
            }
            self.exhales_live = false;
        }
        let legato_from = self.sounding.take().map(|from| {
            self.engine.release(from.tag);
            self.engine.release(from.tag + 1.0);
            LegatoFrom { syl: from.syl, midi: from.midi as f64 }
        });
        let opts = NoteOnOptions { body: self.body, vibrato: self.vibrato_cents, tag, legato_from };
        let mut gs = plan_note_on(&syl, midi as f64, &opts);
        let breath = Self::breath_for(velocity.clamp(0.0, 1.0) as f64 * 127.0);
        for g in &mut gs {
            if let Some(b) = g.targets.get(ControlKey::BREATH) {
                g.targets.set(ControlKey::BREATH, b * breath);
            }
        }
        self.engine.schedule(&gs, LEAD, false);
        self.sounding = Some(Sounding { midi, syl, tag });
    }

    /// The held vowel moves to a new pitch (melisma, or back to a key still down).
    fn glide(&mut self, midi: u8) {
        let (tag, vibrato) = match &self.sounding {
            Some(s) => (s.tag, self.vibrato_cents),
            None => return,
        };
        self.engine.release(tag + 1.0);
        let gs = plan_melisma(midi as f64, &MelismaOptions { vibrato, tag });
        self.engine.schedule(&gs, LEAD, false);
        if let Some(s) = &mut self.sounding {
            s.midi = midi;
        }
    }

    fn human_note_on(&mut self, midi: u8, velocity: f32) {
        self.keys.retain(|&k| k != midi);
        self.keys.push(midi);
        if self.syllables.is_empty() {
            // no lyrics: every key sings "ah", and no syllable is current
            let ah = Self::ah();
            self.start_note(ah, midi, velocity);
            self.set_current(-1);
            return;
        }
        let i = self.cursor % self.syllables.len();
        let syl = self.syllables[i].clone();
        if syl.melisma == Some(true) && self.sounding.is_some() {
            self.glide(midi);
        } else if syl.melisma == Some(true) {
            // a melisma with nothing held: sing its parent's vowel again, without the onset
            let mut parent = Self::parent_of(&self.syllables, i);
            parent.onset.clear();
            self.start_note(parent, midi, velocity);
        } else {
            self.start_note(syl, midi, velocity);
        }
        self.set_current(i as i64);
        self.cursor = (i + 1) % self.syllables.len();
    }

    /// The syllable a melisma at index `i` continues.
    fn parent_of(syls: &[Syllable], i: usize) -> Syllable {
        for k in (0..=i).rev() {
            if syls[k].melisma != Some(true) {
                return syls[k].clone();
            }
        }
        Self::ah()
    }

    fn human_note_off(&mut self, midi: u8) {
        self.keys.retain(|&k| k != midi);
        let Some(s) = self.sounding.take() else { return };
        if s.midi != midi {
            // a key that is not sounding was released; the note plays on
            self.sounding = Some(s);
            return;
        }
        if let Some(&last) = self.keys.last() {
            // glide back to the key still down, on the same vowel
            self.sounding = Some(s);
            self.glide(last);
            return;
        }
        self.engine.release(s.tag);
        self.engine.release(s.tag + 1.0);
        self.set_current(-1);
        // a melisma comes next: this vowel carries on there, and the coda waits for the
        // chain's end
        if self.syllables.get(self.cursor).is_some_and(|sy| sy.melisma == Some(true)) {
            return;
        }
        let mut gs: Vec<Gesture> = plan_note_off(&s.syl, midi as f64, self.body);
        if gs.is_empty() {
            return;
        }
        let tag = self.next_tag;
        self.next_tag += 2.0;
        for g in &mut gs {
            g.tag = Some(if g.label_str() == EXHALE_LABEL { tag + 1.0 } else { tag });
        }
        self.engine.schedule(&gs, LEAD, false);
        self.tails.push(tag);
        if self.tails.len() > 8 {
            self.tails.remove(0); // long finished by now
        }
        self.exhales_live = true;
    }

    /// End whatever is sounding and forget the keys (a mode switch must not strand a note
    /// whose gestures belong to the voice just left).
    fn silence(&mut self) {
        if let Some(s) = self.sounding.take() {
            self.engine.release(s.tag);
            self.engine.release(s.tag + 1.0);
        }
        self.keys.clear();
        self.set_current(-1);
    }

    /// Push the human source state (P2..P4) into the engine as one patch.
    fn apply_source(&mut self) {
        let patch = SourcePatch {
            breathiness: Some(self.breathiness),
            tension: Some(self.tension),
            vibrato_depth: Some(self.vibrato_cents),
            vibrato_rate: Some(VIBRATO_RATE),
            ..Default::default()
        };
        self.engine.set_source(&patch);
    }

    /// The creature definition for a mode (1..4), if the mode is a creature.
    fn creature_def(mode: u8) -> Option<&'static CreatureDef> {
        CREATURE_IDS.get(mode.wrapping_sub(1) as usize).and_then(|id| creature_by_id(id))
    }

    /// The def indices P1..P4 drive: the first four params that are not pitch-role.
    fn mapped_params(def: &CreatureDef) -> Vec<usize> {
        def.params.iter().enumerate().filter(|(_, p)| p.role != Some(ParamRole::Pitch)).map(|(i, _)| i).take(4).collect()
    }

    fn denorm(p: &ParamDef, v: f64) -> f64 {
        let v = v.clamp(0.0, 1.0);
        if p.log == Some(true) && p.min > 0.0 && p.max > 0.0 {
            (p.min.ln() + v * (p.max.ln() - p.min.ln())).exp()
        } else {
            p.min + v * (p.max - p.min)
        }
    }

    /// The normalized position of a param's default (used when a creature is first chosen).
    fn norm_of_default(p: &ParamDef) -> f64 {
        if p.max <= p.min {
            return 0.0;
        }
        let v = if p.log == Some(true) && p.min > 0.0 && p.default > 0.0 {
            (p.default.ln() - p.min.ln()) / (p.max.ln() - p.min.ln())
        } else {
            (p.default - p.min) / (p.max - p.min)
        };
        v.clamp(0.0, 1.0)
    }
}

// ------------------------------------------------------------------ the C ABI

/// Create a handle for a voice at `sample_rate` Hz. The engine parses its data tables here,
/// off the audio path. Free with [`chimera_free`].
#[unsafe(no_mangle)]
pub extern "C" fn chimera_new(sample_rate: f64) -> *mut ChimeraHandle {
    let mut h = Box::new(ChimeraHandle {
        engine: Engine::new(sample_rate),
        g2p: make_g2p(),
        zh: make_mandarin(),
        lang: Lang::En,
        ipc: Mutex::new(Ipc::default()),
        syllables: Vec::new(),
        cursor: 0,
        current: AtomicI64::new(-1),
        sounding: None,
        keys: Vec::new(),
        next_tag: 2.0,
        tails: Vec::new(),
        exhales_live: false,
        mode: MODE_HUMAN,
        body: BodyMix::new(0.0, 0.0),
        // the browser's starting points: the engine's own default source, and the Sing
        // panel's default vibrato of 35 cents
        breathiness: 0.15,
        tension: 0.5,
        vibrato_cents: 35.0,
        creature_norm: [None; 4],
    });
    h.apply_source();
    Box::into_raw(h)
}

/// # Safety
/// `h` must come from [`chimera_new`] and not be used afterwards. Null is a no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_free(h: *mut ChimeraHandle) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

/// Render `frames` mono samples into `out`. Pending lyrics are applied first.
///
/// # Safety
/// `h` must be a live handle; `out` must be writable for `frames` samples. Null: no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_render(h: *mut ChimeraHandle, out: *mut f32, frames: usize) {
    if h.is_null() || out.is_null() {
        return;
    }
    let h = unsafe { &mut *h };
    h.apply_pending();
    let buf = unsafe { std::slice::from_raw_parts_mut(out, frames) };
    h.engine.render(buf);
}

/// A key goes down. In Human mode the next syllable is sung (a velocity of 0 is a note-off,
/// as MIDI uses it); in a creature mode the creature's first call plays at the key's pitch.
/// `velocity` is normalized 0..1.
///
/// # Safety
/// `h` must be a live handle. Null: no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_note_on(h: *mut ChimeraHandle, midi: u8, velocity: f32) {
    if h.is_null() {
        return;
    }
    let h = unsafe { &mut *h };
    if velocity <= 0.0 {
        chimera_note_off_impl(h, midi);
        return;
    }
    if h.mode == MODE_HUMAN {
        h.human_note_on(midi, velocity);
    } else {
        h.engine.play_call(0, Some(midi_to_hz(midi as f64)), Some(velocity.clamp(0.0, 1.0) as f64));
    }
}

fn chimera_note_off_impl(h: &mut ChimeraHandle, midi: u8) {
    if h.mode == MODE_HUMAN {
        h.human_note_off(midi);
    } else {
        h.engine.stop_call();
    }
}

/// A key comes up.
///
/// # Safety
/// `h` must be a live handle. Null: no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_note_off(h: *mut ChimeraHandle, midi: u8) {
    if h.is_null() {
        return;
    }
    let h = unsafe { &mut *h };
    chimera_note_off_impl(h, midi);
}

/// Select the voice: 0 Human, 1 Songbird, 2 Seal, 3 Alligator, 4 Elephant. A creature starts
/// from its own defaults, with P1..P4 then re-applied (they keep the values last set for that
/// creature). Other values are ignored.
///
/// # Safety
/// `h` must be a live handle. Null: no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_set_mode(h: *mut ChimeraHandle, mode: u8) {
    if h.is_null() {
        return;
    }
    let h = unsafe { &mut *h };
    if mode > 4 || mode == h.mode {
        return;
    }
    if h.mode != MODE_HUMAN {
        h.engine.stop_call();
    }
    h.silence();
    h.mode = mode;
    if mode == MODE_HUMAN {
        h.engine.set_creature(None, &[]);
        return;
    }
    let Some(def) = ChimeraHandle::creature_def(mode) else { return };
    let defaults: Vec<(usize, f64)> = def.params.iter().enumerate().map(|(i, p)| (i, p.default)).collect();
    h.engine.set_creature(Some(def), &defaults);
    // P1..P4 for this creature: the stored values, or the defaults' positions on first entry
    let slot = &mut h.creature_norm[(mode - 1) as usize];
    if slot.is_none() {
        let mapped = ChimeraHandle::mapped_params(def);
        let mut norm = [0.0; 4];
        for (k, &pi) in mapped.iter().enumerate() {
            norm[k] = ChimeraHandle::norm_of_default(&def.params[pi]);
        }
        *slot = Some(norm);
    }
    let norm = slot.unwrap();
    let values: Vec<(usize, f64)> = ChimeraHandle::mapped_params(def).iter().enumerate().map(|(k, &pi)| (pi, ChimeraHandle::denorm(&def.params[pi], norm[k]))).collect();
    if !values.is_empty() {
        h.engine.set_creature_params(&values);
    }
}

/// Set one of the four parameters, normalized 0..1. In Human mode: 0 body (male → female →
/// child), 1 breathiness, 2 tension, 3 vibrato depth. In a creature mode the four drive that
/// creature's first four non-pitch params, each across its own range (log params log-wise).
///
/// # Safety
/// `h` must be a live handle. Null: no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_set_param(h: *mut ChimeraHandle, index: u8, value: f64) {
    if h.is_null() || index > 3 {
        return;
    }
    let h = unsafe { &mut *h };
    let v = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
    if h.mode == MODE_HUMAN {
        match index {
            0 => {
                let body = if v <= 0.5 {
                    BodyMix::new(v * 2.0, 0.0)
                } else {
                    BodyMix::new(1.0 - (v - 0.5) * 2.0, (v - 0.5) * 2.0)
                };
                if body != h.body {
                    h.body = body;
                    h.engine.set_body(body);
                }
            }
            1 => {
                if v != h.breathiness {
                    h.breathiness = v;
                    h.apply_source();
                }
            }
            2 => {
                if v != h.tension {
                    h.tension = v;
                    h.apply_source();
                }
            }
            _ => {
                let cents = v * VIBRATO_MAX_CENTS;
                if cents != h.vibrato_cents {
                    h.vibrato_cents = cents;
                    h.apply_source();
                    // a depth change reaches the note being held, not just the next one
                    // (upstream #168, engine 30f0e93)
                    h.engine.set_sung_vibrato(cents);
                }
            }
        }
        return;
    }
    // creature mode
    let Some(def) = ChimeraHandle::creature_def(h.mode) else { return };
    let mapped = ChimeraHandle::mapped_params(def);
    let Some(&pi) = mapped.get(index as usize) else { return };
    let slot = &mut h.creature_norm[(h.mode - 1) as usize];
    let norm = slot.get_or_insert([0.0; 4]);
    if norm[index as usize] == v {
        return;
    }
    norm[index as usize] = v;
    h.engine.set_creature_params(&[(pi, ChimeraHandle::denorm(&def.params[pi], v))]);
}

/// Replace the lyrics. The text is converted to syllables here, on the caller's thread (at
/// most [`MAX_SYLLABLES`]); the swap itself — and the cursor's reset to the first syllable —
/// happens at the next [`chimera_render`].
///
/// # Safety
/// `h` must be a live handle; `text_utf8` a valid NUL-terminated UTF-8 string. Null: no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_set_lyrics(h: *mut ChimeraHandle, text_utf8: *const c_char) {
    if h.is_null() || text_utf8.is_null() {
        return;
    }
    let h = unsafe { &mut *h };
    let text = unsafe { CStr::from_ptr(text_utf8) }.to_string_lossy().into_owned();
    let mut syllables = convert_lyrics_lang(&h.g2p, &h.zh, h.lang, &text);
    syllables.truncate(MAX_SYLLABLES);
    let ranges = compute_ranges(&text, &syllables);
    let mut ipc = h.ipc.lock().unwrap_or_else(|e| e.into_inner());
    ipc.pending = Some(PendingLyrics { syllables, ranges });
}

/// Select the language Latin-script lyrics are read as: 0 English (default), 1 Turkish,
/// 2 Finnish, 3 Spanish. Other scripts (kana, Cyrillic, Hangul, Han, toned pinyin) route
/// by script regardless. Takes effect at the next [`chimera_set_lyrics`] — the plug-in
/// re-applies the current lyrics after a change.
///
/// # Safety
/// `h` must be a live handle. Null: no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_set_language(h: *mut ChimeraHandle, code: u8) {
    if h.is_null() {
        return;
    }
    let h = unsafe { &mut *h };
    h.lang = match code {
        1 => Lang::Tr,
        2 => Lang::Fi,
        3 => Lang::Es,
        _ => Lang::En,
    };
}

/// How many syllables the applied lyrics have (0 before the first swap lands).
///
/// # Safety
/// `h` must be a live handle. Null: 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_syllable_count(h: *mut ChimeraHandle) -> usize {
    if h.is_null() {
        return 0;
    }
    let h = unsafe { &*h };
    h.ipc.lock().unwrap_or_else(|e| e.into_inner()).ranges.len()
}

/// The UTF-8 byte range (start, end) of syllable `i` in the lyrics text it came from, for the
/// editor's highlight. Best-effort: a syllable that could not be located shares its
/// predecessor's range. Returns false when `i` is out of range (or on null arguments).
///
/// # Safety
/// `h` must be a live handle; `start`/`end` writable. Null: false.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_syllable_range(h: *mut ChimeraHandle, i: usize, start: *mut u32, end: *mut u32) -> bool {
    if h.is_null() || start.is_null() || end.is_null() {
        return false;
    }
    let h = unsafe { &*h };
    let ipc = h.ipc.lock().unwrap_or_else(|e| e.into_inner());
    let Some(&(s, e)) = ipc.ranges.get(i) else { return false };
    unsafe {
        *start = s;
        *end = e;
    }
    true
}

/// The index of the syllable being sung now, or -1 when none is.
///
/// # Safety
/// `h` must be a live handle. Null: -1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_current_syllable(h: *mut ChimeraHandle) -> i64 {
    if h.is_null() {
        return -1;
    }
    let h = unsafe { &*h };
    h.current.load(Ordering::Relaxed)
}

/// Back to the first syllable; nothing is current until the next note-on. (A lyrics swap via
/// [`chimera_set_lyrics`] resets the same way when it lands.)
///
/// # Safety
/// `h` must be a live handle. Null: no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_reset_lyrics(h: *mut ChimeraHandle) {
    if h.is_null() {
        return;
    }
    let h = unsafe { &mut *h };
    h.cursor = 0;
    h.set_current(-1);
}

/// Choose the syllable the next note-on sings (audio thread, like
/// [`chimera_note_on`]). The index wraps around the lyrics, exactly as the
/// cursor's own advance does, so any value is safe. This is what lets a host
/// map timeline positions to syllables: the plug-in sets the cursor from its
/// position table before each note-on instead of relying on play order.
///
/// # Safety
/// `h` must be a live handle. Null: no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_set_cursor(h: *mut ChimeraHandle, index: usize) {
    if h.is_null() {
        return;
    }
    let h = unsafe { &mut *h };
    h.cursor = index;
}

/// The syllable the next note-on will sing (audio thread) — the cursor,
/// wrapped — or -1 when the lyrics are empty (every note-on then sings a
/// plain "ah" and no syllable is current). A host recording which syllable a
/// note-on used reads this just before the note-on.
///
/// # Safety
/// `h` must be a live handle. Null: -1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chimera_cursor(h: *mut ChimeraHandle) -> i64 {
    if h.is_null() {
        return -1;
    }
    let h = unsafe { &*h };
    if h.syllables.is_empty() {
        return -1;
    }
    (h.cursor % h.syllables.len()) as i64
}

// ------------------------------------------------------------------ lyric ranges

/// Byte ranges of the syllables in their source text, found in order: each syllable's text is
/// searched for from where the previous one matched (case-sensitively first, then not). A
/// syllable written "~" (a melisma, or a spelling the splitter could not place) maps to the
/// next `-`/`~` character; anything not found reuses the previous range. Ranges are
/// best-effort — the highlight tolerates the odd miss — so a failed search stops the scan
/// rather than letting repeated failures re-scan the whole text per syllable.
fn compute_ranges(text: &str, syllables: &[Syllable]) -> Vec<(u32, u32)> {
    let mut ranges = Vec::with_capacity(syllables.len());
    let mut prev: (u32, u32) = (0, 0);
    let mut pos = 0usize;
    let mut scan_live = true;
    let mut dash_live = true;
    for syl in syllables {
        let needle = syl.text.as_str();
        let found = if needle == "~" || needle.is_empty() {
            if dash_live {
                match find_dash(text, pos) {
                    Some(r) => {
                        pos = r.1 as usize;
                        Some(r)
                    }
                    None => {
                        dash_live = false;
                        None
                    }
                }
            } else {
                None
            }
        } else if scan_live {
            match find_sub(text, pos, needle) {
                Some(r) => {
                    pos = r.1 as usize;
                    Some(r)
                }
                None => {
                    scan_live = false;
                    None
                }
            }
        } else {
            None
        };
        match found {
            Some(r) => {
                prev = r;
                ranges.push(r);
            }
            None => ranges.push(prev),
        }
    }
    ranges
}

/// Find `needle` in `text` at or after byte `from`: an exact match first, then a
/// case-insensitive one. Returns the byte range.
fn find_sub(text: &str, from: usize, needle: &str) -> Option<(u32, u32)> {
    if needle.is_empty() || from > text.len() {
        return None;
    }
    if let Some(off) = text[from..].find(needle) {
        let s = from + off;
        return Some((s as u32, (s + needle.len()) as u32));
    }
    let nchars = needle.chars().count();
    let mut start = from;
    while start < text.len() {
        if !text.is_char_boundary(start) {
            start += 1;
            continue;
        }
        let window: String = text[start..].chars().take(nchars).collect();
        if window.chars().count() == nchars && window.chars().zip(needle.chars()).all(|(a, b)| a.to_lowercase().eq(b.to_lowercase())) {
            return Some((start as u32, (start + window.len()) as u32));
        }
        start += text[start..].chars().next().map_or(1, |c| c.len_utf8());
    }
    None
}

/// The first `-` or `~` at or after byte `from`, as a one-byte range.
fn find_dash(text: &str, from: usize) -> Option<(u32, u32)> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'-' || bytes[i] == b'~' {
            return Some((i as u32, (i + 1) as u32));
        }
        i += 1;
    }
    None
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;
    use chimera::phonetics::sing::NoteOnOptions;

    fn seg(ipa: &str) -> Segment {
        Segment { ipa: ipa.to_string(), ..Default::default() }
    }

    #[test]
    fn dictionary_is_loaded() {
        assert!(make_g2p().is_loaded());
    }

    /// Regression: with no dictionary loaded, "the" read as [θ] (silent e), "he" as [h] and
    /// so on — no vowel, no syllable, and the word silently vanished from the song.
    #[test]
    fn function_words_survive() {
        let g2p = make_g2p();
        let syls = convert_lyrics(&g2p, "the he she we be");
        assert_eq!(syls.len(), 5);
        assert_eq!(syls[0].nucleus.ipa, "ə");
    }

    /// Regression: the lyric tokenizer claims only letters, so a number made no syllable at
    /// all until the text was number-expanded first.
    #[test]
    fn numbers_are_sung() {
        let g2p = make_g2p();
        assert_eq!(convert_lyrics(&g2p, "4").len(), 1);
        assert_eq!(convert_lyrics(&g2p, "sing 4 me").len(), 3);
    }

    /// Upstream 720b241 routes lyrics by script: Japanese kana sing one mora per
    /// syllable with no lexicon at all.
    #[test]
    fn japanese_kana_are_sung() {
        let g2p = make_g2p();
        let syls = convert_lyrics(&g2p, "さくら");
        assert_eq!(syls.len(), 3);
    }

    /// Han characters need the loaded Mandarin lexicon: with an empty one they are
    /// skipped (upstream's `lyrics_to_syllables` behaviour), with
    /// [`make_mandarin`]'s they sing.
    #[test]
    fn han_lyrics_need_the_mandarin_lexicon() {
        let g2p = make_g2p();
        assert_eq!(convert_lyrics(&g2p, "送别").len(), 0);
        let zh = make_mandarin();
        assert_eq!(convert_lyrics_zh(&g2p, &zh, "送别").len(), 2);
    }

    /// The whole C-ABI path the editor uses: lyrics in, syllables applied at the next
    /// render. "the" alone used to convert to zero syllables (and sing a bare "ah").
    #[test]
    fn abi_lyrics_path() {
        let h = chimera_new(48_000.0);
        assert!(!h.is_null());
        let text = std::ffi::CString::new("the 4").unwrap();
        unsafe {
            chimera_set_lyrics(h, text.as_ptr());
            let mut buf = vec![0.0f32; 512];
            chimera_render(h, buf.as_mut_ptr(), buf.len());
            assert_eq!(chimera_syllable_count(h), 2);
            chimera_free(h);
        }
    }

    /// Position mapping support (1.5.0): the plug-in can choose the syllable a
    /// note-on sings, and can read back which syllable the next note-on is
    /// about to use. "twinkle twinkle little star" syllabifies to 7.
    #[test]
    fn set_cursor_picks_the_syllable() {
        let h = chimera_new(48_000.0);
        assert!(!h.is_null());
        let text = std::ffi::CString::new("twinkle twinkle little star").unwrap();
        unsafe {
            chimera_set_lyrics(h, text.as_ptr());
            let mut buf = vec![0.0f32; 512];
            chimera_render(h, buf.as_mut_ptr(), buf.len());
            assert_eq!(chimera_syllable_count(h), 7);
            assert_eq!(chimera_cursor(h), 0);
            chimera_set_cursor(h, 5);
            assert_eq!(chimera_cursor(h), 5);
            chimera_note_on(h, 60, 1.0);
            assert_eq!(chimera_current_syllable(h), 5);
            assert_eq!(chimera_cursor(h), 6); // advanced past the sung syllable
            chimera_note_off(h, 60);
            // an out-of-range cursor wraps, like the cursor's own advance
            chimera_set_cursor(h, 9);
            assert_eq!(chimera_cursor(h), 2);
            chimera_free(h);
        }
    }

    /// The Latin-script language selector: Finnish and Turkish lyrics convert through
    /// their own front ends when selected (upstream #188 added Finnish; Turkish was
    /// already in the engine but unreachable from the FFI).
    #[test]
    fn language_selector_routes_latin_lyrics() {
        let h = chimera_new(48_000.0);
        assert!(!h.is_null());
        unsafe {
            let mut buf = vec![0.0f32; 512];
            // Finnish: "Suomi" is suo-mi, 2 syllables
            chimera_set_language(h, 2);
            let fi = std::ffi::CString::new("Suomi").unwrap();
            chimera_set_lyrics(h, fi.as_ptr());
            chimera_render(h, buf.as_mut_ptr(), buf.len());
            assert_eq!(chimera_syllable_count(h), 2);
            // Turkish: "güzel" is gü-zel, 2 syllables
            chimera_set_language(h, 1);
            let tr = std::ffi::CString::new("güzel").unwrap();
            chimera_set_lyrics(h, tr.as_ptr());
            chimera_render(h, buf.as_mut_ptr(), buf.len());
            assert_eq!(chimera_syllable_count(h), 2);
            // Spanish: "hola" is o-la, 2 syllables
            chimera_set_language(h, 3);
            let es = std::ffi::CString::new("hola").unwrap();
            chimera_set_lyrics(h, es.as_ptr());
            chimera_render(h, buf.as_mut_ptr(), buf.len());
            assert_eq!(chimera_syllable_count(h), 2);
            // script routing still wins under any selection: kana under Spanish
            let jp = std::ffi::CString::new("さくら").unwrap();
            chimera_set_lyrics(h, jp.as_ptr());
            chimera_render(h, buf.as_mut_ptr(), buf.len());
            assert_eq!(chimera_syllable_count(h), 3);
            chimera_free(h);
        }
    }

    /// A vibrato-depth change while a note is held goes through the engine's live
    /// path (upstream #168) instead of only being stored for the next note.
    #[test]
    fn vibrato_change_while_held_is_safe() {
        let h = chimera_new(48_000.0);
        assert!(!h.is_null());
        let text = std::ffi::CString::new("la la la").unwrap();
        unsafe {
            chimera_set_lyrics(h, text.as_ptr());
            let mut buf = vec![0.0f32; 512];
            chimera_render(h, buf.as_mut_ptr(), buf.len());
            chimera_note_on(h, 60, 1.0);
            chimera_render(h, buf.as_mut_ptr(), buf.len());
            chimera_set_param(h, 3, 0.9); // vibrato depth up, mid-note
            chimera_render(h, buf.as_mut_ptr(), buf.len());
            chimera_set_param(h, 3, 0.0); // and back off, mid-note
            chimera_render(h, buf.as_mut_ptr(), buf.len());
            chimera_note_off(h, 60);
            chimera_free(h);
        }
    }

    /// The plug-in once re-aligned live note-on plans so the vowel started at the note
    /// (1.1.0, for DAW-grid singing); 1.3.0 reverted that at the user's request, so plans
    /// are scheduled exactly as the planner lays them out. This pins what the revert
    /// relies on: for "stra" the planner puts the held vowel well after time 0 (breath
    /// lead + onset consonants first), and there is deliberately no re-alignment step in
    /// this crate — `start_note` schedules the plan verbatim with the browser's lead.
    #[test]
    fn note_on_keeps_upstream_timing() {
        let syl = Syllable {
            text: "stra".to_string(),
            onset: vec![seg("s"), seg("t"), seg("ɹ")],
            nucleus: Segment { ipa: "ɑ".to_string(), stress: Some(1), ..Default::default() },
            coda: Vec::new(),
            melisma: None,
            word_end: true,
            phrase_end: false,
            ..Default::default()
        };
        let body = BodyMix::new(0.0, 0.0);
        let opts = NoteOnOptions { body, vibrato: 35.0, tag: 2.0, legato_from: None };
        let gs = plan_note_on(&syl, 69.0, &opts);
        let vowel = gs.iter().filter(|g| is_vowel(g.label_str(), body)).map(|g| g.t0).last().unwrap();
        assert!(vowel > 0.05, "upstream plan should place the vowel after its onsets, got {vowel}");
        assert_eq!(LEAD, 0.006);
    }
}
