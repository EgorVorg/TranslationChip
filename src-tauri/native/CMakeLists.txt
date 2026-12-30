cmake_minimum_required(VERSION 3.20)
project(ct2_shim LANGUAGES CXX)

# Native prerequisites (CTranslate2 runtime + import library, CTranslate2 and
# SentencePiece headers, static SentencePiece library) are prepared by
# scripts/prepare-native.ps1 into <repo>/.native. build.rs passes the same
# values explicitly; the cache defaults below make a standalone build work too.
set(CT2_NATIVE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../.native" CACHE PATH
    "Directory containing the prepared native dependencies")
set(CT2_INCLUDE_DIR "${CT2_NATIVE_DIR}/include" CACHE PATH
    "Directory with ctranslate2, half_float, nlohmann and sentencepiece headers")
set(SP_INCLUDE_DIR "${CT2_INCLUDE_DIR}/sentencepiece" CACHE PATH
    "Directory with SentencePiece headers")
set(CT2_IMPORT_LIB "${CT2_NATIVE_DIR}/lib/ctranslate2.lib" CACHE FILEPATH
    "Import library generated from ctranslate2.dll")
set(SP_LIB "${CT2_NATIVE_DIR}/lib/sentencepiece.lib" CACHE FILEPATH
    "Static SentencePiece library")

foreach(required IN ITEMS
    "${CT2_INCLUDE_DIR}/ctranslate2/translator.h"
    "${SP_INCLUDE_DIR}/sentencepiece_processor.h"
    "${CT2_IMPORT_LIB}"
    "${SP_LIB}")
  if(NOT EXISTS "${required}")
    message(FATAL_ERROR
      "Missing native dependency: ${required}. Run scripts/prepare-native.ps1 first.")
  endif()
endforeach()

add_library(ct2_shim SHARED
  ct2_shim.cpp
  ct2_shim.h
)

target_compile_features(ct2_shim PRIVATE cxx_std_17)
target_compile_definitions(ct2_shim PRIVATE CT2_SHIM_BUILDING WIN32_LEAN_AND_MEAN NOMINMAX)
target_compile_options(ct2_shim PRIVATE /W4 /permissive- /utf-8)
target_include_directories(ct2_shim PRIVATE
  "${CMAKE_CURRENT_SOURCE_DIR}"
)
# Third-party headers are not warning-clean under /W4.
target_include_directories(ct2_shim SYSTEM PRIVATE
  "${CT2_INCLUDE_DIR}"
  "${SP_INCLUDE_DIR}"
)
target_link_libraries(ct2_shim PRIVATE "${CT2_IMPORT_LIB}" "${SP_LIB}")

# The runtime DLLs shipped with CTranslate2 and the static SentencePiece
# library use the release dynamic CRT (/MD); keep the shim on the same CRT.
set_target_properties(ct2_shim PROPERTIES
  PREFIX ""
  OUTPUT_NAME "ct2_shim"
  MSVC_RUNTIME_LIBRARY "MultiThreadedDLL"
)
