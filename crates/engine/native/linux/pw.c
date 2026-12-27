// The line to PipeWire. The library is opened while running, so the app also starts where it is missing.
#include <dlfcn.h>
#include <stdatomic.h>
#include <pipewire/pipewire.h>
#include <spa/param/audio/format-utils.h>
#include <spa/param/latency-utils.h>
#include <spa/param/props.h>

static struct {
    void *so;
    void (*init)(int *, char ***);
    struct pw_thread_loop *(*tl_new)(const char *, const struct spa_dict *);
    void (*tl_destroy)(struct pw_thread_loop *);
    int (*tl_start)(struct pw_thread_loop *);
    void (*tl_stop)(struct pw_thread_loop *);
    void (*tl_lock)(struct pw_thread_loop *);
    void (*tl_unlock)(struct pw_thread_loop *);
    void (*tl_signal)(struct pw_thread_loop *, bool);
    int (*tl_timed_wait)(struct pw_thread_loop *, int);
    struct pw_loop *(*tl_loop)(struct pw_thread_loop *);
    struct pw_properties *(*props)(const char *, ...);
    int (*props_set)(struct pw_properties *, const char *, const char *);
    struct pw_context *(*ctx_new)(struct pw_loop *, struct pw_properties *, size_t);
    void (*ctx_destroy)(struct pw_context *);
    struct pw_core *(*ctx_connect)(struct pw_context *, struct pw_properties *, size_t);
    int (*core_disconnect)(struct pw_core *);
    struct pw_stream *(*s_new)(struct pw_core *, const char *, struct pw_properties *);
    void (*s_listen)(struct pw_stream *, struct spa_hook *, const struct pw_stream_events *, void *);
    int (*s_connect)(struct pw_stream *, enum pw_direction, uint32_t, enum pw_stream_flags, const struct spa_pod **, uint32_t);
    void (*s_destroy)(struct pw_stream *);
    struct pw_buffer *(*s_deq)(struct pw_stream *);
    int (*s_q)(struct pw_stream *, struct pw_buffer *);
    int (*s_time)(struct pw_stream *, struct pw_time *, size_t);
    void (*proxy_destroy)(struct pw_proxy *);
} P;

static int load(void) {
    static int done = 0;
    if (done) return done > 0 ? 0 : -1;
    done = -1;
    P.so = dlopen("libpipewire-0.3.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!P.so) return -1;
#define S(f, n) if (!(P.f = dlsym(P.so, #n))) return -1
    S(init, pw_init); S(tl_new, pw_thread_loop_new); S(tl_destroy, pw_thread_loop_destroy); S(tl_start, pw_thread_loop_start); S(tl_stop, pw_thread_loop_stop);
    S(tl_lock, pw_thread_loop_lock); S(tl_unlock, pw_thread_loop_unlock); S(tl_signal, pw_thread_loop_signal); S(tl_timed_wait, pw_thread_loop_timed_wait); S(tl_loop, pw_thread_loop_get_loop);
    S(props, pw_properties_new); S(props_set, pw_properties_set); S(ctx_new, pw_context_new); S(ctx_destroy, pw_context_destroy); S(ctx_connect, pw_context_connect); S(core_disconnect, pw_core_disconnect);
    S(s_new, pw_stream_new); S(s_listen, pw_stream_add_listener); S(s_connect, pw_stream_connect); S(s_destroy, pw_stream_destroy); S(s_deq, pw_stream_dequeue_buffer); S(s_q, pw_stream_queue_buffer); S(s_time, pw_stream_get_time_n); S(proxy_destroy, pw_proxy_destroy);
#undef S
    P.init(NULL, NULL);
    done = 1;
    return 0;
}

typedef void (*hr_cb)(void *user, float *l, float *r, const float *il, const float *ir, uint32_t n, uint32_t rate);
#define RING 32768
struct hr_pw {
    struct pw_thread_loop *loop; struct pw_context *ctx; struct pw_core *core; struct pw_stream *out, *in; struct spa_hook hout, hin, hcore;
    hr_cb cb; void *user; uint32_t rate; atomic_uint asked; atomic_int state; atomic_uint xruns; _Atomic(long) delay;
    float rl[RING], rr[RING]; atomic_uint w; uint32_t rd; float il[8192], ir[8192];
};

static void on_state(void *u, enum pw_stream_state old, enum pw_stream_state st, const char *err) {
    struct hr_pw *h = u; (void)err;
    /* A line that was up and is not connected any more has lost its server. */
    atomic_store(&h->state, st == PW_STREAM_STATE_ERROR || (st == PW_STREAM_STATE_UNCONNECTED && old != PW_STREAM_STATE_UNCONNECTED) ? -1 : st == PW_STREAM_STATE_STREAMING ? 2 : 1);
}
static void on_out(void *u) {
    struct hr_pw *h = u; struct pw_buffer *b = P.s_deq(h->out); if (!b) return;
    struct spa_buffer *s = b->buffer; float *l = s->datas[0].data, *r = s->n_datas > 1 ? s->datas[1].data : NULL; if (!l || !r) { P.s_q(h->out, b); return; }
    uint32_t n = s->datas[0].maxsize / sizeof(float); if (b->requested) n = SPA_MIN(n, b->requested); n = SPA_MIN(n, 8192u);
    const float *il = NULL, *ir = NULL;
    if (h->in) {
        uint32_t w = atomic_load_explicit(&h->w, memory_order_acquire), have = w - h->rd;
        if (have > n * 4 + 512) { h->rd = w - n - 64; have = n + 64; }
        for (uint32_t i = 0; i < n; i++) { if (i < have) { uint32_t k = (h->rd + i) & (RING - 1); h->il[i] = h->rl[k]; h->ir[i] = h->rr[k]; } else { h->il[i] = h->ir[i] = 0; } }
        h->rd += SPA_MIN(n, have); il = h->il; ir = h->ir;
    }
    h->cb(h->user, l, r, il, ir, n, h->rate);
    for (int c = 0; c < 2; c++) { s->datas[c].chunk->offset = 0; s->datas[c].chunk->stride = sizeof(float); s->datas[c].chunk->size = n * sizeof(float); }
    atomic_store(&h->asked, n);
    struct pw_time t; if (P.s_time(h->out, &t, sizeof t) == 0 && t.rate.denom) atomic_store(&h->delay, (long)(t.delay * 1000000 * (int64_t)t.rate.num / t.rate.denom));
    P.s_q(h->out, b);
}
static void on_in(void *u) {
    struct hr_pw *h = u; struct pw_buffer *b = P.s_deq(h->in); if (!b) return; struct spa_buffer *s = b->buffer;
    if (s->datas[0].data) { uint32_t n = s->datas[0].chunk->size / sizeof(float), o = s->datas[0].chunk->offset / sizeof(float); float *l = (float *)s->datas[0].data + o, *r = s->n_datas > 1 && s->datas[1].data ? (float *)s->datas[1].data + o : l; uint32_t w = atomic_load_explicit(&h->w, memory_order_relaxed); for (uint32_t i = 0; i < n; i++) { h->rl[(w + i) & (RING - 1)] = l[i]; h->rr[(w + i) & (RING - 1)] = r[i]; } atomic_store_explicit(&h->w, w + n, memory_order_release); }
    P.s_q(h->in, b);
}
static const struct pw_stream_events EV_OUT = { PW_VERSION_STREAM_EVENTS, .state_changed = on_state, .process = on_out };
static const struct pw_stream_events EV_IN = { PW_VERSION_STREAM_EVENTS, .process = on_in };

void hr_pw_close(struct hr_pw *h) {
    if (!h) return;
    if (h->loop) P.tl_stop(h->loop);
    if (h->out) P.s_destroy(h->out);
    if (h->in) P.s_destroy(h->in);
    if (h->core) P.core_disconnect(h->core);
    if (h->ctx) P.ctx_destroy(h->ctx);
    if (h->loop) P.tl_destroy(h->loop);
    free(h);
}
static struct pw_stream *stream(struct hr_pw *h, bool in, const char *target, uint32_t frames) {
    char lat[32]; snprintf(lat, sizeof lat, "%u/%u", frames, h->rate);
    struct pw_properties *p = P.props(PW_KEY_MEDIA_TYPE, "Audio", PW_KEY_MEDIA_CATEGORY, in ? "Capture" : "Playback", PW_KEY_MEDIA_ROLE, "Production", PW_KEY_NODE_LATENCY, lat, PW_KEY_NODE_NAME, in ? "headroom-in" : "headroom", PW_KEY_NODE_DESCRIPTION, "Headroom", PW_KEY_APP_NAME, "Headroom", PW_KEY_APP_ICON_NAME, "headroom", PW_KEY_NODE_ALWAYS_PROCESS, "true", NULL);
    if (target && *target) P.props_set(p, PW_KEY_TARGET_OBJECT, target);
    struct pw_stream *s = P.s_new(h->core, in ? "Headroom in" : "Headroom", p); if (!s) return NULL;
    P.s_listen(s, in ? &h->hin : &h->hout, in ? &EV_IN : &EV_OUT, h);
    uint8_t mem[1024]; struct spa_pod_builder b = SPA_POD_BUILDER_INIT(mem, sizeof mem); const struct spa_pod *par[1];
    par[0] = spa_format_audio_raw_build(&b, SPA_PARAM_EnumFormat, &SPA_AUDIO_INFO_RAW_INIT(.format = SPA_AUDIO_FORMAT_F32P, .channels = 2, .rate = h->rate, .position = { SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR }));
    if (P.s_connect(s, in ? PW_DIRECTION_INPUT : PW_DIRECTION_OUTPUT, PW_ID_ANY, PW_STREAM_FLAG_AUTOCONNECT | PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_RT_PROCESS, par, 1) < 0) { P.s_destroy(s); return NULL; }
    return s;
}
struct hr_pw *hr_pw_open(uint32_t rate, uint32_t frames, const char *to, const char *from, int with_in, hr_cb cb, void *user) {
    if (load()) return NULL;
    struct hr_pw *h = calloc(1, sizeof *h); if (!h) return NULL; h->cb = cb; h->user = user; h->rate = rate;
    h->loop = P.tl_new("headroom", NULL); if (!h->loop) { hr_pw_close(h); return NULL; }
    // With this file PipeWire raises the priority of the sound thread by itself.
    h->ctx = P.ctx_new(P.tl_loop(h->loop), P.props(PW_KEY_CONFIG_NAME, "client-rt.conf", NULL), 0);
    if (!h->ctx) h->ctx = P.ctx_new(P.tl_loop(h->loop), NULL, 0);
    if (h->ctx) h->core = P.ctx_connect(h->ctx, NULL, 0);
    if (!h->core) { hr_pw_close(h); return NULL; }
    if (with_in) h->in = stream(h, true, from, frames);
    h->out = stream(h, false, to, frames); if (!h->out || P.tl_start(h->loop) < 0) { hr_pw_close(h); return NULL; }
    return h;
}
int hr_pw_state(struct hr_pw *h) { return atomic_load(&h->state); }
uint32_t hr_pw_frames(struct hr_pw *h) { return atomic_load(&h->asked); }
long hr_pw_delay(struct hr_pw *h) { return atomic_load(&h->delay); }

// The list of speakers and microphones.
struct lister { struct pw_thread_loop *loop; void (*cb)(void *, const char *, const char *, int); void *user; int seq; bool end; struct pw_core *core; };
static void on_global(void *u, uint32_t id, uint32_t perm, const char *type, uint32_t ver, const struct spa_dict *d) {
    struct lister *l = u; (void)id; (void)perm; (void)ver; if (!d || strcmp(type, PW_TYPE_INTERFACE_Node)) return;
    const char *c = spa_dict_lookup(d, PW_KEY_MEDIA_CLASS), *n = spa_dict_lookup(d, PW_KEY_NODE_NAME), *t = spa_dict_lookup(d, PW_KEY_NODE_DESCRIPTION); if (!c || !n) return;
    int k = !strcmp(c, "Audio/Sink") || !strcmp(c, "Audio/Duplex") ? 0 : !strncmp(c, "Audio/Source", 12) ? 1 : -1; if (k >= 0) l->cb(l->user, n, t ? t : n, k);
}
static void on_done(void *u, uint32_t id, int seq) { struct lister *l = u; if (id == PW_ID_CORE && seq == l->seq) { l->end = true; P.tl_signal(l->loop, false); } }
static const struct pw_registry_events REG = { PW_VERSION_REGISTRY_EVENTS, .global = on_global };
static const struct pw_core_events CORE = { PW_VERSION_CORE_EVENTS, .done = on_done };
int hr_pw_list(void (*cb)(void *, const char *, const char *, int), void *user) {
    if (load()) return -1;
    struct lister l = { .cb = cb, .user = user }; struct spa_hook h1, h2; spa_zero(h1); spa_zero(h2); int ok = -1;
    l.loop = P.tl_new("headroom-list", NULL); struct pw_context *c = P.ctx_new(P.tl_loop(l.loop), NULL, 0); P.tl_start(l.loop); P.tl_lock(l.loop); l.core = c ? P.ctx_connect(c, NULL, 0) : NULL; struct pw_registry *r = NULL;
    if (l.core) { pw_core_add_listener(l.core, &h1, &CORE, &l); r = pw_core_get_registry(l.core, PW_VERSION_REGISTRY, 0); pw_registry_add_listener(r, &h2, &REG, &l); l.seq = pw_core_sync(l.core, PW_ID_CORE, 0); while (!l.end) { if (P.tl_timed_wait(l.loop, 2)) break; } ok = l.end ? 0 : -1; }
    P.tl_unlock(l.loop); P.tl_stop(l.loop); if (r) P.proxy_destroy((struct pw_proxy *)r); if (l.core) P.core_disconnect(l.core); if (c) P.ctx_destroy(c); P.tl_destroy(l.loop); return ok;
}
