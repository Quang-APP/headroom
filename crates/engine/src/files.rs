//! Sound files: reading, writing, stretching, and keeping what was read.
use dsp::{Sample, inst::keys::{Region, Set}, env::Adsr};
use std::{collections::HashMap, fs, io::Write, path::{Path, PathBuf}, sync::{Arc, Mutex, mpsc}, thread};

/// Decoded media properties, with exact frame count. Packet scans do not retain PCM.
#[derive(Clone, Copy, Debug)]
pub struct AudioInfo { pub frames: usize, pub sr: u32, pub stereo: bool, pub root: Option<u8>, pub lp: Option<(u32,u32)>, pub tempo: Option<f32> }

/// Reads any of the usual sound files.
pub fn read(path: &Path) -> Result<Sample, String> { read_inner(path, None, usize::MAX) }
/// Decodes up to a caller-supplied duration, rejecting rather than truncating large files.
pub fn read_bounded(path: &Path, max_seconds: u32) -> Result<Sample, String> { read_inner(path, Some(max_seconds), usize::MAX) }

/// Stream validated decoded packets without allocating a complete left/right sample.
/// The last argument is the decoder's frame-count hint (which can differ for gapless formats).
pub fn scan_bounded(path: &Path, max_seconds: u32, visit: impl FnMut(&[f32], usize, u32, Option<u64>) -> Result<(), String>) -> Result<AudioInfo,String> {
    scan_inner(path, Some(max_seconds), visit)
}
fn read_inner(path: &Path, bound: Option<u32>, max_bytes: usize) -> Result<Sample, String> {
    let mut s = Sample::default();
    let info = scan_inner(path, bound, |samples, ch, rate, hint| {
        let n = samples.len() / ch;
        let before = s.l.len();
        // Delay allocating a right channel until it actually differs: mono and dual
        // mono remain mono, exactly as the old final equality check dictated.
        let differs = ch > 1 && samples.chunks_exact(ch).any(|f| f[0] != f[1]);
        let stereo = !s.r.is_empty() || differs;
        let frames = before.checked_add(n).ok_or("Audio frame count overflow")?;
        let channels = if stereo { 2 } else { 1 };
        if frames.checked_mul(channels*4).is_none_or(|b| b > max_bytes) { return Err("Decoded media exceeds MCP memory budget; shorten/split assets or increase --max-decoded-mib".into()); }
        // Reserve only a bounded, credible declared length rather than doubling a
        // multi-megabyte vector. Compressed streams may have no reliable length.
        let suggested = hint.and_then(|v| usize::try_from(v).ok()).filter(|n| *n >= frames && bound.is_some_and(|seconds| *n <= rate as usize * seconds as usize))
            .filter(|n| n.checked_mul(channels*4).is_some_and(|b| b <= max_bytes));
        let reserve = |v: &mut Vec<f32>, want: usize| -> Result<(),String> {
            if want > v.capacity() { v.try_reserve_exact(want.saturating_sub(v.len())).map_err(|_|"Cannot allocate decoded media".to_string())?; } Ok(())
        };
        let limit=max_bytes/(channels*4);
        let growth=|cap:usize|suggested.unwrap_or(cap.saturating_mul(2).max(frames.saturating_add(rate as usize)).min(limit));
        if before == 0 || frames > s.l.capacity() { {let cap=growth(s.l.capacity());reserve(&mut s.l,cap)?;}; }
        if stereo {
            if s.r.is_empty() { {let cap=growth(s.r.capacity());reserve(&mut s.r,cap)?;}; s.r.extend_from_slice(&s.l); }
            if frames > s.r.capacity() { {let cap=growth(s.r.capacity());reserve(&mut s.r,cap)?;}; }
            for f in samples.chunks_exact(ch) { s.l.push(f[0]); s.r.push(if ch > 1 { f[1] } else { f[0] }); }
        } else { for f in samples.chunks_exact(ch) { s.l.push(f[0]); } }
        Ok(())
    })?;
    // If a corrupt stereo file contains only nonfinite equal-channel values,
    // retain the legacy channel classification without changing normal mono files.
    if info.stereo && s.r.is_empty() { if info.frames.checked_mul(8).is_none_or(|b|b>max_bytes){return Err("Decoded media exceeds MCP memory budget".into());} s.r = s.l.clone(); }
    s.sr=info.sr as f32; s.root=info.root; s.lp=info.lp; s.tempo=info.tempo;
    s.l.shrink_to_fit(); s.r.shrink_to_fit(); Ok(s)
}
fn scan_inner(path: &Path, bound: Option<u32>, mut visit: impl FnMut(&[f32], usize, u32, Option<u64>)->Result<(),String>) -> Result<AudioInfo,String> {
    use symphonia::core::{audio::SampleBuffer, codecs::DecoderOptions, errors::Error, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};
    let f = fs::File::open(path).map_err(|e| e.to_string())?; let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let extra = if ext == "wav" { chunks(path) } else { Default::default() };
    let mss = MediaSourceStream::new(Box::new(f), Default::default()); let mut hint = Hint::new(); hint.with_extension(&ext);
    let p = symphonia::default::get_probe().format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default()).map_err(|e| e.to_string())?;
    let mut fmt = p.format; let t = fmt.tracks().iter().find(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL).ok_or("no sound in this file")?; let id = t.id;
    let declared=t.codec_params.n_frames;
    let mut dec = symphonia::default::get_codecs().make(&t.codec_params, &DecoderOptions::default()).map_err(|e| e.to_string())?;
    let mut rate = t.codec_params.sample_rate.unwrap_or(44100); let mut buf: Option<SampleBuffer<f32>> = None; let mut layout = None;
    let mut frames=0usize; let mut wide=false; let mut different=false;
    loop {
        let pk = match fmt.next_packet() { Ok(p) => p, Err(Error::IoError(ref e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break, Err(e) if bound.is_some() => return Err(e.to_string()), Err(_) => break }; if pk.track_id()!=id {continue;}
        match dec.decode(&pk) {
            Ok(a)=>{
                let spec=*a.spec(); let ch=spec.channels.count().max(1);
                if bound.is_some() && frames>0 && spec.rate!=rate {return Err("Audio changes sample rate midstream; convert to a fixed-rate file".into());}
                rate=spec.rate; if rate==0 || bound.is_some() && rate>192000 {return Err("Audio exceeds configured sample rate or duration limit".into());}
                if layout!=Some((spec.rate,spec.channels)) || buf.as_ref().is_none_or(|b|b.capacity()<a.capacity()*ch) {buf=Some(SampleBuffer::new(a.capacity() as u64,spec));layout=Some((spec.rate,spec.channels));}
                let b=buf.as_mut().unwrap();b.copy_interleaved_ref(a);let samples=b.samples();
                frames=frames.checked_add(samples.len()/ch).ok_or("Audio frame count overflow")?;
                if bound.is_some_and(|seconds|frames>rate as usize*seconds as usize){return Err("Audio exceeds configured sample rate or duration limit".into());}
                wide|=ch>1; different|=samples.chunks_exact(ch).any(|f|f[0] != if ch>1{f[1]}else{f[0]});
                visit(samples,ch,rate,declared)?;
            }
            Err(e) if bound.is_some()=>return Err(e.to_string()), Err(Error::DecodeError(_))=>{}, Err(_)=>break,
        }
        if frames as f32>rate as f32*3600.0{break;}
    }
    if frames==0{return Err("empty".into());}
    Ok(AudioInfo{frames,sr:rate,stereo:wide&&different,root:extra.0,lp:extra.1.filter(|l|l.1 as usize<=frames&&l.0<l.1),tempo:extra.2})
}
/// WAV metadata is only a handful of bytes. Seek past the PCM rather than
/// reading a potentially 128-MiB file merely to inspect its smpl/acid chunks.
fn chunks(path: &Path) -> (Option<u8>, Option<(u32,u32)>, Option<f32>) {
    use std::io::{Read,Seek,SeekFrom};
    let mut o=(None,None,None); let Ok(mut f)=fs::File::open(path) else{return o}; let Ok(size)=f.metadata().map(|m|m.len())else{return o}; let mut at=12u64;
    while at.checked_add(8).is_some_and(|n|n<=size) {
        let mut h=[0;8];if f.seek(SeekFrom::Start(at)).is_err()||f.read_exact(&mut h).is_err(){break;}
        let n=u32::from_le_bytes(h[4..8].try_into().unwrap()) as u64; let d=at+8;
        let Some(next)=d.checked_add(n).and_then(|x|x.checked_add(n&1))else{break;};if d+n>size{break;}
        let u=|b:&[u8],i:usize|b.get(i..i+4).map_or(0,|v|u32::from_le_bytes(v.try_into().unwrap()));
        if &h[..4]==b"smpl"&&n>=36 {let mut b=[0;60];let k=n.min(60) as usize;if f.read_exact(&mut b[..k]).is_err(){break;}let key=u(&b,12);if (1..127).contains(&key){o.0=Some(key as u8);}if u(&b,28)>0&&n>=60{if let Some(end)=u(&b,48).checked_add(1){o.1=Some((u(&b,44),end));}}}
        if &h[..4]==b"acid"&&n>=24 {let mut b=[0;24];if f.read_exact(&mut b).is_err(){break;}let t=f32::from_bits(u(&b,20));if t>30.0&&t<300.0&&u(&b,0)&1==0{o.2=Some(t);}}
        if next<=at{break;}at=next;
    }o
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Kind { Wav16, Wav24, Wav32, Flac, Ogg, Mp3 }
impl Kind { pub fn ext(self) -> &'static str { match self { Kind::Wav16 | Kind::Wav24 | Kind::Wav32 => "wav", Kind::Flac => "flac", Kind::Ogg => "ogg", Kind::Mp3 => "mp3" } } }
/// Writes a sound file. A half-written file never takes the place of a good one.
pub fn write(path: &Path, l: &[f32], r: &[f32], sr: u32, kind: Kind) -> Result<(), String> {
    let tmp = path.with_extension(format!("{}.part", kind.ext())); let e = |e: std::io::Error| e.to_string(); let mut rng = dsp::util::Rng::new(77);
    // Two dice make the rounding of 16 bits inaudible.
    let mut dither = |x: f32, top: f32| ((x.clamp(-1.0, 1.0) * top + rng.unit() - rng.unit()).round()).clamp(-top - 1.0, top) as i32;
    match kind {
        Kind::Wav16 | Kind::Wav24 | Kind::Wav32 => { let by = match kind { Kind::Wav16 => 2u32, Kind::Wav24 => 3, _ => 4 }; let fl = kind == Kind::Wav32; let data = l.len() as u32 * 2 * by; let mut f = std::io::BufWriter::new(fs::File::create(&tmp).map_err(e)?); let mut h = vec![]; h.extend(b"RIFF"); h.extend((36 + data).to_le_bytes()); h.extend(b"WAVEfmt "); h.extend(16u32.to_le_bytes()); h.extend(if fl { 3u16 } else { 1 }.to_le_bytes()); h.extend(2u16.to_le_bytes()); h.extend(sr.to_le_bytes()); h.extend((sr * 2 * by).to_le_bytes()); h.extend((2 * by as u16).to_le_bytes()); h.extend((by as u16 * 8).to_le_bytes()); h.extend(b"data"); h.extend(data.to_le_bytes()); f.write_all(&h).map_err(e)?;
            for i in 0..l.len() { for x in [l[i], r[i]] { match kind { Kind::Wav16 => f.write_all(&(dither(x, 32767.0) as i16).to_le_bytes()), Kind::Wav24 => f.write_all(&((x.clamp(-1.0, 1.0) * 8388607.0).round() as i32).to_le_bytes()[..3]), _ => f.write_all(&x.to_le_bytes()) }.map_err(e)?; } } f.flush().map_err(e)?; }
        Kind::Flac => { use flacenc::component::BitRepr; use flacenc::error::Verify; let mut v = Vec::with_capacity(l.len() * 2); for i in 0..l.len() { for x in [l[i], r[i]] { v.push((x.clamp(-1.0, 1.0) * 8388607.0).round() as i32); } } let c = flacenc::config::Encoder::default().into_verified().map_err(|e| format!("{e:?}"))?; let src = flacenc::source::MemSource::from_samples(&v, 2, 24, sr as usize); let mut s = flacenc::encode_with_fixed_block_size(&c, src, c.block_size).map_err(|e| format!("{e:?}"))?; /* The last block is shorter and does not count; some readers trip over it otherwise. */ s.stream_info_mut().set_block_sizes(c.block_size, c.block_size).map_err(|e| format!("{e:?}"))?; let mut sink = flacenc::bitsink::ByteSink::new(); s.write(&mut sink).map_err(|e| format!("{e:?}"))?; fs::write(&tmp, sink.as_slice()).map_err(e)?; }
        Kind::Ogg => { use std::num::{NonZeroU32, NonZeroU8}; let f = std::io::BufWriter::new(fs::File::create(&tmp).map_err(e)?); let mut b = vorbis_rs::VorbisEncoderBuilder::new(NonZeroU32::new(sr).ok_or("rate")?, NonZeroU8::new(2).unwrap(), f).map_err(|e| e.to_string())?; b.bitrate_management_strategy(vorbis_rs::VorbisBitrateManagementStrategy::QualityVbr { target_quality: 0.7 }); let mut enc = b.build().map_err(|e| e.to_string())?; for (a, c) in l.chunks(2048).zip(r.chunks(2048)) { enc.encode_audio_block([a, c]).map_err(|e| e.to_string())?; } enc.finish().map_err(|e| e.to_string())?; }
        Kind::Mp3 => { use mp3lame_encoder::{Bitrate, Builder, DualPcm, FlushNoGap, Quality}; let mut b = Builder::new().ok_or("mp3")?; let m = |e| format!("{e:?}"); b.set_num_channels(2).map_err(m)?; b.set_sample_rate(sr).map_err(m)?; b.set_brate(Bitrate::Kbps320).map_err(m)?; b.set_quality(Quality::Best).map_err(m)?; let mut enc = b.build().map_err(m)?; let mut out = Vec::with_capacity(mp3lame_encoder::max_required_buffer_size(l.len()) + 8192); let n = enc.encode(DualPcm { left: l, right: r }, out.spare_capacity_mut()).map_err(|e| format!("{e:?}"))?; unsafe { out.set_len(out.len() + n) }; out.reserve(8192); let n = enc.flush::<FlushNoGap>(out.spare_capacity_mut()).map_err(|e| format!("{e:?}"))?; unsafe { out.set_len(out.len() + n) }; fs::write(&tmp, out).map_err(e)?; }
    }
    fs::rename(&tmp, path).map_err(e)
}

unsafe extern "C" { fn headroom_stretch(l: *const f32, r: *const f32, n: i32, ol: *mut f32, or: *mut f32, m: i32, semis: f32, sr: f32) -> i32; }
/// Longer or shorter without changing pitch, and the other way round. Slow: not for the sound thread.
pub fn stretch(s: &Sample, ratio: f64, semis: f32) -> Sample {
    let m = ((s.len() as f64 * ratio).round() as usize).max(1); let (mut l, mut r) = (vec![0.0; m], vec![0.0; m]);
    let ok = unsafe { headroom_stretch(s.l.as_ptr(), s.right().as_ptr(), s.len() as i32, l.as_mut_ptr(), r.as_mut_ptr(), m as i32, semis, s.sr) };
    if ok == 0 { // Too short for it: plain resampling keeps at least the length.
        let k = s.len() as f64 / m as f64; for i in 0..m { let y = s.sinc(i as f64 * k, k as f32); l[i] = y[0]; r[i] = y[1]; } }
    if s.r.is_empty() { r = vec![]; } Sample { sr: s.sr, l, r, ..Default::default() }
}

/// Where the sounds that come with the app lie. In a song they are written as "@/Drums/...".
#[derive(Clone, Default)] pub struct Roots { pub library: PathBuf, /// The folder of the song, for files that lie beside it: "./...".
    pub song: Option<PathBuf> }
impl Roots {
    pub fn find(&self, s: &str) -> PathBuf { if let Some(x) = s.strip_prefix("@/") { self.library.join(x) } else if let Some(x) = s.strip_prefix("./") { self.song.clone().unwrap_or_default().join(x) } else { PathBuf::from(s) } }
    pub fn name(&self, p: &Path) -> String { let sl = |p: &Path| p.to_string_lossy().replace('\\', "/"); if let Ok(x) = p.strip_prefix(&self.library) { return format!("@/{}", sl(x)); } if let Some(d) = &self.song && let Ok(x) = p.strip_prefix(d) { return format!("./{}", sl(x)); } p.to_string_lossy().into_owned() }
}

/// Keep the file a project-relative name denotes when Save As moves the song.
/// Use a relative name in the destination if possible, otherwise retain its
/// original absolute path. No copying or moving of assets is involved.
pub struct MediaRebase {
    old: Option<PathBuf>,
    new: Option<PathBuf>,
    library: Option<PathBuf>,
    channels: HashMap<usize, (Arc<song::Channel>, Arc<song::Channel>)>,
    tracks: HashMap<usize, (Arc<song::Track>, Arc<song::Track>)>,
}
impl MediaRebase {
    pub fn new(from: &Roots, to: &Roots) -> Result<Self, String> {
        let full = |p: &Path| (if p.as_os_str().is_empty() { std::env::current_dir() } else { std::path::absolute(p) }).map_err(|e| e.to_string());
        let old = from.song.as_deref().map(full).transpose()?;
        let new = to.song.as_deref().map(full).transpose()?;
        let library = (!to.library.as_os_str().is_empty()).then(|| full(&to.library)).transpose()?;
        Ok(Self { old, new, library, channels: Default::default(), tracks: Default::default() })
    }
    pub fn changed(&self) -> bool { self.old.is_some() && self.old != self.new }
    fn path(&self, name: &str) -> Result<Option<String>, String> {
        if !self.changed() { return Ok(None); }
        let Some(rel) = name.strip_prefix("./") else { return Ok(None) };
        // The path is textual, including an optional SoundFont #bank:preset.
        // Joining it preserves that suffix exactly, without opening the file.
        let path = self.old.as_ref().unwrap().join(rel);
        let relative = |root: &Option<PathBuf>| root.as_ref().and_then(|d| path.strip_prefix(d).ok());
        let (prefix, path) = if let Some(p) = relative(&self.new) { ("./", p) }
            else if let Some(p) = relative(&self.library) { ("@/", p) }
            else { ("", path.as_path()) };
        let path = path.to_str().ok_or("The original media path cannot be represented in a song file")?;
        #[cfg(windows)] let path = path.replace('\\', "/");
        Ok(Some(format!("{prefix}{path}")))
    }
    pub fn apply(&mut self, s: &mut song::Song) -> Result<(), String> {
        if !self.changed() { return Ok(()); }
        for c in &mut s.channels {
            let key = Arc::as_ptr(c) as usize;
            if let Some((_, new)) = self.channels.get(&key) { *c = new.clone(); continue; }
            let audio = c.audio.as_ref().map(|a| self.path(&a.file)).transpose()?.flatten();
            let sound = self.path(&c.inst.sound)?;
            if audio.is_none() && sound.is_none() { continue; }
            let mut new = (**c).clone();
            if let Some(path) = audio { new.audio.as_mut().unwrap().file = path; }
            if let Some(path) = sound { new.inst.sound = path; }
            let new = Arc::new(new);
            self.channels.insert(key, (c.clone(), new.clone()));
            *c = new;
        }
        for t in &mut s.tracks {
            let key = Arc::as_ptr(t) as usize;
            if let Some((_, new)) = self.tracks.get(&key) { *t = new.clone(); continue; }
            let changes: Vec<_> = t.slots.iter().map(|slot| self.path(&slot.dev.sound)).collect::<Result<_, _>>()?;
            if changes.iter().all(Option::is_none) { continue; }
            let mut new = (**t).clone();
            for (slot, path) in new.slots.iter_mut().zip(changes) { if let Some(path) = path { slot.dev.sound = path; } }
            let new = Arc::new(new);
            self.tracks.insert(key, (t.clone(), new.clone()));
            *t = new;
        }
        Ok(())
    }
}

/// Reads an SFZ instrument: the common part of the format, enough for free sample sets.
pub fn sfz(path: &Path, get: &dyn Fn(&Path) -> Result<Arc<Sample>, String>) -> Result<Set, String> {
    sfz_inner(path, get, &|p| Ok(p.to_owned()), false)
}
/// Strict SFZ parser for a constrained local workspace. Every include and sample is validated by the caller.
pub fn sfz_checked(path: &Path, get: &dyn Fn(&Path) -> Result<Arc<Sample>, String>, guard: &dyn Fn(&Path) -> Result<PathBuf, String>) -> Result<Set, String> {
    sfz_inner(path, get, guard, true)
}
fn sfz_inner(path: &Path, get: &dyn Fn(&Path) -> Result<Arc<Sample>, String>, guard: &dyn Fn(&Path) -> Result<PathBuf, String>, strict: bool) -> Result<Set, String> {
    let text = include(path, 0, guard, strict)?; let dir = path.parent().unwrap_or(Path::new("")); let mut set = Set { name: path.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned()), ..Default::default() };
    let mut control: HashMap<String, String> = HashMap::new(); let (mut global, mut master, mut group) = (HashMap::new(), HashMap::new(), HashMap::new()); let mut cur: HashMap<String, String> = HashMap::new(); let mut head = String::new(); let mut miss = 0; let mut error = None;
    let mut flush = |head: &str, cur: &mut HashMap<String, String>, set: &mut Set| { let c = std::mem::take(cur); match head { "control" => control = c, "global" => { global = c; master = HashMap::new(); group = HashMap::new(); } "master" => { master = c; group = HashMap::new(); } "group" => group = c, "region" => { let g = |k: &str| c.get(k).or_else(|| group.get(k)).or_else(|| master.get(k)).or_else(|| global.get(k)).map(|s| s.as_str());
        if let Err(e) = region(&g, control.get("default_path").map_or("", |s| s), control.get("note_offset").and_then(|s| s.parse().ok()).unwrap_or(0), dir, get, set) { miss += 1; if miss == 1 { if strict { error = Some(e); } else { eprintln!("{}: {e}", path.display()); } } } } _ => {} } };
    for line in text.lines() { let line = line.split("//").next().unwrap(); let mut rest = line.trim(); while !rest.is_empty() { if rest.starts_with('<') { let Some(e) = rest.find('>') else { break }; flush(&head, &mut cur, &mut set); head = rest[1..e].to_string(); rest = rest[e + 1..].trim_start(); continue; } let Some(e) = rest.find('=') else { break }; let key = rest[..e].trim().to_string(); let val = &rest[e + 1..]; // A value runs until the next "word=" or tag.
            let mut end = val.len(); let mut from = 0; while let Some(sp) = val[from..].find([' ', '\t']) { let a = from + sp; let after = val[a..].trim_start(); if after.starts_with('<') || after.split(['=', ' ', '\t']).next().is_some_and(|w| !w.is_empty() && after[w.len()..].starts_with('=') && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) { end = a; break; } from = a + 1; if from >= val.len() { break; } }
            cur.insert(key, val[..end].trim().to_string()); rest = val[end..].trim_start(); } }
    flush(&head, &mut cur, &mut set); if let Some(e) = error { return Err(e); } if set.regions.is_empty() { return Err("no sounds found".into()); } set.once = set.regions.iter().all(|r| r.env.s > 0.0 && r.lp.is_none()) && set.once; set.index(); Ok(set)
}
fn include(p: &Path, deep: u8, guard: &dyn Fn(&Path) -> Result<PathBuf, String>, strict: bool) -> Result<String, String> {
    let checked = guard(p)?; let b = fs::read(&checked).map_err(|e| e.to_string())?; let s = String::from_utf8_lossy(&b).into_owned();
    if deep > 4 { if strict && s.contains("#include") { return Err("SFZ include depth exceeds four".into()); } return Ok(s); }
    if !s.contains("#include") { return Ok(s); }
    let mut o = String::new();
    for l in s.lines() {
        if let Some(x) = l.trim().strip_prefix("#include") {
            let f = x.trim().trim_matches('"').replace('\\', "/");
            let sub = include(&p.parent().unwrap_or(Path::new("")).join(f), deep + 1, guard, strict);
            if strict { o += &sub?; } else { o += &sub.unwrap_or_default(); }
        } else { o += l; }
        o.push('\n'); if strict && o.len() > 8 * 1024 * 1024 { return Err("SFZ text exceeds limit".into()); }
    }
    Ok(o)
}

fn key(s: &str) -> Option<i32> { if let Ok(n) = s.parse() { return Some(n); } let b = s.as_bytes(); let base = match b.first()?.to_ascii_lowercase() { b'c' => 0, b'd' => 2, b'e' => 4, b'f' => 5, b'g' => 7, b'a' => 9, b'b' => 11, _ => return None }; let (acc, rest) = match b.get(1)? { b'#' => (1, &s[2..]), b'b' => (-1, &s[2..]), _ => (0, &s[1..]) }; Some((rest.parse::<i32>().ok()? + 1) * 12 + base + acc) }
fn region<'a>(g: &dyn Fn(&str) -> Option<&'a str>, base: &str, shift: i32, dir: &Path, get: &dyn Fn(&Path) -> Result<Arc<Sample>, String>, set: &mut Set) -> Result<(), String> {
    let num = |k: &str, d: f32| g(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d); let trig = g("trigger").unwrap_or("attack"); if !matches!(trig, "attack" | "release") { return Ok(()); }
    let file = format!("{base}{}", g("sample").ok_or("no sample")?).replace('\\', "/"); if file.starts_with('*') { return Ok(()); } let s = get(&dir.join(file))?;
    let k = |n: &str| g(n).and_then(key).map(|v| v + shift); let one = k("key"); let (lo, hi) = (k("lokey").or(one).unwrap_or(0), k("hikey").or(one).unwrap_or(127)); if hi < 0 || lo > 127 || hi < lo { return Ok(()); }
    let root = k("pitch_keycenter").or(one).map(|v| v as f32).or(s.root.map(|r| r as f32)).unwrap_or(60.0); let n = s.len() as u32; let mode = g("loop_mode").or(g("loopmode")).unwrap_or(if s.lp.is_some() { "loop_continuous" } else { "no_loop" }); if mode == "one_shot" { set.once = true; }
    let lp = if mode.starts_with("loop") { match (g("loop_start").or(g("loopstart")).and_then(|v| v.parse().ok()), g("loop_end").or(g("loopend")).and_then(|v| v.parse::<u32>().ok())) { (Some(a), Some(b)) => Some((a, b + 1)), _ => s.lp } } else { None }.filter(|l| l.1 <= n && l.1 > l.0 + 8);
    set.regions.push(Region { lo: lo.clamp(0, 127) as u8, hi: hi.clamp(0, 127) as u8, vlo: num("lovel", 0.0) as u8, vhi: num("hivel", 127.0).min(127.0) as u8, root: root - num("tune", 0.0) / 100.0 - num("transpose", 0.0), gain: num("volume", 0.0) + num("group_volume", 0.0), pan: num("pan", 0.0) / 100.0, turn: (num("seq_position", 1.0) as u8) % (num("seq_length", 1.0).max(1.0) as u8), turns: num("seq_length", 1.0).max(1.0) as u8, start: num("offset", 0.0) as u32, end: num("end", n as f32).max(1.0) as u32, lp, env: Adsr { a: num("ampeg_attack", 0.0), h: num("ampeg_hold", 0.0), d: num("ampeg_decay", 0.0).max(0.002), s: num("ampeg_sustain", 100.0) / 100.0, r: num("ampeg_release", 0.05).max(0.01) }, choke: num("group", 0.0).max(num("off_by", 0.0)).min(255.0) as u8 * g("off_by").is_some() as u8, track: num("pitch_keytrack", 100.0) / 100.0, release: trig == "release", cut: num("cutoff", 0.0), sample: s }); Ok(())
}

/// Reads one instrument out of an SF2 file.
pub fn sf2(path: &Path, bank: u16, preset: u16) -> Result<Set, String> { let f = Sf2::open(path)?; f.set(bank, preset) }
/// Enumerate presets by seeking over sample data; avoid loading the entire
/// SoundFont just to read 38-byte preset headers.
pub fn sf2_presets(path:&Path)->Result<Vec<(u16,u16,String)>,String>{
    use std::io::{Read,Seek,SeekFrom};
    let mut f=fs::File::open(path).map_err(|e|e.to_string())?;
    let size=f.metadata().map_err(|e|e.to_string())?.len(); let io=|e:std::io::Error|e.to_string();
    let mut header=[0u8;12]; f.read_exact(&mut header).map_err(io)?;
    if &header[..4]!=b"RIFF"||&header[8..]!=b"sfbk"{return Err("not a SoundFont".into());}
    let mut at=12u64;let mut c:HashMap<[u8;4],(u64,u64)>=HashMap::new();
    let read_header=|f:&mut fs::File,at:u64|->Result<([u8;4],u64),String>{let mut b=[0u8;8];f.seek(SeekFrom::Start(at)).map_err(io)?;f.read_exact(&mut b).map_err(io)?;Ok((b[..4].try_into().unwrap(),u32::from_le_bytes(b[4..8].try_into().unwrap())as u64))};
    while at.checked_add(8).is_some_and(|x|x<=size){
        let(id,n)=read_header(&mut f,at)?;let d=at+8;let end=d.checked_add(n).ok_or("damaged SoundFont")?;if end>size{return Err("damaged SoundFont".into());}
        if &id==b"LIST"&&n>=4{let mut k=d+4;while k.checked_add(8).is_some_and(|x|x<=end){let(id,m)=read_header(&mut f,k)?;let p=k+8;let e=p.checked_add(m).ok_or("damaged SoundFont")?;if e>end{return Err("damaged SoundFont".into());}c.insert(id,(p,m));k=e+(m&1);}}
        at=end+(n&1);
    }
    for k in [b"smpl",b"phdr",b"pbag",b"pgen",b"inst",b"ibag",b"igen",b"shdr"]{if !c.contains_key(k){return Err("damaged SoundFont".into());}}
    let(p,n)=c[b"phdr"];let count=(n/38).saturating_sub(1);
    if count>100_000{return Err("SoundFont has too many preset headers".into());}
    let mut out=Vec::with_capacity(count as usize);f.seek(SeekFrom::Start(p)).map_err(io)?;
    for _ in 0..count{let mut b=[0u8;38];f.read_exact(&mut b).map_err(io)?;let name=String::from_utf8_lossy(&b[..20]).trim_end_matches('\0').split('\0').next().unwrap_or("").trim().to_string();out.push((u16::from_le_bytes(b[22..24].try_into().unwrap()),u16::from_le_bytes(b[20..22].try_into().unwrap()),name));}
    out.sort();Ok(out)
}
pub struct Sf2 { b: Vec<u8>, c: HashMap<[u8; 4], (usize, usize)> }
impl Sf2 {
    pub fn open(p: &Path) -> Result<Sf2, String> { let b = fs::read(p).map_err(|e| e.to_string())?; if b.len() < 12 || &b[..4] != b"RIFF" || &b[8..12] != b"sfbk" { return Err("not a SoundFont".into()); } let mut c = HashMap::new(); let mut at = 12; while at + 12 <= b.len() { let n = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize; if &b[at..at + 4] == b"LIST" { let mut k = at + 12; let end = (at + 8 + n).min(b.len()); while k + 8 <= end { let m = u32::from_le_bytes(b[k + 4..k + 8].try_into().unwrap()) as usize; if k + 8 + m > b.len() { break; } c.insert(b[k..k + 4].try_into().unwrap(), (k + 8, m)); k += 8 + m + (m & 1); } } at += 8 + n + (n & 1); } for k in [b"smpl", b"phdr", b"pbag", b"pgen", b"inst", b"ibag", b"igen", b"shdr"] { if !c.contains_key(k) { return Err("damaged SoundFont".into()); } } Ok(Sf2 { b, c }) }
    fn u16(&self, i: usize) -> u16 { self.b.get(i..i + 2).map_or(0, |x| u16::from_le_bytes(x.try_into().unwrap())) }
    fn u32(&self, i: usize) -> u32 { self.b.get(i..i + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap())) }
    fn name(&self, i: usize) -> String { String::from_utf8_lossy(&self.b[i..i + 20]).trim_end_matches('\0').split('\0').next().unwrap_or("").trim().to_string() }
    /// Bank, number and name of everything in it.
    pub fn list(&self) -> Vec<(u16, u16, String)> { let (a, n) = self.c[b"phdr"]; let mut v: Vec<_> = (0..(n / 38).saturating_sub(1)).map(|i| { let p = a + i * 38; (self.u16(p + 22), self.u16(p + 20), self.name(p)) }).collect(); v.sort(); v }
    fn zones(&self, bag: &[u8; 4], generators: &[u8; 4], from: usize, to: usize) -> Vec<HashMap<u16, u16>> { let (ba, _) = self.c[bag]; let (ga, _) = self.c[generators]; (from..to).map(|z| { let (a, b) = (self.u16(ba + z * 4) as usize, self.u16(ba + z * 4 + 4) as usize); (a..b.max(a)).map(|g| (self.u16(ga + g * 4), self.u16(ga + g * 4 + 2))).collect() }).collect() }
    pub fn set(&self, bank: u16, preset: u16) -> Result<Set, String> { self.set_guarded(bank,preset,None) }
    fn set_guarded(&self, bank:u16,preset:u16,guard:Option<&MediaGuard>)->Result<Set,String>{
        let (ph, pn) = self.c[b"phdr"]; let p = (0..(pn / 38).saturating_sub(1)).map(|i| ph + i * 38).find(|p| self.u16(p + 20) == preset && self.u16(p + 22) == bank).ok_or("no such sound")?; let mut set = Set { name: self.name(p), once: bank == 128, ..Default::default() }; let (ih, _) = self.c[b"inst"]; let (sh, sn) = self.c[b"shdr"]; let (sm, sl) = self.c[b"smpl"]; let mut have: HashMap<(usize, Option<usize>), Arc<Sample>> = HashMap::new();
        let i16_ = |v: u16| v as i16 as f32; let tc = |v: f32| (v / 1200.0).exp2(); let mut pg = HashMap::new();
        for (zi, z) in self.zones(b"pbag", b"pgen", self.u16(p + 24) as usize, self.u16(p + 62) as usize).into_iter().enumerate() {
            let Some(&inst) = z.get(&41) else { if zi == 0 { pg = z; } continue }; let ip = ih + inst as usize * 22; let mut ig: HashMap<u16, u16> = HashMap::new(); let zones = self.zones(b"ibag", b"igen", self.u16(ip + 20) as usize, self.u16(ip + 42) as usize);
            for (ii, iz) in zones.iter().enumerate() {
                let Some(&si) = iz.get(&53) else { if ii == 0 { ig = iz.clone(); } continue }; let range = |k: u16| { let f = |m: &HashMap<u16, u16>| m.get(&k).map(|v| ((v & 255) as u8, (v >> 8) as u8)); let (a, b) = f(iz).or(f(&ig)).unwrap_or((0, 127)); let (c, d) = f(&z).or(f(&pg)).unwrap_or((0, 127)); (a.max(c), b.min(d)) };
                let (lo, hi) = range(43); let (vlo, vhi) = range(44); if lo > hi || vlo > vhi { continue; } let raw = |k: u16| iz.get(&k).or(ig.get(&k)).copied(); let sum = |k: u16, d: f32| raw(k).map_or(d, i16_) + z.get(&k).or(pg.get(&k)).copied().map_or(0.0, i16_);
                let si = si as usize; if si * 46 + 46 > sn { continue; } let h = sh + si * 46; let (a, b, la, lb, sr) = (self.u32(h + 20) as usize, self.u32(h + 24) as usize, self.u32(h + 28) as usize, self.u32(h + 32) as usize, self.u32(h + 36)); let ty = self.u16(h + 44); if b <= a || b * 2 > sl || ty & 0x8000 != 0 { continue; }
                // A right half is folded into its left one if both cover the same notes.
                let mate = self.u16(h + 42) as usize; let same = |o: &HashMap<u16, u16>| o.get(&53) == Some(&(mate as u16)) && o.get(&43) == iz.get(&43) && o.get(&44) == iz.get(&44); let pair = matches!(ty, 2 | 4) && mate != si && zones.iter().any(same); if ty == 2 && pair { continue; }
                let key=(si,pair.then_some(mate));
                if !have.contains_key(&key){
                    if let Some(g)=guard{let mut frames=b-a;if pair&&mate*46+46<=sn{let m=sh+mate*46;let(c,d)=(self.u32(m+20)as usize,self.u32(m+24)as usize);if d>c&&d*2<=sl{frames=frames.max(d-c);}}g.reserve(frames.saturating_mul(12))?;}
                }
                let mk = have.entry(key).or_insert_with(|| { let rd = |a: usize, b: usize| (a..b).map(|i| self.u16(sm + i * 2) as i16 as f32 / 32768.0).collect::<Vec<f32>>(); let l = rd(a, b); let r = if pair { let m = sh + mate * 46; let (c, d) = (self.u32(m + 20) as usize, self.u32(m + 24) as usize); if d * 2 <= sl && d > c { let mut r = rd(c, d); r.resize(l.len(), 0.0); r } else { vec![] } } else { vec![] }; let mut s = Sample { sr: sr as f32, l, r, ..Default::default() }; s.pack(); Arc::new(s) }).clone();
                let mode = raw(54).unwrap_or(0) & 3; let lp = (mode == 1 || mode == 3).then(|| (la.saturating_sub(a) as u32, lb.saturating_sub(a) as u32)).filter(|l| l.1 > l.0 + 4 && l.1 as usize <= mk.len()); let orig = self.b[h + 40]; let corr = self.b[h + 41] as i8 as f32; let root = raw(58).filter(|r| *r < 128).map_or(if orig < 128 { orig as f32 } else { 60.0 }, |r| r as f32);
                set.regions.push(Region { lo, hi, vlo, vhi, root: root - sum(51, 0.0) - (sum(52, 0.0) + corr) / 100.0, gain: -sum(48, 0.0) * 0.04 + if pair { 3.0 } else { 0.0 }, pan: if pair { 0.0 } else { (sum(17, 0.0) / 500.0).clamp(-1.0, 1.0) }, turn: 0, turns: 1, start: 0, end: mk.len() as u32, lp, env: Adsr { a: tc(sum(34, -12000.0)), h: tc(sum(35, -12000.0)), d: tc(sum(36, -12000.0)).max(0.005) * 0.6, s: dsp::util::gain(-sum(37, 0.0) * 0.1), r: tc(sum(38, -12000.0)).max(0.02) * 0.6 }, choke: raw(57).unwrap_or(0).min(255) as u8, track: raw(56).map_or(1.0, |v| v as f32 / 100.0), release: false, cut: { let c = sum(8, 13500.0); if c < 13000.0 { 8.176 * tc(c) } else { 0.0 } }, sample: mk });
            } }
        if set.regions.is_empty() { return Err("no sounds found".into()); } set.index(); Ok(set)
    }
}

/// What a device asks for: the name as written in the song.
#[derive(Clone, PartialEq, Eq, Hash, Debug)] pub enum Ask { Sample(String), /// Stretched: name, thousandths of the ratio times 1000, hundredths of a semitone, backwards, tempo it then has (hundredths).
    Fit(String, u64, i32, bool, u32), Set(String) }
#[derive(Clone)] pub enum Got { Sample(Arc<Sample>), Set(Arc<Set>), Failed(String) }
/// Reads files on threads of its own and remembers them.
/// Optional media confinement for headless automation. Desktop projects retain their existing behavior.
#[derive(Clone)]
pub struct MediaGuard {
    pub check: Arc<dyn Fn(&Path) -> Result<PathBuf, String> + Send + Sync>,
    pub max_seconds: u32,
    pub errors: Arc<Mutex<Vec<String>>>,
    pub decoded_bytes: Arc<std::sync::atomic::AtomicUsize>,
    pub decoded_limit: usize,
}
impl MediaGuard {
    fn check(&self, p: &Path) -> Result<PathBuf, String> { (self.check)(p) }
    fn remaining(&self)->usize{self.decoded_limit.saturating_sub(self.decoded_bytes.load(std::sync::atomic::Ordering::Relaxed))}
    fn reserve(&self,n:usize)->Result<(),String>{use std::sync::atomic::Ordering;self.decoded_bytes.fetch_update(Ordering::Relaxed,Ordering::Relaxed,|used|used.checked_add(n).filter(|v|*v<=self.decoded_limit)).map(|_|()).map_err(|_|format!("Decoded media exceeds {} MiB render budget; shorten/split assets or increase --max-decoded-mib",self.decoded_limit/(1024*1024)))}
    fn read(&self, p: &Path) -> Result<Sample, String> { let sample=read_inner(&self.check(p)?,Some(self.max_seconds),self.remaining())?;self.reserve((sample.l.capacity()+sample.r.capacity())*4)?;Ok(sample) }
    fn error(&self, e: &str) { let mut es = self.errors.lock().unwrap(); if es.len() < 64 && !es.iter().any(|x|x==e) { es.push(e.to_owned()); } }
}
// A media name is scoped to the root it was written against. In particular,
// two projects may both contain "./Audio/voice.wav" but mean different files.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct MediaKey { ask: Ask, base: Option<PathBuf> }
impl Ask {
    pub(crate) fn name(&self) -> &str { match self { Ask::Sample(n) | Ask::Fit(n, ..) | Ask::Set(n) => n } }
    fn base<'a>(&self, roots: &'a Roots) -> Option<&'a Path> {
        let n = self.name();
        if n.starts_with("./") { roots.song.as_deref() }
        else if n.starts_with("@/") { Some(&roots.library) }
        else { None }
    }
}
impl MediaKey {
    fn new(ask: &Ask, roots: &Roots) -> Self { Self { ask: ask.clone(), base: ask.base(roots).map(Path::to_path_buf) } }
    fn current(&self, roots: &Roots) -> bool { self.base.as_deref() == self.ask.base(roots) }
}
pub type MediaCache = HashMap<MediaKey, Got>;
struct FileJob { key: MediaKey, roots: Roots }
pub struct Store {
    pub roots: Roots,
    have: Arc<Mutex<MediaCache>>,
    tx: mpsc::Sender<FileJob>,
    rx: mpsc::Receiver<(MediaKey, Got)>,
    wait: std::collections::HashSet<MediaKey>,
    failed: HashMap<MediaKey, (Got, std::time::Instant)>,
    guard: Option<MediaGuard>,
}
fn fetch(a: &Ask, roots: &Roots, have: &Mutex<MediaCache>, guard: Option<&MediaGuard>) -> Got {
    let key = MediaKey::new(a, roots);
    if let Some(g) = have.lock().unwrap().get(&key) { return g.clone(); }
    let read_file = |p: &Path| match guard { Some(g) => g.read(p), None => read(p) };
    let g = if a.name().starts_with("./") && roots.song.is_none() {
        Got::Failed("Project-relative media has no project folder".into())
    } else { match a {
        Ask::Sample(n) => match read_file(&roots.find(n)) { Ok(s) => Got::Sample(Arc::new(s)), Err(e) => Got::Failed(e) },
        Ask::Fit(n, ratio, semis, rev, tempo) => match fetch(&Ask::Sample(n.clone()), roots, have, guard) { Got::Sample(s) => {
            let ratio_f = *ratio as f64 / 1e6;
            if guard.is_some_and(|g| ratio_f <= 0.0 || s.len() as f64 * ratio_f > s.sr as f64 * g.max_seconds as f64) { Got::Failed("Time-stretched media exceeds configured duration limit".into()) } else {
            let wanted_tempo=(*tempo>0).then_some(*tempo as f32/100.0);
            if *ratio==1_000_000&&*semis==0&&!*rev&&(s.tempo==wanted_tempo||guard.is_some()){
                // Offline playback's AudioWay already stores tempo-follow behavior;
                // Sample.tempo is only metadata. Desktop paths keep their exact metadata.
                Got::Sample(s)
            }else{
                let bytes=((s.len()as f64*ratio_f).round()as usize).max(1).saturating_mul(8);
                if let Err(err)=guard.map_or(Ok(()),|g|g.reserve(bytes)){Got::Failed(err)}else{
                    let mut o=if *ratio==1_000_000&&*semis==0{(*s).clone()}else{stretch(&s,ratio_f,*semis as f32/100.0)};
                    if *rev{o.l.reverse();o.r.reverse();o.lp=None;}o.tempo=wanted_tempo;Got::Sample(Arc::new(o))
                }
            } }
        } g => g },
        Ask::Set(n) => {
            let r = if let Some((f, p)) = n.rsplit_once('#') {
                let (b, q) = p.split_once(':').unwrap_or(("0", p)); let path = roots.find(f);
                match guard { Some(g) => g.check(&path), None => Ok(path) }.and_then(|path|Sf2::open(&path)?.set_guarded(b.parse().unwrap_or(0),q.parse().unwrap_or(0),guard))
            } else {
                let cache: Mutex<HashMap<PathBuf, Arc<Sample>>> = Default::default();
                let get = |p: &Path| { if let Some(s) = cache.lock().unwrap().get(p) { return Ok(s.clone()); } let mut s = read_file(p)?; s.pack(); let s = Arc::new(s); cache.lock().unwrap().insert(p.to_path_buf(), s.clone()); Ok(s) };
                let path = roots.find(n);
                match guard { Some(g) => sfz_checked(&path, &get, &|p|g.check(p)), None => sfz(&path, &get) }
            }; match r { Ok(s) => Got::Set(Arc::new(s)), Err(e) => Got::Failed(e) }
        }
    } };
    if let Got::Failed(e) = &g { if let Some(check) = guard { check.error(e); } } else { have.lock().unwrap().insert(key, g.clone()); }
    g
}
impl Store {
    pub fn new(roots: Roots) -> Store { Self::new_guarded(roots, None) }
    pub fn new_guarded(roots: Roots, guard: Option<MediaGuard>) -> Store {
        let (tx, jobs) = mpsc::channel::<FileJob>(); let (out, rx) = mpsc::channel(); let have: Arc<Mutex<MediaCache>> = Default::default(); let jobs = Arc::new(Mutex::new(jobs));
        for i in 0..3 {
            let (j, o, h, g) = (jobs.clone(), out.clone(), have.clone(), guard.clone());
            thread::Builder::new().name(format!("files {i}")).spawn(move || loop {
                let FileJob { key, roots } = match j.lock().unwrap().recv() { Ok(a) => a, Err(_) => return };
                // A worker may start before any song opens; only the root at
                // request time is valid for this job, never its startup root.
                let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fetch(&key.ask, &roots, &h, g.as_ref()))).unwrap_or(Got::Failed("could not read it".into()));
                if let (Some(g), Got::Failed(e)) = (&g, &got) { g.error(e); }
                if o.send((key, got)).is_err() { return; }
            }).unwrap();
        }
        Store { roots, have, tx, rx, wait: Default::default(), failed: Default::default(), guard }
    }
    /// Switch projects without carrying the previous project's relative media
    /// into the new one. Absolute and library media remain reusable.
    pub fn set_song_root(&mut self, song: Option<PathBuf>) -> bool {
        if self.roots.song == song { return false; }
        self.roots.song = song;
        self.prune_scopes();
        true
    }
    fn prune_scopes(&mut self) {
        let roots = &self.roots;
        self.have.lock().unwrap().retain(|k, _| k.current(roots));
        self.wait.retain(|k| k.current(roots));
        self.failed.retain(|k, _| k.current(roots));
    }
    /// What is there already, else ask for it with the current root snapshot.
    pub fn get(&mut self, a: &Ask) -> Option<Got> {
        let key = MediaKey::new(a, &self.roots);
        if let Some(g) = self.have.lock().unwrap().get(&key) { return Some(g.clone()); }
        // Do not schedule missing-file reads every UI frame, but allow them to
        // be retried (for example after the file has been restored).
        if let Some((g, at)) = self.failed.get(&key) && at.elapsed() < std::time::Duration::from_secs(1) { return Some(g.clone()); }
        self.failed.remove(&key);
        if self.wait.insert(key.clone()) && self.tx.send(FileJob { key: key.clone(), roots: self.roots.clone() }).is_err() {
            self.wait.remove(&key);
            return Some(Got::Failed("could not read it".into()));
        }
        None
    }
    pub fn now(&self, a: &Ask) -> Got { fetch(a, &self.roots, &self.have, self.guard.as_ref()) }
    pub fn news(&mut self) -> Vec<(Ask, Got)> {
        let mut ready = vec![];
        let mut stale = false;
        for (key, got) in self.rx.try_iter() {
            self.wait.remove(&key);
            if !key.current(&self.roots) { stale = true; continue; }
            if matches!(&got, Got::Failed(_)) {
                // Bound errors even in a project with a large number of absent files.
                if self.failed.len() >= 256 {
                    self.failed.retain(|_, (_, at)| at.elapsed() < std::time::Duration::from_secs(1));
                    if self.failed.len() >= 256 { self.failed.clear(); }
                }
                self.failed.insert(key.clone(), (got.clone(), std::time::Instant::now()));
            }
            else { self.failed.remove(&key); }
            ready.push((key.ask, got));
        }
        // A prior project's in-flight fit may have cached both its source and
        // fitted PCM after the root changed. Drop them off the sound thread.
        if stale { self.prune_scopes(); }
        ready
    }
    pub fn waiting(&self) -> usize { self.wait.len() }
    /// Lets go of what nobody holds any more.
    pub fn tidy(&mut self, keep: impl Fn(&Ask) -> bool) { self.have.lock().unwrap().retain(|k, _| k.current(&self.roots) && keep(&k.ask)); }
    pub fn put(&self, a: Ask, g: Got) { self.have.lock().unwrap().insert(MediaKey::new(&a, &self.roots), g); }
    pub fn sharing(&self) -> Arc<Mutex<MediaCache>> { self.have.clone() }

}
