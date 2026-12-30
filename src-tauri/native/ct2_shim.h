#ifndef CT2_SHIM_H
#define CT2_SHIM_H

#include <stddef.h>

#if defined(_WIN32)
#  if defined(CT2_SHIM_BUILDING)
#    define CT2_SHIM_API __declspec(dllexport)
#  else
#    define CT2_SHIM_API __declspec(dllimport)
#  endif
#else
#  define CT2_SHIM_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* Opaque translator handle. */
typedef struct Ct2Shim Ct2Shim;

/* Loads a CTranslate2 model directory together with its source.spm and
 * target.spm SentencePiece models. Returns NULL on failure and writes a
 * message into err (when err is not NULL and err_len is greater than zero). */
CT2_SHIM_API Ct2Shim* ct2_shim_create(const char* model_dir, int threads,
                                      char* err, size_t err_len);

CT2_SHIM_API void ct2_shim_free(Ct2Shim* shim);

/* Translates a UTF-8 string. Returns a malloc'ed UTF-8 string that must be
 * released with ct2_shim_free_string, or NULL on failure. */
CT2_SHIM_API char* ct2_shim_translate(Ct2Shim* shim, const char* text,
                                      char* err, size_t err_len);

CT2_SHIM_API void ct2_shim_free_string(char* str);

#ifdef __cplusplus
}
#endif

#endif /* CT2_SHIM_H */
