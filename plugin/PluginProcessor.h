/*
    ChimeraAU - the CHIMERA vocal synth as an Audio Unit plug-in.

    Copyright (C) 2026  the ChimeraAU contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU Affero General Public License as published
    by the Free Software Foundation, either version 3 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU Affero General Public License for more details.

    You should have received a copy of the GNU Affero General Public License
    along with this program.  If not, see <https://www.gnu.org/licenses/>.
*/

#pragma once

#include <juce_audio_processors/juce_audio_processors.h>

#include <atomic>
#include <map>
#include <mutex>
#include <vector>

extern "C" {
#include "chimera_ffi.h"
}

//==============================================================================
// Thin JUCE wrapper over the chimera-ffi C ABI. All musical behaviour lives in
// the Rust side; this class moves MIDI + parameters in and audio out, and owns
// the canonical lyrics string.
//
// Threading follows the FFI header: render / note on-off / set_mode /
// set_param are called from the audio thread only (processBlock, and
// prepareToPlay before rendering starts). set_lyrics and the syllable readers
// are UI-thread safe in the FFI; here they are additionally funnelled through
// ffiMutex so they can never race chimera_free() in releaseResources().
class ChimeraAudioProcessor : public juce::AudioProcessor
{
public:
    ChimeraAudioProcessor();
    ~ChimeraAudioProcessor() override;

    //==========================================================================
    void prepareToPlay (double sampleRate, int samplesPerBlock) override;
    void releaseResources() override;
    bool isBusesLayoutSupported (const BusesLayout& layouts) const override;
    void processBlock (juce::AudioBuffer<float>&, juce::MidiBuffer&) override;

    juce::AudioProcessorEditor* createEditor() override;
    bool hasEditor() const override { return true; }

    const juce::String getName() const override { return "ChimeraAU"; }
    bool acceptsMidi() const override { return true; }
    bool producesMidi() const override { return false; }
    bool isMidiEffect() const override { return false; }
    double getTailLengthSeconds() const override { return 3.0; }

    int getNumPrograms() override { return 1; }
    int getCurrentProgram() override { return 0; }
    void setCurrentProgram (int) override {}
    const juce::String getProgramName (int) override { return {}; }
    void changeProgramName (int, const juce::String&) override {}

    void getStateInformation (juce::MemoryBlock& destData) override;
    void setStateInformation (const void* data, int sizeInBytes) override;

    //==========================================================================
    juce::AudioProcessorValueTreeState apvts;

    // ---- editor-facing API (message thread) ----
    juce::String getLyrics() const;
    /** Store the text and hand it to the engine (takes effect at next render). */
    void applyLyrics (const juce::String& text);
    int syllableCount() const;
    /** Index of the syllable being sung, or -1. */
    int currentSyllable() const;
    /** UTF-8 byte range of syllable `index` in the applied lyrics text. */
    bool syllableByteRange (int index, juce::uint32& start, juce::uint32& end) const;

    /** The editor sets this while the user is editing; the highlight then waits. */
    std::atomic<bool> followPaused { false };

    /** Editor window scale (1.0 / 1.25 / 1.5), chosen in the editor; saved with the project. */
    std::atomic<float> uiScale { 1.0f };

    /** Latin-script lyrics language: 0 English, 1 Turkish, 2 Finnish, 3 Spanish (the FFI's
        chimera_set_language codes). Kana / Cyrillic / Hangul / Han / toned
        pinyin lyrics route by script regardless. Saved with the project. */
    std::atomic<int> lyricsLang { 0 };
    /** Set the language, push it to the engine, and re-convert the current lyrics. */
    void setLyricsLanguage (int code);

    // ---- position -> syllable map (Human mode) ----
    // While the host plays, each note-on's timeline position (in PPQ ticks)
    // is recorded with the syllable it sang; a later note-on at a recorded
    // position sings that syllable again, wherever playback started. Frozen,
    // the map is only read. Both the map and the frozen flag are saved with
    // the project; applying new lyrics clears the map.
    bool positionMapFrozen() const { return posMapFrozen.load(); }
    void setPositionMapFrozen (bool frozen) { posMapFrozen = frozen; }
    int positionMapSize();
    void clearPositionMap();

private:
    static juce::AudioProcessorValueTreeState::ParameterLayout createParameterLayout();
    static juce::String loadInitialLyrics();
    void renderSegment (juce::AudioBuffer<float>& buffer, ChimeraHandle* handle, int start, int count);
    /** Consult (and, unless frozen, extend) the position map for a note-on at
        PPQ tick `tick`; `occurrence` counts note-ons at that same tick within
        the block (chords sing consecutive syllables). Sets the FFI cursor when
        the position is recorded. Audio thread only. */
    void applyPositionMap (ChimeraHandle* handle, juce::int64 tick, int occurrence);

    // The map itself: audio thread extends/reads it, the message thread reads
    // it for state saving and clears it — always under posMapMutex.
    std::map<juce::int64, int> posMap;
    mutable std::mutex posMapMutex;
    std::atomic<bool> posMapFrozen { false };

    // ---- ADSR-style output envelope (audio thread only) ----
    // A per-note gain stage over the engine's rendered output: attack on note
    // on, decay to the sustain level, release when the last held note ends.
    // Defaults (5 ms / 250 ms / 100% / 800 ms) are transparent by design.
    enum class EnvPhase { idle, attack, decay, sustain, release };
    void envNoteOn();
    void envNoteOff();
    void applyEnvelope (juce::AudioBuffer<float>& buffer, int start, int count);
    EnvPhase envPhase = EnvPhase::idle;
    float envLevel = 0.0f;
    float envReleaseFrom = 0.0f;
    int heldNotes = 0;
    std::atomic<float>* envParams[4] = { nullptr, nullptr, nullptr, nullptr };

    mutable std::mutex ffiMutex;
    ChimeraHandle* uiHandle = nullptr;    // guarded by ffiMutex
    ChimeraHandle* audioHandle = nullptr; // audio thread only

    mutable std::mutex lyricsMutex;
    juce::String lyrics;

    std::vector<float> scratch; // mono render buffer, sized in prepareToPlay

    // last values pushed to the FFI from the audio thread (-1 forces a first push)
    int lastMode = -1;
    float lastParams[4] = { -1.0f, -1.0f, -1.0f, -1.0f };

    std::atomic<float>* modeParam = nullptr;
    std::atomic<float>* paramValues[4] = { nullptr, nullptr, nullptr, nullptr };

    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR (ChimeraAudioProcessor)
};
