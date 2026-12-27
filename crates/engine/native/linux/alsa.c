// Plain ALSA, for systems without PipeWire. Opened while running, like the other.
#include <dlfcn.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
typedef void (*hr_cb)(void *user, float *l, float *r, const float *il, const float *ir, uint32_t n, uint32_t rate);
struct hr_alsa { void *so, *pcm; pthread_t th; atomic_int stop; hr_cb cb; void *user; uint32_t rate, frames; long (*writei)(void *, const void *, unsigned long); int (*recover)(void *, int, int); int (*close)(void *); atomic_uint xruns; };
static void *run(void *u) {
    struct hr_alsa *h = u; float *b = calloc(h->frames * 4, sizeof(float)), *l = b + h->frames * 2, *r = l + h->frames;
    while (!atomic_load(&h->stop)) { h->cb(h->user, l, r, NULL, NULL, h->frames, h->rate); for (uint32_t i = 0; i < h->frames; i++) { b[i * 2] = l[i]; b[i * 2 + 1] = r[i]; } unsigned long at = 0; while (at < h->frames && !atomic_load(&h->stop)) { long k = h->writei(h->pcm, b + at * 2, h->frames - at); if (k < 0) { atomic_fetch_add(&h->xruns, 1); if (h->recover(h->pcm, (int)k, 1) < 0) { atomic_store(&h->stop, 2); break; } } else at += k; } }
    free(b); return NULL;
}
struct hr_alsa *hr_alsa_open(uint32_t rate, uint32_t frames, hr_cb cb, void *user) {
    void *so = dlopen("libasound.so.2", RTLD_NOW | RTLD_LOCAL); if (!so) return NULL;
    int (*open)(void **, const char *, int, int) = dlsym(so, "snd_pcm_open"); int (*params)(void *, int, int, unsigned, unsigned, int, unsigned) = dlsym(so, "snd_pcm_set_params");
    struct hr_alsa *h = calloc(1, sizeof *h); h->so = so; h->writei = dlsym(so, "snd_pcm_writei"); h->recover = dlsym(so, "snd_pcm_recover"); h->close = dlsym(so, "snd_pcm_close"); h->cb = cb; h->user = user; h->rate = rate; h->frames = frames;
    if (!open || !params || !h->writei || !h->recover || !h->close || open(&h->pcm, "default", 0, 0) < 0) { free(h); return NULL; }
    // 14 = 32-bit float, little end first; 3 = both sides in turn; three buffers of latency.
    if (params(h->pcm, 14, 3, 2, rate, 1, (unsigned)(frames * 3 * 1000000ull / rate)) < 0 || pthread_create(&h->th, NULL, run, h)) { h->close(h->pcm); free(h); return NULL; }
    return h;
}
int hr_alsa_dead(struct hr_alsa *h) { return atomic_load(&h->stop) == 2; }
void hr_alsa_close(struct hr_alsa *h) { if (!h) return; atomic_store(&h->stop, 1); pthread_join(h->th, NULL); h->close(h->pcm); free(h); }
