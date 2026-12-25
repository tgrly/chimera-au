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

#include "PluginEditor.h"

namespace
{
// Slider labels per voice: Human's four, then each creature's first four
// non-pitch ParamDef labels in definition order (matching the FFI mapping).
const char* const kSliderLabels[5][4] = {
    { "Body", "Breathiness", "Tension", "Vibrato" },
    { "Right voice interval", "Left ↔ both ↔ right", "Drive (pure → raspy)", "Labial tension" },
    { "Pulse rate", "Pulsing depth", "Pulse duty", "Brightness" },
    { "Bifurcation (period doubling → chaos)", "Breath pressure", "Mouth opening", "Nasal passage" },
    { "Rumble ↔ trumpet", "Trumpet valve pitch", "Breath pressure", "Mouth ↔ trunk" },
};
} // namespace

//==============================================================================
ChimeraAudioProcessorEditor::ChimeraAudioProcessorEditor (ChimeraAudioProcessor& p)
    : AudioProcessorEditor (&p), processor (p), updateButton ("Update")
{
    uiScale = processor.uiScale.load();
    addAndMakeVisible (content);
    content.setBounds (0, 0, kBaseWidth, kBaseHeight);

    lyricsCaption.setText ("Lyrics (English text / IPA)", juce::dontSendNotification);
    lyricsCaption.setFont (juce::Font (juce::FontOptions (12.0f)));
    content.addAndMakeVisible (lyricsCaption);

    lyricsEditor.setMultiLine (true);
    lyricsEditor.setReturnKeyStartsNewLine (true);
    lyricsEditor.setScrollbarsShown (true);
    lyricsEditor.setPopupMenuEnabled (true);
    // Strong pale-yellow band for the syllable being sung.
    lyricsEditor.setColour (juce::TextEditor::highlightColourId, juce::Colour (0xffffd94d));
    lyricsEditor.setColour (juce::TextEditor::highlightedTextColourId, juce::Colours::black);
    lyricsEditor.setText (processor.getLyrics(), false);
    lyricsEditor.addListener (this);
    content.addAndMakeVisible (lyricsEditor);

    updateButton.onClick = [this] { applyFromEditor(); };
    content.addAndMakeVisible (updateButton);

    statusLabel.setFont (juce::Font (juce::FontOptions (13.0f)));
    content.addAndMakeVisible (statusLabel);

    // Window scale: the whole content is drawn through this factor (see the
    // header). The combo lists the factors as percentages.
    scaleBox.addItemList (juce::StringArray { "100%", "125%", "150%" }, 1);
    scaleBox.setSelectedId (uiScale >= 1.4f ? 3 : (uiScale >= 1.1f ? 2 : 1), juce::dontSendNotification);
    scaleBox.onChange = [this]
    {
        const int id = scaleBox.getSelectedId();
        applyScale (id == 3 ? 1.5f : (id == 2 ? 1.25f : 1.0f), true);
    };
    content.addAndMakeVisible (scaleBox);

    // Syllable display toggle (the Lyrics row). User-controlled only: its
    // default is off (plain lyrics) and Update never changes it; flipping it
    // re-renders the editor text with or without " | " separators.
    syllableToggle.setButtonText ("Syllables");
    syllableToggle.setClickingTogglesState (true);
    syllableToggle.setToggleState (false, juce::dontSendNotification);
    syllableToggle.onClick = [this]
    {
        segmentedMode = syllableToggle.getToggleState();
        if (! segmentedMode)
        {
            // Back to the plain display: restore the applied text, unless the
            // user has unapplied edits (never destroy those).
            if (editorMatchesCanonical())
            {
                setEditorDisplayText (processor.getLyrics());
                displaySegmented = false;
                displayRanges.clear();
            }
            else
            {
                segRebuildPending = true;
            }
        }
        else if (editorMatchesCanonical())
        {
            rebuildSegmentation();
        }
        else
        {
            segRebuildPending = true; // takes effect once the text is applied
        }
    };
    content.addAndMakeVisible (syllableToggle);

    // Position map controls (their own row under the lyrics box). Freeze is
    // a toggle mirroring the processor's flag (the timer re-syncs it, e.g.
    // after a project load); Clear empties the map so the next play-through
    // records a fresh one.
    mapCaption.setText ("Position Map", juce::dontSendNotification);
    mapCaption.setFont (juce::Font (juce::FontOptions (12.0f)));
    content.addAndMakeVisible (mapCaption);

    freezeToggle.setButtonText ("Freeze");
    freezeToggle.setClickingTogglesState (true);
    freezeToggle.setToggleState (processor.positionMapFrozen(), juce::dontSendNotification);
    freezeToggle.onClick = [this] { processor.setPositionMapFrozen (freezeToggle.getToggleState()); };
    content.addAndMakeVisible (freezeToggle);

    mapClearButton.setButtonText ("Clear");
    mapClearButton.onClick = [this] { processor.clearPositionMap(); };
    content.addAndMakeVisible (mapClearButton);

    segmentsCaption.setText ("Segments", juce::dontSendNotification);
    segmentsCaption.setFont (juce::Font (juce::FontOptions (12.0f)));
    content.addAndMakeVisible (segmentsCaption);

    content.addAndMakeVisible (segmentsStrip);

    voiceLabel.setText ("Voice", juce::dontSendNotification);
    voiceLabel.setJustificationType (juce::Justification::centredLeft);
    content.addAndMakeVisible (voiceLabel);

    voiceBox.addItemList (juce::StringArray { "Human", "Songbird", "Seal", "Alligator", "Elephant" }, 1);
    content.addAndMakeVisible (voiceBox);
    if (auto* modeParam = processor.apvts.getParameter ("mode"))
        voiceAttachment = std::make_unique<juce::ComboBoxParameterAttachment> (*modeParam, voiceBox);

    // Lyrics language for Latin-script text (kana / Cyrillic / Hangul / Han /
    // toned pinyin route by script whatever this says). Changing it
    // re-converts the applied lyrics at once.
    langCaption.setText ("Lang", juce::dontSendNotification);
    langCaption.setJustificationType (juce::Justification::centredLeft);
    content.addAndMakeVisible (langCaption);

    langBox.addItemList (juce::StringArray { "English", "Turkish", "Finnish", "Spanish" }, 1);
    langBox.setSelectedId (processor.lyricsLang.load() + 1, juce::dontSendNotification);
    langBox.onChange = [this]
    {
        const int id = langBox.getSelectedId();
        if (id >= 1)
            processor.setLyricsLanguage (id - 1);
    };
    content.addAndMakeVisible (langBox);

    for (int i = 0; i < 4; ++i)
    {
        paramLabels[i].setJustificationType (juce::Justification::centredLeft);
        paramLabels[i].setFont (juce::Font (juce::FontOptions (13.0f)));
        content.addAndMakeVisible (paramLabels[i]);

        paramSliders[i].setSliderStyle (juce::Slider::LinearHorizontal);
        paramSliders[i].setTextBoxStyle (juce::Slider::TextBoxRight, false, 46, 20);
        paramSliders[i].setPopupDisplayEnabled (false, false, this);
        content.addAndMakeVisible (paramSliders[i]);

        if (auto* param = processor.apvts.getParameter ("p" + juce::String (i + 1)))
            sliderAttachments[i] = std::make_unique<juce::SliderParameterAttachment> (*param, paramSliders[i]);
    }

    envCaption.setText ("Envelope (ADSR)", juce::dontSendNotification);
    envCaption.setFont (juce::Font (juce::FontOptions (12.0f)));
    content.addAndMakeVisible (envCaption);

    {
        const char* const envNames[4] = { "Attack", "Decay", "Sustain", "Release" };
        const char* const envIds[4] = { "envA", "envD", "envS", "envR" };
        for (int i = 0; i < 4; ++i)
        {
            envLabels[i].setText (envNames[i], juce::dontSendNotification);
            envLabels[i].setJustificationType (juce::Justification::centredLeft);
            envLabels[i].setFont (juce::Font (juce::FontOptions (12.0f)));
            content.addAndMakeVisible (envLabels[i]);

            envSliders[i].setSliderStyle (juce::Slider::LinearHorizontal);
            envSliders[i].setTextBoxStyle (juce::Slider::TextBoxRight, false, 52, 20);
            envSliders[i].setTextValueSuffix (i == 2 ? " %" : " ms");
            envSliders[i].setNumDecimalPlacesToDisplay (0);
            envSliders[i].setPopupDisplayEnabled (false, false, this);
            content.addAndMakeVisible (envSliders[i]);

            if (auto* param = processor.apvts.getParameter (envIds[i]))
                envAttachments[i] = std::make_unique<juce::SliderParameterAttachment> (*param, envSliders[i]);
        }
    }

    // The engine is MIT-licensed (LICENSE in the CHIMERA repo); its condition
    // is that the copyright and permission notices travel with the software,
    // and the line sits on the editor itself at the user's request. Plain
    // ASCII on purpose: this UI has a history of non-ASCII text rendering as
    // mojibake in the host, and the LICENSE itself spells it "(c)".
    copyrightLabel.setText ("(c) 2026 Jameson Hodge - CHIMERA (MIT License)", juce::dontSendNotification);
    copyrightLabel.setFont (juce::Font (juce::FontOptions (10.0f)));
    copyrightLabel.setColour (juce::Label::textColourId, juce::Colour (0xff8a8a8a));
    copyrightLabel.setJustificationType (juce::Justification::centredRight);
    content.addAndMakeVisible (copyrightLabel);

    refreshSliderLabels ((int) std::lround (processor.apvts.getRawParameterValue ("mode")->load()));
    layoutControls();
    applyScale (uiScale, false);
    startTimer (70);
}

ChimeraAudioProcessorEditor::~ChimeraAudioProcessorEditor()
{
    stopTimer();
    lyricsEditor.removeListener (this);
}

//==============================================================================
void ChimeraAudioProcessorEditor::paint (juce::Graphics& g)
{
    g.fillAll (getLookAndFeel().findColour (juce::ResizableWindow::backgroundColourId));
}

void ChimeraAudioProcessorEditor::resized()
{
    // The content always lays out at the base size; the scale lives entirely
    // in its transform (set in applyScale).
    content.setBounds (0, 0, kBaseWidth, kBaseHeight);
}

void ChimeraAudioProcessorEditor::applyScale (float factor, bool store)
{
    uiScale = factor;
    if (store)
        processor.uiScale = factor;
    content.setTransform (juce::AffineTransform::scale (factor));
    setSize (juce::roundToInt (kBaseWidth * factor), juce::roundToInt (kBaseHeight * factor));
}

void ChimeraAudioProcessorEditor::layoutControls()
{
    lyricsCaption.setBounds (12, 6, 300, 16);
    syllableToggle.setBounds (318, 4, 92, 20);
    scaleBox.setBounds (424, 4, 84, 20);
    lyricsEditor.setBounds (12, 24, 496, 76);
    mapCaption.setBounds (12, 107, 104, 14);
    freezeToggle.setBounds (122, 103, 84, 22);
    mapClearButton.setBounds (214, 103, 84, 22);
    segmentsCaption.setBounds (12, 133, 120, 14);
    segmentsStrip.setBounds (12, 149, 496, 30);
    statusLabel.setBounds (12, 187, 372, 22);
    updateButton.setBounds (392, 186, 116, 24);

    voiceLabel.setBounds (12, 219, 60, 24);
    voiceBox.setBounds (76, 219, 220, 24);
    langCaption.setBounds (308, 219, 40, 24);
    langBox.setBounds (352, 219, 156, 24);

    const int rowY[4] = { 251, 283, 315, 347 };
    for (int i = 0; i < 4; ++i)
    {
        paramLabels[i].setBounds (12, rowY[i], 150, 24);
        paramSliders[i].setBounds (166, rowY[i], 342, 24);
    }

    envCaption.setBounds (12, 379, 200, 16);

    // 2x2 grid of label + compact slider under the voice sliders.
    const int cellX[2] = { 12, 266 };
    const int cellY[2] = { 401, 433 };
    for (int i = 0; i < 4; ++i)
    {
        const int x = cellX[i % 2];
        const int y = cellY[i / 2];
        envLabels[i].setBounds (x, y, 58, 24);
        envSliders[i].setBounds (x + 60, y, 182, 24);
    }

    copyrightLabel.setBounds (158, 465, 350, 14);
}

//==============================================================================
void ChimeraAudioProcessorEditor::textEditorTextChanged (juce::TextEditor&)
{
    if (applyingDisplay)
        return; // a programmatic re-render of the display, not an edit

    // Follow pauses ONLY on a genuine user edit: the box content no longer
    // matches the lyrics last applied to the engine. Focus, clicks and caret
    // moves never reach this callback, and a programmatic setText with the
    // applied text compares equal, so neither can pause the highlight.
    if (lyricsEditor.getText() != processor.getLyrics())
        processor.followPaused = true;
}

void ChimeraAudioProcessorEditor::applyFromEditor()
{
    auto text = lyricsEditor.getText();
    if (segmentedMode)
        text = stripSeparators (text); // separators are display-only

    processor.applyLyrics (text);
    processor.followPaused = false;
    lastHighlighted = -2; // re-apply the highlight for the new text
    segRebuildPending = true; // strip (and segmented display) rebuild once ranges land

    if (segmentedMode)
    {
        // Show the applied text plainly until its segmentation is available.
        setEditorDisplayText (text);
        displaySegmented = false;
        displayRanges.clear();
    }

    lyricsEditor.setCaretPosition (0); // also scrolls back to the top
}

void ChimeraAudioProcessorEditor::refreshSliderLabels (int modeIndex)
{
    const int m = juce::jlimit (0, 4, modeIndex);
    for (int i = 0; i < 4; ++i)
        paramLabels[i].setText (kSliderLabels[m][i], juce::dontSendNotification);
}

void ChimeraAudioProcessorEditor::refreshStatus (int syllableCount, int current)
{
    juce::String status = juce::String (syllableCount) + (syllableCount == 1 ? " syllable" : " syllables");
    if (current >= 0 && syllableCount > 0)
        status += "  Playing: " + juce::String (current + 1) + " / " + juce::String (syllableCount);
    const int mapSize = processor.positionMapSize();
    if (mapSize > 0)
    {
        status += "  Map: " + juce::String (mapSize);
        if (processor.positionMapFrozen())
            status += " frozen";
    }
    if (processor.followPaused.load())
        status += " (follow paused)";
    statusLabel.setText (status, juce::dontSendNotification);
}

int ChimeraAudioProcessorEditor::charCountOfUtf8Prefix (const std::string& utf8, juce::uint32 byteOffset)
{
    const auto* base = utf8.data();
    const juce::String prefix (juce::CharPointer_UTF8 (base),
                               juce::CharPointer_UTF8 (base + byteOffset));
    return prefix.length();
}

void ChimeraAudioProcessorEditor::updateHighlight (int current)
{
    if (current == lastHighlighted)
        return;
    lastHighlighted = current;

    if (current < 0)
    {
        lyricsEditor.setHighlightedRegion (juce::Range<int>());
        return;
    }

    if (displaySegmented)
    {
        // The editor text is the segmented rendering; its syllable ranges
        // were recorded when it was built.
        if (current < (int) displayRanges.size())
            lyricsEditor.setHighlightedRegion (displayRanges[(size_t) current]);
        return;
    }

    juce::uint32 byteStart = 0, byteEnd = 0;
    if (! processor.syllableByteRange (current, byteStart, byteEnd))
        return;

    // The FFI ranges are UTF-8 byte offsets into the applied lyrics; the
    // editor's text is the same string whenever follow is on.
    const auto utf8 = processor.getLyrics().toStdString();
    if (byteEnd > utf8.size())
        return;

    const int charStart = charCountOfUtf8Prefix (utf8, byteStart);
    const int charEnd = charCountOfUtf8Prefix (utf8, byteEnd);
    if (charEnd > lyricsEditor.getText().length())
        return;

    // setHighlightedRegion moves the caret to the selection end internally,
    // which scrolls the highlighted syllable into view.
    lyricsEditor.setHighlightedRegion ({ charStart, charEnd });
}

void ChimeraAudioProcessorEditor::timerCallback()
{
    const int mode = (int) std::lround (processor.apvts.getRawParameterValue ("mode")->load());
    if (mode != lastModeShown)
    {
        refreshSliderLabels (mode);
        lastModeShown = mode;
    }

    const int count = processor.syllableCount();
    const int current = processor.currentSyllable();
    refreshStatus (count, current);

    // Keep the Freeze toggle in step with the processor (a project load can
    // change the flag behind the editor's back).
    if (freezeToggle.getToggleState() != processor.positionMapFrozen())
        freezeToggle.setToggleState (processor.positionMapFrozen(), juce::dontSendNotification);

    // Same for the lyrics language (a project load can change it too).
    if (langBox.getSelectedId() != processor.lyricsLang.load() + 1)
        langBox.setSelectedId (processor.lyricsLang.load() + 1, juce::dontSendNotification);

    if (segRebuildPending && editorMatchesCanonical())
        rebuildSegmentation();
    segmentsStrip.setCurrentSyllable (current);

    if (! processor.followPaused.load())
        updateHighlight (current);
    else
        lastHighlighted = -2; // re-apply when follow resumes
}

//==============================================================================
// Syllable segmentation display
//==============================================================================
bool ChimeraAudioProcessorEditor::editorMatchesCanonical() const
{
    return stripSeparators (lyricsEditor.getText()) == processor.getLyrics();
}

juce::String ChimeraAudioProcessorEditor::stripSeparators (const juce::String& text)
{
    // The segmented display inserts exactly " | "; remove those first, then
    // any stray '|' left by a partial edit of a separator. Spaces stay as
    // they are — the syllabifier ignores them either way.
    return text.replace (" | ", "").replace ("|", "");
}

void ChimeraAudioProcessorEditor::setEditorDisplayText (const juce::String& text)
{
    applyingDisplay = true;
    lyricsEditor.setText (text, false);
    applyingDisplay = false;
}

juce::String ChimeraAudioProcessorEditor::segmentsGapText (const juce::String& gap)
{
    // Collapse every whitespace run (line breaks included) to one space.
    juce::String out;
    bool pendingSpace = false;
    for (int i = 0; i < gap.length(); ++i)
    {
        const auto ch = gap[i];
        if (juce::CharacterFunctions::isWhitespace (ch))
        {
            pendingSpace = true;
            continue;
        }
        if (pendingSpace)
            out += ' ';
        pendingSpace = false;
        out += ch;
    }
    if (pendingSpace)
        out += ' ';
    if (out.isEmpty() && gap.isNotEmpty())
        out = " "; // an all-whitespace gap (e.g. a bare line break)
    return out;
}

void ChimeraAudioProcessorEditor::rebuildSegmentation()
{
    const auto canonical = processor.getLyrics();
    if (canonical.isEmpty())
    {
        segmentsStrip.setRuns ({});
        displayRanges.clear();
        displaySegmented = false;
        segRebuildPending = false;
        return;
    }

    const int count = processor.syllableCount();
    if (count <= 0)
        return; // lyrics not applied at a render yet; stay pending

    // The applied syllables' UTF-8 byte ranges in the canonical text (the
    // same ranges the highlight uses). Bail out — staying pending — while
    // any of them is unavailable.
    const auto utf8 = canonical.toStdString();
    std::vector<juce::Range<int>> charRanges;
    charRanges.reserve ((size_t) count);
    for (int i = 0; i < count; ++i)
    {
        juce::uint32 s = 0, e = 0;
        if (! processor.syllableByteRange (i, s, e))
            return;
        charRanges.push_back ({ charCountOfUtf8Prefix (utf8, s), charCountOfUtf8Prefix (utf8, e) });
    }

    // Walk the canonical text once: gaps (spaces, punctuation) pass through,
    // a " | " separator is inserted only where two syllable ranges touch —
    // inside a word. A word space already separates, so no separator there.
    // The strip is one line, so its copy of a gap collapses every whitespace
    // run (a line break included) to a single space; the editor text keeps
    // the original gap untouched.
    juce::String out;
    std::vector<juce::Range<int>> disp;
    std::vector<SegmentsStrip::Run> runs;
    const auto pushRun = [&runs] (const juce::String& t, int syl)
    {
        if (t.isNotEmpty())
            runs.push_back ({ t, syl, 0.0f });
    };

    int cursor = 0;
    for (int i = 0; i < count; ++i)
    {
        const int cs = charRanges[(size_t) i].getStart();
        const int ce = charRanges[(size_t) i].getEnd();
        if (cs > cursor)
        {
            const auto gap = canonical.substring (cursor, cs);
            out += gap;
            pushRun (segmentsGapText (gap), -1);
        }
        else if (i > 0 && cs == cursor)
        {
            out += " | ";
            pushRun (" | ", -1);
        }

        const int start = out.length();
        const auto sylText = canonical.substring (cs, ce);
        out += sylText;
        pushRun (sylText, i);
        disp.push_back ({ start, out.length() });
        cursor = ce;
    }
    if (cursor < canonical.length())
    {
        const auto tail = canonical.substring (cursor);
        out += tail;
        pushRun (segmentsGapText (tail), -1);
    }

    segmentsStrip.setRuns (std::move (runs));
    displayRanges = std::move (disp);
    segRebuildPending = false;

    if (segmentedMode && editorMatchesCanonical())
    {
        setEditorDisplayText (out);
        displaySegmented = true;
        lastHighlighted = -2; // char positions moved; re-apply the highlight
    }
    else
    {
        displaySegmented = false;
    }
}

//==============================================================================
void SegmentsStrip::setRuns (std::vector<Run> newRuns)
{
    runs = std::move (newRuns);
    totalWidth = 0.0f;
    for (auto& run : runs)
    {
        run.width = font.getStringWidthFloat (run.text);
        totalWidth += run.width;
    }
    scrollX = 0.0f;
    current = -1;
    repaint();
}

void SegmentsStrip::setCurrentSyllable (int index)
{
    if (index == current)
        return;
    current = index;
    updateScroll();
    repaint();
}

void SegmentsStrip::updateScroll()
{
    // The syllable being sung is pinned to the left edge of the strip; with
    // nothing singing, the line sits back at its start.
    if (current < 0)
    {
        scrollX = 0.0f;
        return;
    }

    float x = 0.0f;
    for (const auto& run : runs)
    {
        if (run.syllable == current)
        {
            scrollX = x;
            return;
        }
        x += run.width;
    }
}

void SegmentsStrip::paint (juce::Graphics& g)
{
    g.setColour (juce::Colour (0xff9ea8ad));
    g.drawRect (getLocalBounds().toFloat(), 1.0f);

    if (runs.empty())
        return;

    juce::Graphics::ScopedSaveState save (g);
    g.reduceClipRegion (getLocalBounds().reduced (1));
    g.setFont (font);

    float x = 8.0f - scrollX;
    const auto height = (float) getHeight();
    for (const auto& run : runs)
    {
        if (run.syllable >= 0 && run.syllable == current)
        {
            g.setColour (juce::Colour (0xffffd94d));
            g.fillRect (x - 1.0f, 3.0f, run.width + 2.0f, height - 6.0f);
            g.setColour (juce::Colours::black);
        }
        else
        {
            g.setColour (juce::Colours::white);
        }
        g.drawText (run.text, juce::Rectangle<float> (x, 0.0f, run.width + 2.0f, height),
                    juce::Justification::centredLeft, false);
        x += run.width;
    }
}
