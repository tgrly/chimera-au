cmake_minimum_required (VERSION 3.22)

project (ChimeraAU VERSION 1.7.0 LANGUAGES C CXX)

# Default to the M1 build machine's architecture; packaging passes
# -DCMAKE_OSX_ARCHITECTURES="arm64;x86_64" for the universal build.
set (CMAKE_OSX_ARCHITECTURES "arm64" CACHE STRING "Mac architectures")
set (CMAKE_CXX_STANDARD 17)
set (CMAKE_CXX_STANDARD_REQUIRED ON)

if (NOT DEFINED JUCE_PATH)
    set (JUCE_PATH "$ENV{HOME}/JUCE")
endif()
add_subdirectory (${JUCE_PATH} JUCE)

if (NOT DEFINED CHIMERA_DIR)
    set (CHIMERA_DIR "$ENV{HOME}/chimera-vocal-synth")
endif()

# The FFI static library to link; packaging overrides this with the universal
# (lipo-merged) archive.
if (NOT DEFINED CHIMERA_FFI_LIB)
    set (CHIMERA_FFI_LIB "${CHIMERA_DIR}/target/release/libchimera_ffi.a")
endif()

juce_add_plugin (ChimeraAU
    COMPANY_NAME "ChimeraAU"
    BUNDLE_ID "local.chimera.au"
    PLUGIN_MANUFACTURER_CODE Chmr
    PLUGIN_CODE Chm1
    FORMATS AU
    PRODUCT_NAME "ChimeraAU"
    IS_SYNTH TRUE
    NEEDS_MIDI_INPUT TRUE
    NEEDS_MIDI_OUTPUT FALSE
    IS_MIDI_EFFECT FALSE
    COPY_PLUGIN_AFTER_BUILD TRUE)

target_sources (ChimeraAU PRIVATE
    PluginProcessor.cpp
    PluginEditor.cpp)

target_include_directories (ChimeraAU PRIVATE
    "${CHIMERA_DIR}/crates/chimera-ffi")

target_compile_definitions (ChimeraAU PUBLIC
    JUCE_WEB_BROWSER=0
    JUCE_USE_CURL=0
    JUCE_VST3_CAN_REPLACE_VST2=0)

target_link_libraries (ChimeraAU PRIVATE
    "${CHIMERA_FFI_LIB}"
    juce::juce_audio_utils
    juce::juce_recommended_config_flags)

# System pieces the Rust static library's std runtime expects on macOS
# (JUCE already brings CoreFoundation/CoreAudio etc.).
if (APPLE)
    target_link_libraries (ChimeraAU PRIVATE
        "-framework Security"
        iconv)
endif()
