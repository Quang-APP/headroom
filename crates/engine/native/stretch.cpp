// A plain C door to Signalsmith Stretch (MIT).
#include "signalsmith-stretch.h"
#include <vector>
extern "C" int headroom_stretch(const float *l, const float *r, int n, float *ol, float *or_, int m, float semitones, float sr) {
    signalsmith::stretch::SignalsmithStretch<float> s(0);
    s.presetDefault(2, sr);
    s.setTransposeSemitones(semitones, 8000.0f / sr);
    const float *in[2] = {l, r}; float *out[2] = {ol, or_};
    return s.exact(in, n, out, m) ? 1 : 0;
}
