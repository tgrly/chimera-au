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

#include "PluginProcessor.h"
#include "PluginEditor.h"

//==============================================================================
ChimeraAudioProcessor::ChimeraAudioProcessor()
    : AudioProcessor (BusesProperties().withOutput ("Output", juce::AudioChannelSet::stereo(), true)),
      apvts (*this, nullptr, "Parameters", createParameterLayout()),
      lyrics (loadInitialLyrics())
{
    modeParam = apvts.getRawParameterValue ("mode");
    paramValues[0] = apvts.getRawParameterValue ("p1");
    paramValues[1] = apvts.getRawParameterValue ("p2");
    paramValues[2] = apvts.getRawParameterValue ("p3");
    paramValues[3] = apvts.getRawParameterValue ("p4");
    envParams[0] = apvts.getRawParameterValue ("envA");
    envParams[1] = apvts.getRawParameterValue ("envD");
    envParams[2] = apvts.getRawParameterValue ("envS");
    envParams[3] = apvts.getRawParameterValue ("envR");
}

ChimeraAudioProcessor::~ChimeraAudioProcessor()
{
    releaseResources();
}

juce::AudioProcessorValueTreeState::ParameterLayout ChimeraAudioProcessor::createParameterLayout()
{
    juce::AudioProcessorValueTreeState::ParameterLayout layout;

    layout.add (std::make_unique<juce::AudioParameterChoice>(
        juce::ParameterID { "mode", 1 }, "Voice",
        juce::StringArray { "Human", "Songbird", "Seal", "Alligator", "Elephant" }, 0));

    // Defaults reproduce the FFI handle's own starting state (see chimera-ffi
    // lib.rs): breathiness and tension map 1:1 from the normalized value, so
    // 0.15 / 0.5 are the engine's defaults; vibrato is v * 80 cents with a
    // 35-cent default -> 35/80. Body is the exception: the project spec picks
    // 0.25 (halfway male -> female) rather than the FFI's male (0.0).
    layout.add (std::make_unique<juce::AudioParameterFloat>(
        juce::ParameterID { "p1", 1 }, "Body",
        juce::NormalisableRange<float> (0.0f, 1.0f), 0.25f));
    layout.add (std::make_unique<juce::AudioParameterFloat>(
        juce::ParameterID { "p2", 1 }, "Breathiness",
        juce::NormalisableRange<float> (0.0f, 1.0f), 0.15f));
    layout.add (std::make_unique<juce::AudioParameterFloat>(
        juce::ParameterID { "p3", 1 }, "Tension",
        juce::NormalisableRange<float> (0.0f, 1.0f), 0.5f));
    layout.add (std::make_unique<juce::AudioParameterFloat>(
        juce::ParameterID { "p4", 1 }, "Vibrato",
        juce::NormalisableRange<float> (0.0f, 1.0f), 35.0f / 80.0f));

    // ADSR-style output envelope (a gain stage over the rendered output, in
    // the processor). Attack/decay/release are milliseconds with a skew for
    // fine control at the short end; sustain is a percentage. The defaults
    // are transparent by design: sustain at 100% makes the decay inaudible,
    // the 5 ms attack hides inside the engine's own onset ramp, and the
    // 800 ms release only gently fades the engine's natural tail.
    const auto msRange = [] (float maxMs)
    {
        return juce::NormalisableRange<float> (0.0f, maxMs, 0.1f, 0.35f);
    };
    // Whole-number strings from the parameters themselves, so the editor
    // boxes and the host's own readouts show "5 ms", not "5.0".
    const auto wholeNumber = [] (float v, int) { return juce::String (juce::roundToInt (v)); };
    const auto msAttributes = juce::AudioParameterFloatAttributes()
                                  .withStringFromValueFunction (wholeNumber)
                                  .withLabel ("ms");
    layout.add (std::make_unique<juce::AudioParameterFloat>(
        juce::ParameterID { "envA", 1 }, "Attack", msRange (1000.0f), 5.0f, msAttributes));
    layout.add (std::make_unique<juce::AudioParameterFloat>(
        juce::ParameterID { "envD", 1 }, "Decay", msRange (2000.0f), 250.0f, msAttributes));
    layout.add (std::make_unique<juce::AudioParameterFloat>(
        juce::ParameterID { "envS", 1 }, "Sustain",
        juce::NormalisableRange<float> (0.0f, 100.0f, 0.1f), 100.0f,
        juce::AudioParameterFloatAttributes().withStringFromValueFunction (wholeNumber).withLabel ("%")));
    layout.add (std::make_unique<juce::AudioParameterFloat>(
        juce::ParameterID { "envR", 1 }, "Release", msRange (3000.0f), 800.0f, msAttributes));

    return layout;
}

juce::String ChimeraAudioProcessor::loadInitialLyrics()
{
    const auto file = juce::File::getSpecialLocation (juce::File::userHomeDirectory)
                          .getChildFile ("Music/ChimeraAU/lyrics.txt");
    if (file.existsAsFile())
    {
        const auto text = file.loadFileAsString().trim();
        if (text.isNotEmpty())
            return text;
    }
    return "twinkle twinkle little star";
}

//==============================================================================
void ChimeraAudioProcessor::prepareToPlay (double sampleRate, int samplesPerBlock)
{
    // Lock order everywhere: ffiMutex first, then lyricsMutex.
    std::lock_guard<std::mutex> ffiLock (ffiMutex);

    if (uiHandle != nullptr)
    {
        chimera_free (uiHandle);
        uiHandle = nullptr;
        audioHandle = nullptr;
    }

    auto* handle = chimera_new (sampleRate);
    uiHandle = handle;
    audioHandle = handle;

    if (handle != nullptr)
    {
        // UI-safe call; the swap lands at the first render. Mode and params are
        // pushed by the first processBlock (change detection starts cold).
        const auto text = getLyrics();
        chimera_set_lyrics (handle, text.toRawUTF8());
    }

    scratch.assign ((size_t) juce::jmax (samplesPerBlock, 1), 0.0f);
    lastMode = -1;
    for (auto& v : lastParams)
        v = -1.0f;

    envPhase = EnvPhase::idle;
    envLevel = 0.0f;
    envReleaseFrom = 0.0f;
    heldNotes = 0;
}

void ChimeraAudioProcessor::releaseResources()
{
    std::lock_guard<std::mutex> ffiLock (ffiMutex);
    if (uiHandle != nullptr)
    {
        chimera_free (uiHandle);
        uiHandle = nullptr;
        audioHandle = nullptr;
    }
}

bool ChimeraAudioProcessor::isBusesLayoutSupported (const BusesLayout& layouts) const
{
    const auto out = layouts.getMainOutputChannelSet();
    return out == juce::AudioChannelSet::mono() || out == juce::AudioChannelSet::stereo();
}

void ChimeraAudioProcessor::renderSegment (juce::AudioBuffer<float>& buffer,
                                           ChimeraHandle* handle, int start, int count)
{
    // The engine is block-size independent; render in scratch-sized chunks.
    const int chunkSize = (int) scratch.size();
    int done = 0;
    while (done < count)
    {
        const int n = juce::jmin (chunkSize, count - done);
        chimera_render (handle, scratch.data(), (size_t) n);
        for (int ch = 0; ch < buffer.getNumChannels(); ++ch)
            buffer.copyFrom (ch, start + done, scratch.data(), n);
        done += n;
    }
    applyEnvelope (buffer, start, count);
}

//==============================================================================
// ADSR-style output envelope. The engine has no master amplitude envelope of
// its own (each gesture carries its own activation curve), so the plug-in
// shapes the rendered output with a classic four-stage gain: every note on
// (re)starts the attack from the current level, and the release begins only
// when the last held note is released, matching the mono engine's behaviour
// of gliding back to a key that is still down.
void ChimeraAudioProcessor::envNoteOn()
{
    ++heldNotes;
    envPhase = EnvPhase::attack;
}

void ChimeraAudioProcessor::envNoteOff()
{
    if (heldNotes > 0)
        --heldNotes;
    if (heldNotes == 0 && envPhase != EnvPhase::idle)
    {
        envReleaseFrom = envLevel;
        envPhase = EnvPhase::release;
    }
}

void ChimeraAudioProcessor::applyEnvelope (juce::AudioBuffer<float>& buffer, int start, int count)
{
    if (envPhase == EnvPhase::idle)
    {
        // No note held and the release has run out: the envelope owns the
        // output level, so anything the engine still whispers is cut.
        for (int ch = 0; ch < buffer.getNumChannels(); ++ch)
            buffer.clear (ch, start, count);
        return;
    }

    const double sr = getSampleRate();
    const float sustain = envParams[2]->load() * 0.01f;
    const float attackMs = envParams[0]->load();
    const float decayMs = envParams[1]->load();
    const float releaseMs = envParams[3]->load();
    const float attackStep = attackMs > 0.05f ? (float) (1.0 / (attackMs * 0.001 * sr)) : 1.0f;
    const float decayStep = decayMs > 0.05f ? (float) ((1.0f - sustain) / (decayMs * 0.001 * sr)) : 1.0f;
    const float releaseStep = releaseMs > 0.05f ? (float) (envReleaseFrom / (releaseMs * 0.001 * sr)) : 1.0f;

    for (int i = 0; i < count; ++i)
    {
        switch (envPhase)
        {
            case EnvPhase::attack:
                envLevel += attackStep;
                if (envLevel >= 1.0f)
                {
                    envLevel = 1.0f;
                    envPhase = EnvPhase::decay;
                }
                break;
            case EnvPhase::decay:
                envLevel -= decayStep;
                if (envLevel <= sustain)
                {
                    envLevel = sustain;
                    envPhase = EnvPhase::sustain;
                }
                break;
            case EnvPhase::sustain:
                envLevel = sustain;
                break;
            case EnvPhase::release:
                envLevel -= releaseStep;
                if (envLevel <= 0.0f)
                {
                    envLevel = 0.0f;
                    envPhase = EnvPhase::idle;
                }
                break;
            case EnvPhase::idle:
                envLevel = 0.0f;
                break;
        }

        const float g = envLevel;
        for (int ch = 0; ch < buffer.getNumChannels(); ++ch)
            buffer.getWritePointer (ch)[start + i] *= g;
    }
}

void ChimeraAudioProcessor::processBlock (juce::AudioBuffer<float>& buffer, juce::MidiBuffer& midi)
{
    juce::ScopedNoDenormals noDenormals;

    for (int i = getTotalNumInputChannels(); i < getTotalNumOutputChannels(); ++i)
        buffer.clear (i, 0, buffer.getNumSamples());

    auto* handle = audioHandle;
    const int numSamples = buffer.getNumSamples();
    if (handle == nullptr)
    {
        buffer.clear();
        return;
    }

    // Parameter change detection: push only what moved since the last block.
    const int mode = (int) std::lround (modeParam->load());
    if (mode != lastMode)
    {
        chimera_set_mode (handle, (juce::uint8) juce::jlimit (0, 4, mode));
        lastMode = mode;
    }
    for (int i = 0; i < 4; ++i)
    {
        const float v = paramValues[i]->load();
        if (v != lastParams[i])
        {
            chimera_set_param (handle, (juce::uint8) i, (double) v);
            lastParams[i] = v;
        }
    }

    // Split the block at MIDI event positions; the engine applies commands
    // between renders, so events take effect at their sample offset.
    int pos = 0;
    for (const auto metadata : midi)
    {
        const int eventPos = metadata.samplePosition;
        if (eventPos > pos)
        {
            renderSegment (buffer, handle, pos, eventPos - pos);
            pos = eventPos;
        }

        const auto msg = metadata.getMessage();
        if (msg.isNoteOn())
        {
            chimera_note_on (handle, (juce::uint8) msg.getNoteNumber(), msg.getFloatVelocity());
            envNoteOn();
        }
        else if (msg.isNoteOff())
        {
            chimera_note_off (handle, (juce::uint8) msg.getNoteNumber());
            envNoteOff();
        }
    }
    if (pos < numSamples)
        renderSegment (buffer, handle, pos, numSamples - pos);
}

//==============================================================================
juce::AudioProcessorEditor* ChimeraAudioProcessor::createEditor()
{
    return new ChimeraAudioProcessorEditor (*this);
}

void ChimeraAudioProcessor::getStateInformation (juce::MemoryBlock& destData)
{
    auto state = apvts.copyState();
    if (auto xml = state.createXml())
    {
        xml->setAttribute ("lyrics", getLyrics());
        xml->setAttribute ("uiScale", (double) uiScale.load());
        copyXmlToBinary (*xml, destData);
    }
}

void ChimeraAudioProcessor::setStateInformation (const void* data, int sizeInBytes)
{
    auto xml = getXmlFromBinary (data, sizeInBytes);
    if (xml != nullptr && xml->hasTagName (apvts.state.getType()))
    {
        apvts.replaceState (juce::ValueTree::fromXml (*xml));
        if (xml->hasAttribute ("lyrics"))
            applyLyrics (xml->getStringAttribute ("lyrics"));
        if (xml->hasAttribute ("uiScale"))
        {
            const double v = xml->getDoubleAttribute ("uiScale", 1.0);
            uiScale = v >= 1.4 ? 1.5f : (v >= 1.1 ? 1.25f : 1.0f);
        }
    }
}

//==============================================================================
juce::String ChimeraAudioProcessor::getLyrics() const
{
    std::lock_guard<std::mutex> lock (lyricsMutex);
    return lyrics;
}

void ChimeraAudioProcessor::applyLyrics (const juce::String& text)
{
    std::lock_guard<std::mutex> ffiLock (ffiMutex);
    {
        std::lock_guard<std::mutex> lyricsLock (lyricsMutex);
        lyrics = text;
    }
    if (uiHandle != nullptr)
        chimera_set_lyrics (uiHandle, text.toRawUTF8());
}

int ChimeraAudioProcessor::syllableCount() const
{
    std::lock_guard<std::mutex> lock (ffiMutex);
    return (int) chimera_syllable_count (uiHandle);
}

int ChimeraAudioProcessor::currentSyllable() const
{
    std::lock_guard<std::mutex> lock (ffiMutex);
    return (int) chimera_current_syllable (uiHandle);
}

bool ChimeraAudioProcessor::syllableByteRange (int index, juce::uint32& start, juce::uint32& end) const
{
    std::lock_guard<std::mutex> lock (ffiMutex);
    return chimera_syllable_range (uiHandle, (size_t) juce::jmax (index, 0), &start, &end);
}

//==============================================================================
juce::AudioProcessor* JUCE_CALLTYPE createPluginFilter()
{
    return new ChimeraAudioProcessor();
}
