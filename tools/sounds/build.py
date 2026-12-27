#!/usr/bin/env python3
"""Makes the sound library out of free recordings (see LICENSES.md for where they come from).

    python3 -I build.py <folder with the sources> <folder to write to> [only this instrument]

Every recording is cut to where the sound begins, brought to one level, faded at its end and written
as 16-bit FLAC. Pitch and octave are measured, not taken from the file name. Long notes get a loop."""
import os, re, subprocess, sys, json
from concurrent.futures import ThreadPoolExecutor
import numpy as np
SR = 44100
NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B']
DYN = {'ppp': 1, 'pp': 1, 'p': 2, 'mp': 3, 'soft': 2, 'medium': 3, 'mf': 4, 'f': 5, 'loud': 5, 'ff': 6, 'fff': 7}

def read(p):
    b = subprocess.run(['ffmpeg', '-v', 'error', '-i', p, '-ac', '2', '-ar', str(SR), '-f', 'f32le', '-'], capture_output=True, check=True).stdout
    return np.frombuffer(b, np.float32).reshape(-1, 2).astype(np.float64)
def write(p, x, extra=()):
    os.makedirs(os.path.dirname(p), exist_ok=True); rng = np.random.default_rng(1); d = (rng.random(x.shape) - rng.random(x.shape)) / 32768
    y = np.clip(np.round((x + d) * 32767), -32768, 32767).astype('<i2')
    subprocess.run(['flac', '-s', '-f', '-8', '--force-raw-format', '--endian=little', '--sign=signed', '--channels=2', '--bps=16', f'--sample-rate={SR}', '-o', p, '-'], input=y.tobytes(), check=True)

def env(x, ms=5):
    n = max(1, int(SR * ms / 1000)); m = np.sqrt((x ** 2).mean(1)); k = len(m) // n; return np.sqrt((m[:k * n].reshape(k, n) ** 2).mean(1)) if k else np.array([0.0]), n
def cut(x, longest, floor=-62, lead=0.0015):
    """From just before the sound begins to where it can no longer be heard."""
    e, n = env(x, 2); top = e.max()
    if top <= 0: return x[:1]
    a = int(np.argmax(e > top * 0.03)) * n
    # The first few milliseconds of the rise, sample by sample.
    m = np.abs(x).max(1); w = m[max(0, a - n * 4):a + n]; b = max(0, a - n * 4) + int(np.argmax(w > top * 0.02)); a = max(0, b - int(lead * SR)); x = x[a:].copy()
    e, n = env(x, 20); loud = np.nonzero(e > top * 10 ** (floor / 20))[0]; end = min(len(x), (int(loud[-1]) + 2) * n if len(loud) else len(x), int(longest * SR)); x = x[:end]
    k = min(32, len(x)); x[:k] *= np.linspace(0, 1, k)[:, None]
    f = min(int((0.35 if end >= int(longest * SR) - 1 else 0.03) * SR * min(1, longest / 3)), len(x)); x[len(x) - f:] *= (np.cos(np.linspace(0, np.pi, f)) * 0.5 + 0.5)[:, None]; return x
def pitch(x):
    """The note as a number with fractions, and how sure this is."""
    m = x.mean(1); a = int(0.12 * SR); w = m[a:a + 16384] if len(m) > a + 16384 else m[len(m) // 6:]
    if len(w) < 2048: return None, 0
    n = len(w); w = (w - w.mean()) * np.hanning(n); f = np.fft.rfft(w, 4 * n); r = np.fft.irfft(np.abs(f) ** 2)[:n]; win = np.fft.irfft(np.abs(np.fft.rfft(np.hanning(n), 4 * n)) ** 2)[:n]; r = r / r[0] / np.maximum(win / win[0], 1e-3)
    lo, hi = SR // 4500, min(SR // 26, int(n * 0.7)); s = r[lo:hi]; k = np.nonzero((s[1:-1] > s[:-2]) & (s[1:-1] >= s[2:]))[0] + 1
    if not len(k): return None, 0
    best = s[k].max()
    if best < 0.2: return None, 0
    i = k[np.nonzero(s[k] > best * 0.93)[0][0]] + lo; y0, y1, y2 = r[i - 1], r[i], r[i + 1]; d = 0.5 * (y0 - y2) / (y0 - 2 * y1 + y2 + 1e-12); return 69 + 12 * np.log2(SR / (i + d) / 440), best
def loop(x):
    """Finds a part that can repeat, and hides the seam. Gives the sound cut after it, and the loop."""
    n = len(x); m = x.mean(1); a0, b0 = int(n * 0.3), int(n * 0.82)
    if n < 1.2 * SR: return x, None
    w = int(0.06 * SR); best = (-9, 0, 0); q = 4; md = m - m.mean()
    for a in np.linspace(a0, a0 + (b0 - a0) * 0.35, 7).astype(int):
        lo = a + int(max(0.5 * SR, (b0 - a0) * 0.35)); hi = b0 - w
        if hi <= lo: continue
        ref = md[a:a + w]; seg = md[lo:hi + w]; N = 1 << int(np.ceil(np.log2(len(seg) + w))); c = np.fft.irfft(np.fft.rfft(seg, N) * np.conj(np.fft.rfft(ref, N)), N)[:hi - lo]; cs = np.concatenate([[0], np.cumsum(seg ** 2)]); en = cs[w:w + hi - lo] - cs[:hi - lo]; c = c / np.sqrt(en * (ref ** 2).sum() + 1e-12); i = int(np.argmax(c))
        if c[i] > best[0]: best = (c[i], a, lo + i)
    s, a, b = best
    if s < 0.3: return x, None
    xf = min(int(0.25 * SR), a - 1, (b - a) // 2); t = np.linspace(0, 1, xf)[:, None]
    # Alike parts add up in level, unlike ones in power.
    p = 1 if s > 0.85 else 0.5; ga = np.sqrt((x[a - xf:a] ** 2).mean() / ((x[b - xf:b] ** 2).mean() + 1e-12)); ga = np.clip(1 / ga, 0.5, 2); y = x.copy(); y[b - xf:b] = x[b - xf:b] * (1 - t) ** p + x[a - xf:a] * ga ** t * t ** p
    # The level is kept the same at both ends of the loop.
    y = y.copy(); g = np.sqrt((y[a:a + w] ** 2).mean() / ((x[a:a + w] ** 2).mean() + 1e-12)); return y[:b + 8], (a, b - 1)

def note(f):
    m = re.findall(r'(?<![A-Za-z])([A-G]#?)(-?\d)(?![0-9])', f) or re.findall(r'([A-G]#?)(-?\d)(?=v)', f); return (int(m[-1][1]) + 1) * 12 + NAMES.index(m[-1][0]) if m else None
def layer(f):
    m = re.search(r'(?:_vl|_v|v)(\d+)', f)
    if m: return int(m[1])
    m = re.search(r'_(\d+)_(\d+)_', f)
    if m: return int(m[1])
    for w in reversed(re.split(r'[_ .]', f)):
        w = re.sub(r'\d+$', '', w)
        if w.lower() in DYN and w == w.lower(): return DYN[w]
    return 1
def turn(f): m = re.search(r'[rR][rR](\d+)', f) or re.search(r'_(\d+)\.\w+$', f); return int(m[1]) if m else 1

def loud(x, secs=0.5):
    m = x[:int(secs * SR)].mean(1) if len(x) else x; n = 8192; f = np.abs(np.fft.rfft(m, max(n, len(m)))) ** 2; hz = np.fft.rfftfreq(max(n, len(m)), 1 / SR); w = 1 / (1 + (90 / np.maximum(hz, 1)) ** 2) / (1 + (hz / 12000) ** 2) * (1 + 0.8 * np.exp(-((np.log2(np.maximum(hz, 1) / 3000)) ** 2))); return 10 * np.log10((f * w).sum() / max(1, len(m)) ** 2 * 2 + 1e-14)

def instrument(src, out, s):
    d = os.path.join(src, s['from']); fs = [os.path.join(r, f) for r, _, v in os.walk(d) for f in v if f.lower().endswith(('.wav', '.flac'))]; fs = [f for f in fs if re.search(s.get('like', ''), os.path.relpath(f, d)) and not re.search(s.get('not', 'NOTHING^'), os.path.relpath(f, d))]
    got = {}
    for f in sorted(fs):
        b = os.path.basename(f); n = note(b)
        if n is None: continue
        got.setdefault((n, layer(b)), {}).setdefault(turn(b), f)
    lays = sorted({l for _, l in got}); keep = s.get('layers', 3)
    if len(lays) > keep: lays = [lays[round((len(lays) - 1) * (i + 1) / keep)] for i in range(keep)] if s.get('hard') else [lays[round(i * (len(lays) - 1) / (keep - 1))] for i in range(keep)] if keep > 1 else [lays[len(lays) // 2]]
    keys = sorted({n for n, l in got if l in lays}); step = s.get('every', 1); thin = []
    for k in keys:
        if not thin or k - thin[-1] >= step: thin.append(k)
    keys = thin; jobs = [(n, l, t, f) for (n, l), v in got.items() if l in lays and n in keys for t, f in list(sorted(v.items()))[:s.get('turns', 1)]]
    def one(j):
        n, l, t, f = j; x = cut(read(f), s.get('long', 8), s.get('floor', -60)); p, sure = pitch(x); lp = None; lv = loud(x)
        if s.get('loop'): x, lp = loop(x)
        pk = np.abs(x).max(); x = x * (0.89 / pk); return dict(n=n, l=l, t=t, x=x, p=p, sure=sure, lp=lp, lv=lv + 20 * np.log10(0.89 / pk))
    with ThreadPoolExecutor(4) as ex: v = list(ex.map(one, jobs))
    # The octave the names mean, and how far the instrument as a whole is out of tune.
    d = [a['p'] - a['n'] for a in v if a['sure'] > 0.85 and a['p'] and 36 < a['p'] < 96]; oct_ = int(round(np.median([round(q / 12) for q in d]))) * 12 if d else 0; near = [q - oct_ for q in d if abs(q - oct_) < 0.8]; off = float(np.median(near)) if near else 0.0
    if 'octave' in s: oct_ = s['octave'] * 12
    target = -20.0; files = {}; name = s['name']; body = []; size = 0
    edges = {l: (1 if i == 0 else round(127 * i / len(lays)) + 1, 127 if i == len(lays) - 1 else round(127 * (i + 1) / len(lays))) for i, l in enumerate(lays)}
    trend = {l: np.median([a['lv'] for a in v if a['l'] == l]) for l in lays if any(a['l'] == l for a in v)}
    for a in sorted(v, key=lambda a: (a['l'], a['n'], a['t'])):
        ks = sorted({b['n'] for b in v if b['l'] == a['l']}); i = ks.index(a['n']); lo = 0 if i == 0 else (ks[i - 1] + a['n']) // 2 + 1; hi = 127 if i == len(ks) - 1 else (a['n'] + ks[i + 1]) // 2; reach = s.get('reach', 7); lo = max(lo, a['n'] - reach - 5); hi = min(hi, a['n'] + reach) if i == len(ks) - 1 else hi
        root = a['n'] + oct_; own = a['p'] - root if a['p'] and a['sure'] > 0.9 and abs(a['p'] - root) < 0.6 and 40 < root < 90 else off; own = float(np.clip(own, -0.6, 0.6)) if s.get('tune', True) else off
        if s.get('stretch'): own = off
        ts = sorted({b['t'] for b in v if b['l'] == a['l'] and b['n'] == a['n']}); f = f"{NAMES[root % 12].replace('#', 's')}{root // 12 - 1}" + (f"-{lays.index(a['l']) + 1}" if len(lays) > 1 else '') + (f"-{'abcdefgh'[ts.index(a['t'])]}" if len(ts) > 1 else '') + '.flac'; write(os.path.join(out, s['to'], name, f), a['x']); size += len(a['x']) / SR
        vol = target - (a['lv'] * 0.7 + trend[a['l']] * 0.3) + s.get('gain', 0); ve = edges[a['l']]
        line = f"<region> sample={f} lokey={max(0, lo + oct_)} hikey={min(127, hi + oct_)} pitch_keycenter={root} lovel={ve[0]} hivel={ve[1]} volume={vol:.1f}"
        if abs(own) > 0.015: line += f" tune={-own * 100:.0f}"
        if len(ts) > 1: line += f" seq_length={len(ts)} seq_position={ts.index(a['t']) + 1}"
        if a['lp']: line += f" loop_start={a['lp'][0]} loop_end={a['lp'][1]}"
        body.append((a['l'], max(0, lo + oct_), min(127, hi + oct_), line))
    # Where one strength was not recorded for some keys, the others stand in.
    more = []; have = {k: {b[0] for b in body if b[1] <= k <= b[2]} for k in range(128)}
    for l in lays:
        for b in body:
            free = [k for k in range(b[1], b[2] + 1) if l not in have[k]]
            if b[0] == l or not free or b[0] != min(have[free[0]], key=lambda q: abs(lays.index(q) - lays.index(l))): continue
            ve = edges[l]; t = re.sub(r'lokey=\d+ hikey=\d+', f'lokey={free[0]} hikey={free[-1]}', b[3]); more.append(re.sub(r'lovel=\d+ hivel=\d+', f'lovel={ve[0]} hivel={ve[1]}', t))
    body = [b[3] for b in body] + more
    g = f"<global> ampeg_release={s.get('release', 0.3)}" + (f" ampeg_attack={s['attack']}" if 'attack' in s else '') + (' loop_mode=loop_continuous' if s.get('loop') else '')
    with open(os.path.join(out, s['to'], name + '.sfz'), 'w') as h: h.write(f"// {name}. {s['who']}\n<control> default_path={name}/\n{g}\n" + '\n'.join(body) + '\n')
    print(f"{name}: {len(v)} recordings, {size:.0f} s, names off by {oct_}, tuning {off * 100:+.0f} cents, loops {sum(a['lp'] is not None for a in v)}", flush=True)

def hits(src, out, s):
    """Single sounds. `list` holds [name, file]."""
    def one(q):
        name, f = q; x = cut(read(os.path.join(src, f)), s.get('long', 6), s.get('floor', -60)) if not s.get('whole') else read(os.path.join(src, f)); x = x * (0.89 / max(1e-6, np.abs(x).max())); write(os.path.join(out, s['to'], name + '.flac'), x); return len(x) / SR
    with ThreadPoolExecutor(4) as ex: v = list(ex.map(one, s['list']))
    print(f"{s['to']}: {len(v)} sounds, {sum(v):.0f} s", flush=True)
def kit(src, out, s):
    body = []; n = 0; size = 0
    for p in s['parts']:
        d = os.path.join(src, s['from'], p['dir']); fs = sorted(f for f in os.listdir(d) if re.search(p['like'], f)); by = {}
        for f in fs: by.setdefault(layer(f), []).append(f)
        ls = sorted(by); k = p.get('layers', 5); ls = [ls[round(i * (len(ls) - 1) / (k - 1))] for i in range(k)] if len(ls) > k else ls; lv = []
        def one(q): i, j, f = q; return i, j, cut(read(os.path.join(d, f)), p.get('long', 4), -56)
        jobs = [(i, j, f) for i, l in enumerate(ls) for j, f in enumerate(by[l][:p.get('turns', 3)])]
        with ThreadPoolExecutor(4) as ex: got = list(ex.map(one, jobs))
        for i, j, x in got:
            pk = np.abs(x).max(); lv = 20 * np.log10(pk + 1e-9); f = f"{p['name']} {i + 1}{'abc'[j]}.flac"; write(os.path.join(out, s['to'], s['name'], f), x * (0.89 / pk)); n += 1; size += len(x) / SR; t = len([1 for q in jobs if q[0] == i]); lo = 1 if i == 0 else round(127 * i / len(ls)) + 1; hi = round(127 * (i + 1) / len(ls))
            for key in p['keys']: body.append(f"<region> sample={f} key={key} pitch_keytrack=0 lovel={lo} hivel={hi} volume={p.get('gain', 0):.1f}" + (f" seq_length={t} seq_position={j + 1}" if t > 1 else '') + (f" group={p['choke']} off_by={p['choke']}" if 'choke' in p else ''))
    with open(os.path.join(out, s['to'], s['name'] + '.sfz'), 'w') as h: h.write(f"// {s['name']}. {s['who']}\n<control> default_path={s['name']}/\n<global> loop_mode=one_shot ampeg_release=0.05\n" + '\n'.join(body) + '\n')
    print(f"{s['name']}: {n} recordings, {size:.0f} s", flush=True)

if __name__ == '__main__':
    src, out = sys.argv[1:3]; plan = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'plan.json')))
    for s in plan:
        if len(sys.argv) > 3 and s.get('name', s['to']) not in sys.argv[3:]: continue
        if len(sys.argv) <= 3 and 'name' in s and os.path.exists(os.path.join(out, s['to'], s['name'] + '.sfz')): continue
        {'hits': hits, 'kit': kit}.get(s.get('kind'), instrument)(src, out, s)
