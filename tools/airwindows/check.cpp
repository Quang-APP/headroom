// Runs every effect of the finished file for a moment and tells which ones break. g++ -O2 check.cpp -I<clap> -ldl && ./a.out Airwindows.clap
#include <clap/clap.h>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <dlfcn.h>
#include <vector>
struct Ev { std::vector<clap_event_param_value_t> v; clap_input_events_t in; };
int main(int, char **a) {
    auto so = dlopen(a[1], RTLD_NOW); if (!so) { puts(dlerror()); return 1; } auto e = (const clap_plugin_entry_t *)dlsym(so, "clap_entry"); e->init(a[1]); auto f = (const clap_plugin_factory_t *)e->get_factory(CLAP_PLUGIN_FACTORY_ID); clap_host_t h{CLAP_VERSION_INIT, nullptr, "check", "", "", "1", [](const clap_host_t *, const char *) -> const void * { return nullptr; }, [](const clap_host_t *) {}, [](const clap_host_t *) {}, [](const clap_host_t *) {}};
    int n = f->get_plugin_count(f), bad = 0, silent = 0; double worst = 0; const char *slow = "";
    for (int i = 0; i < n; i++) { auto d = f->get_plugin_descriptor(f, i); auto p = f->create_plugin(f, &h, d->id); if (!p || !p->init(p)) { printf("%s: does not start\n", d->name); bad++; continue; }
        auto ps = (const clap_plugin_params_t *)p->get_extension(p, CLAP_EXT_PARAMS); int k = ps->count(p); for (int j = 0; j < k; j++) { clap_param_info_t o; char t[256]; if (!ps->get_info(p, j, &o) || !*o.name || !ps->value_to_text(p, j, .3, t, 256)) { printf("%s: knob %d has no name\n", d->name, j); bad++; } }
        p->activate(p, 48000, 1, 256); p->start_processing(p); bool broken = false; double quiet = 0;
        for (int mode = 0; mode < 5 && !broken; mode++) { Ev ev; for (int j = 0; j < k && mode; j++) { clap_event_param_value_t x{}; x.header = {sizeof x, 0, CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, 0}; x.param_id = j; x.value = mode == 1 ? 0 : mode == 2 ? 1 : mode == 3 ? .5 : (rand() % 1001) / 1000.; ev.v.push_back(x); } ev.in = {&ev, [](const clap_input_events_t *l) { return (uint32_t)((Ev *)l->ctx)->v.size(); }, [](const clap_input_events_t *l, uint32_t i) -> const clap_event_header_t * { return &((Ev *)l->ctx)->v[i].header; }}; clap_output_events_t out{nullptr, [](const clap_output_events_t *, const clap_event_header_t *) { return true; }};
            auto t0 = std::chrono::steady_clock::now(); for (int b = 0; b < 60; b++) { float l[256], r[256], ol[256], orr[256]; for (int s = 0; s < 256; s++) { l[s] = b < 40 ? .4f * sinf((b * 256 + s) * .05f) + .1f * (rand() % 2001 - 1000) / 1000.f : 0; r[s] = l[s] * .8f; } float *in[2] = {l, r}, *o[2] = {ol, orr}; clap_audio_buffer_t ib{in, nullptr, 2, 0, 0}, ob{o, nullptr, 2, 0, 0}; if (b) ev.v.clear(); clap_process_t c{b * 256, 256, nullptr, &ib, &ob, 1, 1, &ev.in, &out}; p->process(p, &c); for (int s = 0; s < 256; s++) { if (!std::isfinite(ol[s]) || !std::isfinite(orr[s]) || fabsf(ol[s]) > 1e4f) broken = true; if (!mode) quiet = fmax(quiet, fabsf(ol[s])); } }
            double x = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count() / (60 * 256 / 48000.); if (x > worst) { worst = x; slow = d->name; } if (broken) { printf("%s: broken sound, way %d\n", d->name, mode); bad++; } }
        if (quiet < 1e-4) { printf("%s: silent as it comes\n", d->name); silent++; } p->stop_processing(p); p->deactivate(p); p->destroy(p); }
    printf("%d effects, %d faults, %d silent, slowest %s with %.1f%% of a core\n", n, bad, silent, slow, worst * 100);
}
