// All of Airwindows as one CLAP file, each effect a plugin of its own. Airwindows is by Chris Johnson, MIT licence.
#include "AirwinRegistry.h"
#include <clap/clap.h>
#include <atomic>
#include <deque>
#include <mutex>
#include <string>
namespace {
struct Desc { clap_plugin_descriptor_t d; std::string id, name, group; std::vector<const char *> f; };
std::deque<Desc> &all() {
    static std::deque<Desc> v; static std::once_flag once;
    std::call_once(once, [] { for (auto &r : AirwinRegistry::registry) { v.emplace_back(); auto &x = v.back(); x.id = "airwindows." + r.name; x.name = r.name; x.group = "group:" + r.category; x.f = {CLAP_PLUGIN_FEATURE_AUDIO_EFFECT, CLAP_PLUGIN_FEATURE_STEREO, x.group.c_str()}; for (auto &c : r.collections) if (c == "Recommended") x.f.push_back("recommended"); x.f.push_back(nullptr); x.d = {CLAP_VERSION_INIT, x.id.c_str(), x.name.c_str(), "Airwindows", "", "", "", "1", r.whatText.c_str(), x.f.data()}; } }); return v;
}
struct Fx { clap_plugin_t p; const clap_host_t *host; int at; std::unique_ptr<AirwinConsolidatedBase> snd, show; std::vector<std::atomic<float>> v; Fx(int n) : v(n) {} };
Fx *me(const clap_plugin_t *p) { return static_cast<Fx *>(p->plugin_data); }
const AirwinRegistry::awReg &reg(const clap_plugin_t *p) { return AirwinRegistry::registry[me(p)->at]; }
void obey(Fx *f, const clap_input_events_t *in, uint32_t i) { auto *h = in->get(in, i); if (h->space_id != CLAP_CORE_EVENT_SPACE_ID || h->type != CLAP_EVENT_PARAM_VALUE) return; auto *e = reinterpret_cast<const clap_event_param_value_t *>(h); if (e->param_id < f->v.size()) { float x = std::clamp((float)e->value, 0.f, 1.f); f->v[e->param_id] = x; f->snd->setParameter(e->param_id, x); } }
std::unique_ptr<AirwinConsolidatedBase> make(int at, float sr) { AirwinConsolidatedBase::defaultSampleRate = sr; auto e = AirwinRegistry::registry[at].generator(); if (e) e->setSampleRate(sr); return e; }
bool init(const clap_plugin_t *p) { auto f = me(p); f->snd = make(f->at, 48000); f->show = make(f->at, 48000); if (!f->snd || !f->show) return false; for (size_t i = 0; i < f->v.size(); i++) f->v[i] = f->snd->getParameter((int)i); return true; }
void destroy(const clap_plugin_t *p) { delete me(p); }
bool activate(const clap_plugin_t *p, double sr, uint32_t, uint32_t) { auto f = me(p); f->snd = make(f->at, (float)sr); for (size_t i = 0; i < f->v.size(); i++) f->snd->setParameter((int)i, f->v[i]); return true; }
void nothing(const clap_plugin_t *) {}
bool yes(const clap_plugin_t *) { return true; }
void reset(const clap_plugin_t *p) { auto f = me(p); f->snd = make(f->at, f->snd->getSampleRate()); for (size_t i = 0; i < f->v.size(); i++) f->snd->setParameter((int)i, f->v[i]); }
clap_process_status run(const clap_plugin_t *p, const clap_process_t *c) {
    auto f = me(p); if (c->audio_inputs_count < 1 || c->audio_outputs_count < 1 || c->audio_inputs[0].channel_count < 2 || c->audio_outputs[0].channel_count < 2) return CLAP_PROCESS_ERROR;
    uint32_t n = c->in_events ? c->in_events->size(c->in_events) : 0; for (uint32_t i = 0; i < n; i++) obey(f, c->in_events, i); float *in[2] = {c->audio_inputs[0].data32[0], c->audio_inputs[0].data32[1]}, *out[2] = {c->audio_outputs[0].data32[0], c->audio_outputs[0].data32[1]}; f->snd->processReplacing(in, out, (int)c->frames_count); return CLAP_PROCESS_CONTINUE;
}
uint32_t p_count(const clap_plugin_t *p) { return (uint32_t)me(p)->v.size(); }
bool p_info(const clap_plugin_t *p, uint32_t i, clap_param_info_t *o) { auto f = me(p); if (i >= f->v.size()) return false; memset(o, 0, sizeof *o); o->id = i; o->flags = CLAP_PARAM_IS_AUTOMATABLE; char b[256] = ""; f->show->getParameterName((int)i, b); snprintf(o->name, sizeof o->name, "%s", b); o->min_value = 0; o->max_value = 1; o->default_value = make(f->at, 48000)->getParameter((int)i); return true; }
bool p_value(const clap_plugin_t *p, clap_id i, double *v) { auto f = me(p); if (i >= f->v.size()) return false; *v = f->v[i]; return true; }
// An effect only tells what it is set to now, so a second one that never sounds is turned to the value.
bool p_text(const clap_plugin_t *p, clap_id i, double v, char *o, uint32_t n) { auto f = me(p); if (i >= f->v.size()) return false; char a[256] = "", b[256] = ""; f->show->setParameter((int)i, (float)v); f->show->getParameterDisplay((int)i, a); f->show->getParameterLabel((int)i, b); char *s = a; while (*s == ' ') s++; char *u = b; while (*u == ' ') u++; snprintf(o, n, *u ? "%s %s" : "%s", s, u); return true; }
bool p_read(const clap_plugin_t *, clap_id, const char *, double *) { return false; }
void p_flush(const clap_plugin_t *p, const clap_input_events_t *in, const clap_output_events_t *) { for (uint32_t i = 0; i < in->size(in); i++) obey(me(p), in, i); }
const clap_plugin_params_t PARAMS{p_count, p_info, p_value, p_text, p_read, p_flush};
bool save(const clap_plugin_t *p, const clap_ostream_t *s) { auto f = me(p); std::vector<float> b(f->v.begin(), f->v.end()); const char *q = (const char *)b.data(); uint64_t left = b.size() * 4; while (left) { auto k = s->write(s, q, left); if (k <= 0) return false; q += k; left -= k; } return true; }
bool load(const clap_plugin_t *p, const clap_istream_t *s) { auto f = me(p); std::vector<float> b(f->v.size()); char *q = (char *)b.data(); uint64_t left = b.size() * 4; while (left) { auto k = s->read(s, q, left); if (k <= 0) break; q += k; left -= k; } size_t n = b.size() - (left + 3) / 4; for (size_t i = 0; i < n; i++) if (b[i] >= 0 && b[i] <= 1) { f->v[i] = b[i]; f->snd->setParameter((int)i, b[i]); } return true; }
const clap_plugin_state_t STATE{save, load};
uint32_t a_count(const clap_plugin_t *, bool) { return 1; }
bool a_get(const clap_plugin_t *, uint32_t i, bool, clap_audio_port_info_t *o) { if (i) return false; *o = {}; snprintf(o->name, sizeof o->name, "Main"); o->channel_count = 2; o->flags = CLAP_AUDIO_PORT_IS_MAIN; o->port_type = CLAP_PORT_STEREO; o->in_place_pair = CLAP_INVALID_ID; return true; }
const clap_plugin_audio_ports_t PORTS{a_count, a_get};
const void *ext(const clap_plugin_t *, const char *id) { if (!strcmp(id, CLAP_EXT_PARAMS)) return &PARAMS; if (!strcmp(id, CLAP_EXT_STATE)) return &STATE; if (!strcmp(id, CLAP_EXT_AUDIO_PORTS)) return &PORTS; return nullptr; }
uint32_t f_count(const clap_plugin_factory_t *) { return (uint32_t)all().size(); }
const clap_plugin_descriptor_t *f_desc(const clap_plugin_factory_t *, uint32_t i) { return i < all().size() ? &all()[i].d : nullptr; }
const clap_plugin_t *f_make(const clap_plugin_factory_t *, const clap_host_t *h, const char *id) { int i = 0; for (auto &d : all()) { if (d.id == id) { auto f = new Fx(AirwinRegistry::registry[i].nParams); f->host = h; f->at = i; f->p = {&d.d, f, init, destroy, activate, nothing, yes, nothing, reset, run, ext, nothing}; return &f->p; } i++; } return nullptr; }
const clap_plugin_factory_t FACTORY{f_count, f_desc, f_make};
bool e_init(const char *) { return true; }
void e_stop() {}
const void *e_factory(const char *id) { return strcmp(id, CLAP_PLUGIN_FACTORY_ID) ? nullptr : &FACTORY; }
}
extern "C" CLAP_EXPORT const clap_plugin_entry_t clap_entry = {CLAP_VERSION_INIT, e_init, e_stop, e_factory};
