// C ABI shim around CTranslate2 + SentencePiece for TranslationChip.
//
// The shim loads an INT8 CTranslate2 model directory that also contains
// source.spm and target.spm, tokenizes UTF-8 source text with the source
// SentencePiece model, translates with beam size 4 and detokenizes the result
// with the target SentencePiece model.

#include "ct2_shim.h"

#include <ctranslate2/translator.h>
#include <sentencepiece_processor.h>

#include <algorithm>
#include <cerrno>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <memory>
#include <new>
#include <stdexcept>
#include <string>
#include <vector>

namespace {

constexpr int kBeamSize = 4;
constexpr size_t kMaxDecodingLength = 256;

void set_error(char* err, size_t err_len, const std::string& message) {
  if (err == nullptr || err_len == 0) {
    return;
  }
  const size_t count = std::min(message.size(), err_len - 1);
  std::memcpy(err, message.data(), count);
  err[count] = '\0';
}

void clear_error(char* err, size_t err_len) {
  if (err != nullptr && err_len > 0) {
    err[0] = '\0';
  }
}

char* duplicate_string(const std::string& value) {
  char* buffer = static_cast<char*>(std::malloc(value.size() + 1));
  if (buffer == nullptr) {
    return nullptr;
  }
  std::memcpy(buffer, value.data(), value.size());
  buffer[value.size()] = '\0';
  return buffer;
}

std::string status_message(const sentencepiece::util::Status& status) {
  const std::string message = status.ToString();
  return message.empty() ? "unknown SentencePiece error" : message;
}

std::string read_file(const std::string& path) {
#ifdef _WIN32
  // SentencePiece's own file helpers use narrow streams unless it is built
  // with UNICODE/_UNICODE, which would interpret a UTF-8 path as ANSI on
  // Windows. Open the file through a UTF-8-aware filesystem path (which
  // becomes a wide path on Windows) and hand the serialized model to
  // SentencePiece instead of letting it open the path itself.
  std::ifstream file(std::filesystem::u8path(path), std::ios::binary);
#else
  std::ifstream file(path, std::ios::binary);
#endif
  if (!file) {
    throw std::runtime_error("failed to open " + path + ": " + std::strerror(errno));
  }
  std::string data((std::istreambuf_iterator<char>(file)), std::istreambuf_iterator<char>());
  if (file.bad()) {
    throw std::runtime_error("failed to read " + path);
  }
  return data;
}

void load_sentencepiece(sentencepiece::SentencePieceProcessor& processor,
                        const std::string& path) {
  const std::string serialized = read_file(path);
  const auto status = processor.LoadFromSerializedProto(serialized);
  if (!status.ok()) {
    throw std::runtime_error("failed to load " + path + ": " + status_message(status));
  }
}

}  // namespace

struct Ct2Shim {
  std::unique_ptr<ctranslate2::Translator> translator;
  sentencepiece::SentencePieceProcessor source;
  sentencepiece::SentencePieceProcessor target;
};

extern "C" Ct2Shim* ct2_shim_create(const char* model_dir, int threads, char* err,
                                    size_t err_len) {
  clear_error(err, err_len);
  try {
    if (model_dir == nullptr || model_dir[0] == '\0') {
      throw std::runtime_error("model directory is empty");
    }

    const std::string directory(model_dir);
    auto shim = std::make_unique<Ct2Shim>();

    load_sentencepiece(shim->source, directory + "/source.spm");
    load_sentencepiece(shim->target, directory + "/target.spm");

    ctranslate2::ReplicaPoolConfig config;
    config.num_threads_per_replica = static_cast<size_t>(threads > 0 ? threads : 1);

    shim->translator = std::make_unique<ctranslate2::Translator>(
        directory, ctranslate2::Device::CPU, ctranslate2::ComputeType::INT8,
        std::vector<int>{0}, /*tensor_parallel=*/false, config);

    return shim.release();
  } catch (const std::exception& error) {
    set_error(err, err_len, error.what());
    return nullptr;
  } catch (...) {
    set_error(err, err_len, "unknown error while loading the translation model");
    return nullptr;
  }
}

extern "C" void ct2_shim_free(Ct2Shim* shim) {
  delete shim;
}

extern "C" char* ct2_shim_translate(Ct2Shim* shim, const char* text, char* err,
                                    size_t err_len) {
  clear_error(err, err_len);
  try {
    if (shim == nullptr) {
      throw std::runtime_error("translation shim is null");
    }
    if (text == nullptr) {
      throw std::runtime_error("input text is null");
    }

    const std::string input(text);
    if (input.empty()) {
      return duplicate_string(std::string());
    }

    std::vector<std::string> source_tokens;
    const auto encode_status = shim->source.Encode(input, &source_tokens);
    if (!encode_status.ok()) {
      throw std::runtime_error("source tokenization failed: " +
                               status_message(encode_status));
    }
    if (source_tokens.empty()) {
      return duplicate_string(std::string());
    }

    // Marian tokenizers append the end-of-sentence token to the source
    // sentence. The converted OPUS-MT model has add_source_eos disabled, so
    // add it explicitly before translating.
    const int eos_id = shim->source.eos_id();
    if (eos_id >= 0) {
      source_tokens.push_back(shim->source.IdToPiece(eos_id));
    }

    ctranslate2::TranslationOptions options;
    options.beam_size = kBeamSize;
    options.max_decoding_length = kMaxDecodingLength;

    const std::vector<std::vector<std::string>> batch{source_tokens};
    const auto translations = shim->translator->translate_batch(batch, options);
    if (translations.empty()) {
      throw std::runtime_error("translation returned no results");
    }

    std::string output;
    const auto decode_status = shim->target.Decode(translations.front().output(), &output);
    if (!decode_status.ok()) {
      throw std::runtime_error("target detokenization failed: " +
                               status_message(decode_status));
    }

    char* result = duplicate_string(output);
    if (result == nullptr) {
      throw std::bad_alloc();
    }
    return result;
  } catch (const std::exception& error) {
    set_error(err, err_len, error.what());
    return nullptr;
  } catch (...) {
    set_error(err, err_len, "unknown error during translation");
    return nullptr;
  }
}

extern "C" void ct2_shim_free_string(char* str) {
  std::free(str);
}
