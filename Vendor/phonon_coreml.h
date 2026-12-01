/* phonon_coreml.h -- C ABI of libphonon_coreml.dylib (pcm_*, ABI 1). Phonon Core ML runtime, macOS arm64.
 * Strings are UTF-8, NUL-terminated. err/errlen: optional buffer for the reason of a failure (truncated to errlen-1 bytes).
 * *_json(h, buf, len): writes into buf when len > 0 and returns the bytes needed (incl. NUL); call with len 0 to size the buffer.
 * Every call is thread-safe; long calls (open = ANE compile on the first run, decode, expand) hold no host lock. */
#ifndef PHONON_COREML_H
#define PHONON_COREML_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef void *pcm_handle;
typedef void (*pcm_progress_fn)(int32_t done, int32_t total, void *ctx);

int32_t pcm_abi_version(void);                                   /* 1 */
/* 1 = the first pcm_open will compile, 0 = cached, -1 = no readable manifest.json in bundle_dir */
int32_t pcm_needs_compile(const char *bundle_dir);
/* compute: 0 = CPU + Neural Engine (default), 1 = all, 2 = CPU only, 3 = CPU + GPU. Returns NULL on failure. */
pcm_handle pcm_open(const char *bundle_dir, int32_t decoders, int32_t compute, char *err, int32_t errlen);
int32_t pcm_info_json(pcm_handle h, char *buf, int32_t len);
int32_t pcm_vocab_json(pcm_handle h, char *buf, int32_t len);
/* One window of 16 kHz mono float32 (n <= largest_window_s * 16000). bias_table == NULL -> unbiased decode.
 * Writes up to cap tokens (token id, frame, duration); timing[4] = encode s, decode s, function that ran (s; 0 = silence), encoder frames.
 * Returns the token count (may exceed cap: call again with a larger cap), or -1. */
int32_t pcm_decode(pcm_handle h, const float *samples, int32_t n,
                   int32_t bias_s, int32_t bias_k, const int32_t *bias_table, const int32_t *bias_toks,
                   const int32_t *bias_col, int32_t ncol, const int32_t *bias_depth, float lam,
                   int32_t *out_tok, int32_t *out_frame, int32_t *out_dur, int32_t cap, double *timing,
                   char *err, int32_t errlen);
void pcm_close(pcm_handle h);
int32_t pcm_preload_all(pcm_handle h, char *err, int32_t errlen);   /* 0 or -1 */
void pcm_warm(pcm_handle h, double seconds);                         /* async key-down warm-up */
int32_t pcm_wait_all(pcm_handle h);                                  /* blocks until every function load finished; returns loaded count */
int32_t pcm_loaded_json(pcm_handle h, char *buf, int32_t len);
/* Long audio: path (16 kHz file, streamed) or samples/n. Returns malloc'd JSON (release with pcm_free) or NULL. *cancel != 0 stops. */
char *pcm_transcribe_long(pcm_handle h, const char *path, const float *samples, int64_t n, int32_t rescue,
                          double window_s, double band_min_s, pcm_progress_fn progress, void *ctx,
                          const int32_t *cancel, char *err, int32_t errlen);
/* First-run package build from the model.fermion container + the bundle's kit/ directory -> out_package (an .mlpackage dir),
 * byte-identical to the shipped package (sha256 checked; nothing written on a mismatch). threads <= 0 -> 6. Returns 0 or -1.
 * Additive to ABI 1: probe with dlsym(handle, "pcm_expand"). */
int32_t pcm_expand(const char *container, const char *kit_dir, const char *out_package, int32_t threads, char *err, int32_t errlen);
void pcm_free(char *p);

#ifdef __cplusplus
}
#endif
#endif
