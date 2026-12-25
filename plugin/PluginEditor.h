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

#include "PluginProcessor.h"

//==============================================================================
// One-line read-only strip under the lyrics editor: the applied lyrics with
// " | " between adjacent syllables, and the syllable being sung highlighted
// (the same pale-yellow band as the editor) and pinned to the strip's left
// edge — the line jumps sideways as the singing advances. It always shows
// the segmentation, regardless of the editor's display toggle.
class SegmentsStrip : public juce::Component
{
public:
    struct Run
    {
        juce::String text;
        int syllable = -1; // -1: gap or separator between syllables
        float width = 0.0f;
    };

    void setRuns (std::vector<Run> newRuns);
    void setCurrentSyllable (int index);
    void paint (juce::Graphics& g) override;
    void resized() override { updateScroll(); }

private:
    void updateScroll();

    juce::Font font { juce::FontOptions (16.0f) };
    std::vector<Run> runs;
    int current = -1;
    float scrollX = 0.0f;
    float totalWidth = 0.0f;
};

//==============================================================================
// Minimal editor (520x490 at 100%): a lyrics text box with an "Update" button,
// the Voice selector, the four generic sliders whose labels follow the
// selected voice, and an ADSR-style envelope section (Attack / Decay /
// Sustain / Release, a plug-in-side gain stage). The CHIMERA copyright line
// sits at the bottom right. While a note sings, the current syllable is
// highlighted in the lyrics; the highlight follows playback unless the user
// has actually edited the text (follow pauses on a real text change only —
// never on focus or clicks — and resumes when Update applies the text).
//
// The "Syllables" toggle on the Lyrics row switches the editor between the
// plain lyrics and a segmented display with " | " between adjacent
// syllables; it is user-controlled only (Update never changes it, and its
// default is the plain display). Under the lyrics box, the Segments strip
// always shows the applied lyrics segmented, one line, with the singing
// syllable highlighted.
//
// The "Position Map" row under the lyrics box controls the processor's
// position -> syllable map: while the host plays, note-on positions are
// recorded with the syllables they sang, so playback from anywhere sings the
// syllable belonging to that position. "Freeze" stops the recording (the map
// is only read); "Clear" empties it. The map and the freeze state are saved
// with the project.
//
// The whole UI lives in `content`, a child component of fixed 520x490 that is
// drawn through a scale transform; the editor itself is sized 520*f x 464*f,
// and the AU wrapper grows the host window to match (its EditorCompHolder
// follows the editor's bounds). The scale selector offers 100/125/150% and
// the choice is kept in the processor's state, so it is saved with the
// project.
class ChimeraAudioProcessorEditor : public juce::AudioProcessorEditor,
                                    private juce::TextEditor::Listener,
                                    private juce::Timer
{
public:
    explicit ChimeraAudioProcessorEditor (ChimeraAudioProcessor& processor);
    ~ChimeraAudioProcessorEditor() override;

    void paint (juce::Graphics&) override;
    void resized() override;

private:
    static constexpr int kBaseWidth = 520;
    static constexpr int kBaseHeight = 490;

    void timerCallback() override;
    void textEditorTextChanged (juce::TextEditor&) override;

    void layoutControls();
    void applyScale (float factor, bool store);
    void applyFromEditor();
    void refreshSliderLabels (int modeIndex);
    void refreshStatus (int syllableCount, int current);
    void updateHighlight (int current);
    static int charCountOfUtf8Prefix (const std::string& utf8, juce::uint32 byteOffset);

    // ---- syllable segmentation display ----
    /** True while the editor text, separators stripped, equals the applied lyrics. */
    bool editorMatchesCanonical() const;
    /** Remove the display-only " | " separators (and any stray '|') before applying. */
    static juce::String stripSeparators (const juce::String& text);
    /** Set the editor text without treating it as a user edit. */
    void setEditorDisplayText (const juce::String& text);
    /** The Segments strip is one line: collapse a gap's whitespace runs
        (line breaks included) to single spaces so words never glue together. */
    static juce::String segmentsGapText (const juce::String& gap);
    /** (Re)build the Segments strip and, in segmented mode, the editor display,
        from the applied lyrics and their syllable ranges. Stays pending while
        the ranges are not available yet. */
    void rebuildSegmentation();

    ChimeraAudioProcessor& processor;

    juce::Component content;
    float uiScale = 1.0f;

    juce::Label lyricsCaption;
    juce::TextEditor lyricsEditor;
    juce::TextButton updateButton;
    juce::Label statusLabel;
    juce::ComboBox scaleBox;
    juce::TextButton syllableToggle;
    juce::Label mapCaption;
    juce::TextButton freezeToggle;
    juce::TextButton mapClearButton;
    juce::Label segmentsCaption;
    SegmentsStrip segmentsStrip;

    // Segmentation display state (editor session only; not saved).
    bool segmentedMode = false;     // the toggle: editor shows " | " separators
    bool displaySegmented = false;  // the editor text currently is the segmented rendering
    bool segRebuildPending = true;  // strip/display not yet built for the applied lyrics
    bool applyingDisplay = false;   // guard: programmatic setText is not a user edit
    std::vector<juce::Range<int>> displayRanges; // syllable char ranges in the segmented text

    juce::Label voiceLabel;
    juce::ComboBox voiceBox;
    std::unique_ptr<juce::ComboBoxParameterAttachment> voiceAttachment;

    // Latin-script lyrics language (English / Turkish / Finnish / Spanish); the
    // processor owns the value and saves it with the project.
    juce::Label langCaption;
    juce::ComboBox langBox;

    juce::Label paramLabels[4];
    juce::Slider paramSliders[4];
    std::unique_ptr<juce::SliderParameterAttachment> sliderAttachments[4];

    juce::Label envCaption;
    juce::Label envLabels[4];
    juce::Slider envSliders[4];
    std::unique_ptr<juce::SliderParameterAttachment> envAttachments[4];

    juce::Label copyrightLabel;

    int lastModeShown = -1;
    int lastHighlighted = -2; // -2: nothing applied yet

    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR (ChimeraAudioProcessorEditor)
};
