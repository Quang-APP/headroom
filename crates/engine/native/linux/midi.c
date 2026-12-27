// Keyboards on a cable, through ALSA's sequencer. The library is opened while running, so the app starts without it.
#include <dlfcn.h>
#include <poll.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
struct ev { uint8_t type, flags, tag, queue; uint32_t time[2]; uint8_t src[2], dst[2]; union { struct { uint8_t ch, key, vel, off; uint32_t len; } note; struct { uint8_t ch, un[3]; uint32_t param; int32_t value; } ctl; uint8_t addr[2]; uint32_t raw[3]; } d; };
_Static_assert(sizeof(struct ev) == 28, "ALSA's event");
typedef void (*hr_midi_cb)(void *user, uint8_t a, uint8_t b, uint8_t c);
#define F(ret, name, ...) ret (*name)(__VA_ARGS__)
struct hr_midi { void *so, *seq; int me, port; pthread_mutex_t mu; char names[1024];
    F(int, open, void **, const char *, int, int); F(int, close, void *); F(int, set_client_name, void *, const char *); F(int, create_simple_port, void *, const char *, unsigned, unsigned); F(int, client_id, void *); F(int, connect_from, void *, int, int, int); F(int, event_input, void *, struct ev **); F(int, event_input_pending, void *, int);
    F(int, poll_descriptors_count, void *, short); F(int, poll_descriptors, void *, struct pollfd *, unsigned, short); F(int, client_info_malloc, void **); F(void, client_info_free, void *); F(void, client_info_set_client, void *, int); F(int, client_info_get_client, void *); F(const char *, client_info_get_name, void *); F(int, query_next_client, void *, void *);
    F(int, port_info_malloc, void **); F(void, port_info_free, void *); F(void, port_info_set_client, void *, int); F(void, port_info_set_port, void *, int); F(int, port_info_get_port, void *); F(unsigned, port_info_get_capability, void *); F(int, query_next_port, void *, void *); };
/// Listens to everything that can play, and writes down what it is called.
static void look(struct hr_midi *h) {
    void *ci = NULL, *pi = NULL; char all[1024] = ""; if (h->client_info_malloc(&ci) < 0) return; if (h->port_info_malloc(&pi) < 0) { h->client_info_free(ci); return; } h->client_info_set_client(ci, -1);
    while (h->query_next_client(h->seq, ci) >= 0) { int c = h->client_info_get_client(ci); const char *n = h->client_info_get_name(ci); if (c == 0 || c == h->me || !n || !strncmp(n, "Midi Through", 12)) continue; int any = 0; h->port_info_set_client(pi, c); h->port_info_set_port(pi, -1);
        // 0x21: can be read, and lets others listen.
        while (h->query_next_port(h->seq, pi) >= 0) if ((h->port_info_get_capability(pi) & 0x21) == 0x21) { h->connect_from(h->seq, h->port, c, h->port_info_get_port(pi)); any = 1; }
        if (any && strlen(all) + strlen(n) + 2 < sizeof all) { if (*all) strcat(all, "\n"); strcat(all, n); } }
    h->client_info_free(ci); h->port_info_free(pi); pthread_mutex_lock(&h->mu); strcpy(h->names, all); pthread_mutex_unlock(&h->mu);
}
void hr_midi_close(struct hr_midi *h) { if (!h) return; if (h->seq) h->close(h->seq); free(h); }
static void hush(const char *f, int l, const char *fn, int e, const char *t, ...) {}
struct hr_midi *hr_midi_open(const char *name) {
    void *so = dlopen("libasound.so.2", RTLD_NOW | RTLD_LOCAL); if (!so) return NULL; struct hr_midi *h = calloc(1, sizeof *h); h->so = so; pthread_mutex_init(&h->mu, NULL); int ok = 1; int (*quiet)(void *) = dlsym(so, "snd_lib_error_set_handler"); if (quiet) quiet((void *)hush);
#define G(x) ok &= (*(void **)&h->x = dlsym(so, "snd_seq_" #x)) != NULL;
    G(open) G(close) G(set_client_name) G(create_simple_port) G(client_id) G(connect_from) G(event_input) G(event_input_pending) G(poll_descriptors_count) G(poll_descriptors) G(client_info_malloc) G(client_info_free) G(client_info_set_client) G(client_info_get_client) G(client_info_get_name) G(query_next_client) G(port_info_malloc) G(port_info_free) G(port_info_set_client) G(port_info_set_port) G(port_info_get_port) G(port_info_get_capability) G(query_next_port)
    // 2: only listening. 1: never waits.
    if (!ok || h->open(&h->seq, "default", 2, 1) < 0) { free(h); return NULL; } h->set_client_name(h->seq, name); h->me = h->client_id(h->seq);
    // 0x42: can be written to, and lets others connect. Kind: plain MIDI, a program.
    h->port = h->create_simple_port(h->seq, "Keyboard in", 0x42, (1 << 1) | (1 << 20)); if (h->port < 0) { hr_midi_close(h); return NULL; } h->connect_from(h->seq, h->port, 0, 1); look(h); return h;
}
/// Waits a moment for keys. False when the line is gone.
int hr_midi_wait(struct hr_midi *h, int ms, hr_midi_cb cb, void *user) {
    struct pollfd p[8]; int n = h->poll_descriptors_count(h->seq, POLLIN); if (n > 8) n = 8; h->poll_descriptors(h->seq, p, n, POLLIN); int r = poll(p, n, ms); if (r <= 0) return 1; for (int i = 0; i < n; i++) if (p[i].revents & (POLLERR | POLLNVAL)) return 0;
    struct ev *e; int k; while ((k = h->event_input(h->seq, &e)) != -11) { if (k < 0) { if (k == -28) continue; return 0; } if (!e) break; switch (e->type) {
        case 6: cb(user, 0x90 | (e->d.note.ch & 15), e->d.note.key & 127, e->d.note.vel & 127); break; case 7: cb(user, 0x80 | (e->d.note.ch & 15), e->d.note.key & 127, 0); break;
        case 10: if (e->d.ctl.param < 128) cb(user, 0xB0 | (e->d.ctl.ch & 15), e->d.ctl.param, e->d.ctl.value & 127); break; case 13: { int v = e->d.ctl.value + 8192; if (v < 0) v = 0; if (v > 16383) v = 16383; cb(user, 0xE0 | (e->d.ctl.ch & 15), v & 127, v >> 7); break; }
        case 60: case 61: case 63: case 64: if (e->d.addr[0] != h->me) look(h); break; } }
    return 1;
}
void hr_midi_names(struct hr_midi *h, char *out, int n) { pthread_mutex_lock(&h->mu); snprintf(out, n, "%s", h->names); pthread_mutex_unlock(&h->mu); }
