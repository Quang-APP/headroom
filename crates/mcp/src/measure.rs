//! Exact packet/block analysis with constant working buffers. No complete decoded asset needed.
use crate::edit::Result;
use dsp::filter::*;
use serde_json::{Value,json};
use std::path::Path;

pub struct Waveform { hop:usize, in_bin:usize, bins:Vec<[f32;2]>, min:f32, max:f32, overflow:bool }
impl Waveform {
    pub fn new(frames:usize)->Self {Self{hop:frames.div_ceil(64).max(1),in_bin:0,bins:Vec::with_capacity(64),min:0.,max:0.,overflow:false}}
    pub fn pair(&mut self,a:f32,b:f32){if self.bins.len()==64{self.overflow=true;return;}self.min=self.min.min(a).min(b);self.max=self.max.max(a).max(b);self.in_bin+=1;if self.in_bin==self.hop{self.bins.push([self.min,self.max]);self.min=0.;self.max=0.;self.in_bin=0;}}
    pub fn correct(&self,frames:usize)->bool{!self.overflow&&self.hop==frames.div_ceil(64).max(1)}
    pub fn finish(mut self)->Vec<[f32;2]>{if self.in_bin>0{self.bins.push([self.min,self.max]);}self.bins}
}
pub struct Meter {
    sr:u32, frames:usize, energy:f64, el:f64, er:f64, xy:f64, clipped:usize, nonfinite:usize, peak:f32,
    hs:Bq,hp:Bq,st:[[BqS;2];2], hop:usize,in_block:usize, block:f64,z:Vec<f64>,
}
impl Meter {
    pub fn new(sr:u32)->Self {
        let (hs,hp)=(Bq::new(Shape::HighShelf,1681.97,0.7071,4.0,sr as f32),Bq::new(Shape::LowCut,38.13,0.5003,0.0,sr as f32));
        Self{sr,frames:0,energy:0.,el:0.,er:0.,xy:0.,clipped:0,nonfinite:0,peak:0.,hs,hp,st:[[BqS::default();2];2],hop:(sr as f32*0.1)as usize,in_block:0,block:0.,z:Vec::new()}
    }
    pub fn pair(&mut self,a:f32,b:f32) {
        self.frames+=1;self.peak=self.peak.max(a.abs()).max(b.abs());
        let (x,y)=(a as f64,b as f64);
        if x.is_finite()&&y.is_finite(){self.el+=x*x;self.er+=y*y;self.xy+=x*y;self.energy+=x*x+y*y;if x.abs()>1.||y.abs()>1.{self.clipped+=1;}}
        else{self.nonfinite+=1;}
        // Same BS.1770 block/gate calculation and filter order as engine::render::loudness.
        if self.hop>0 {
            for (c,x) in [a,b].into_iter().enumerate(){let y=self.st[c][0].run(&self.hs,x);let y=self.st[c][1].run(&self.hp,y);self.block+=(y*y)as f64;}
            self.in_block+=1;if self.in_block==self.hop{self.z.push(self.block/self.hop as f64);self.in_block=0;self.block=0.;}
        }
    }
    pub fn finish(self, waveform:Vec<[f32;2]>)->Value{
        let b:Vec<f64>=self.z.windows(4).map(|w| w.iter().sum::<f64>()/4.).collect();
        let lk=|e:f64|-0.691+10.*e.max(1e-12).log10();
        let g:Vec<f64>=b.iter().copied().filter(|e|lk(*e)>-70.).collect();
        let lufs=if g.is_empty(){-70.}else{let m=lk(g.iter().sum::<f64>()/g.len()as f64)-10.;let gated:Vec<f64>=g.into_iter().filter(|e|lk(*e)>m).collect();lk(gated.iter().sum::<f64>()/gated.len()as f64)as f32};
        let peak=dsp::util::db(self.peak);
        let db=|x:f64|20.*x.max(1e-9).log10();let rms=db((self.energy/(self.frames.max(1)*2)as f64).sqrt());
        let corr=if self.el>0.&&self.er>0.{(self.xy/(self.el*self.er).sqrt()).clamp(-1.,1.)}else{0.};
        json!({"frames":self.frames,"duration_seconds":self.frames as f64/self.sr as f64,"sample_rate":self.sr,"integrated_lufs":lufs,"sample_peak_dbfs":peak,"rms_dbfs":rms,"crest_factor_db":peak as f64-rms,"over_full_scale_frames":self.clipped,"nonfinite_frames":self.nonfinite,"stereo_correlation":corr,"waveform_min_max":waveform,"silent":self.energy<1e-12,"note":"Peak is sample peak, not oversampled true peak. Integer/codec exports can clip when frames exceed full scale."})
    }
}
#[cfg(test)]
pub fn full(l:&[f32],r:&[f32],sr:u32)->Value{
    let mut m=Meter::new(sr);let mut w=Waveform::new(l.len().min(r.len()));
    for (&a,&b) in l.iter().zip(r){m.pair(a,b);w.pair(a,b);}m.finish(w.finish())
}
pub fn asset(path:&Path,max_seconds:u32)->Result<(Value,engine::files::AudioInfo)>{
    let mut meter=None;let mut waveform=None;
    let info=engine::files::scan_bounded(path,max_seconds,|samples,ch,sr,hint|{
        let m=meter.get_or_insert_with(||Meter::new(sr));
        // WAV and many PCM/FLAC inputs provide exact frames. If a gapless or
        // compressed stream differs, only the waveform needs a second scan.
        if waveform.is_none() && m.frames==0 {waveform=hint.and_then(|n|usize::try_from(n).ok()).filter(|n|*n>0 && *n<=sr as usize*max_seconds as usize).map(Waveform::new);}
        for f in samples.chunks_exact(ch){let(a,b)=(f[0],if ch>1{f[1]}else{f[0]});m.pair(a,b);if let Some(w)=&mut waveform{w.pair(a,b);}}
        Ok(())
    })?;
    let w=match waveform{Some(w) if w.correct(info.frames)=>w,_=>{
        let mut w=Waveform::new(info.frames);
        let second=engine::files::scan_bounded(path,max_seconds,|samples,ch,_,_|{for f in samples.chunks_exact(ch){w.pair(f[0],if ch>1{f[1]}else{f[0]});}Ok(())})?;
        if second.frames!=info.frames||second.sr!=info.sr||second.stereo!=info.stereo{return Err("Audio changed during inspection; retry".into());}
        w
    }};
    Ok((meter.ok_or("empty")?.finish(w.finish()),info))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn exact_native_loudness_and_waveform(){
        let sr=44100;let l:Vec<f32>=(0..sr as usize*2+17).map(|i|(i as f32*0.108).sin()*0.2).collect();
        let r:Vec<_>=l.iter().map(|v|v*0.5).collect();let expected=engine::render::loudness(&l,&r,sr as f32);let got=full(&l,&r,sr);
        assert_eq!(got["integrated_lufs"].as_f64().unwrap()as f32,expected.0);assert_eq!(got["sample_peak_dbfs"].as_f64().unwrap()as f32,expected.1);
        let hop=l.len().div_ceil(64); let w:Vec<_>=l.chunks(hop).zip(r.chunks(hop)).map(|(a,b)|a.iter().zip(b).fold([0f32,0f32],|m,(&x,&y)|[m[0].min(x).min(y),m[1].max(x).max(y)])).collect();assert_eq!(got["waveform_min_max"],json!(w));
    }
}

/// Temporary, private PCM spool only for exact 64-bin waveform boundaries, whose
/// final frame count is not knowable until tempo automation/echo tails end.
/// Unlink immediately where supported; never leave an analysis output file.
pub struct Spool {
    file:Option<std::io::BufWriter<std::fs::File>>,
    path:Option<std::path::PathBuf>,
    meter:Meter,
    preview_l:Vec<f32>,preview_r:Vec<f32>,preview_limit:usize,
}
impl Drop for Spool {
    fn drop(&mut self){drop(self.file.take());if let Some(p)=self.path.take(){let _=std::fs::remove_file(p);}}
}
impl Spool {
    pub fn new(sr:u32,preview:bool)->Result<Self>{
        use std::sync::atomic::{AtomicU64,Ordering};static SEQ:AtomicU64=AtomicU64::new(0);
        let dir=std::env::temp_dir();
        for _ in 0..16{
            let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
            let path=dir.join(format!(".headroom-analysis-{}-{stamp}-{}",std::process::id(),SEQ.fetch_add(1,Ordering::Relaxed)));
            let mut opts=std::fs::OpenOptions::new();opts.read(true).write(true).create_new(true);
            #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
            #[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;opts.access_mode(0x80000000|0x40000000|0x00010000).share_mode(0).custom_flags(0x04000000);}
            match opts.open(&path){
                Ok(file)=>{
                    let keep=if std::fs::remove_file(&path).is_ok(){None}else{Some(path)};
                    return Ok(Self{file:Some(std::io::BufWriter::with_capacity(64*1024,file)),path:keep,meter:Meter::new(sr),preview_l:vec![],preview_r:vec![],preview_limit:if preview{sr as usize*4}else{0}});
                }
                Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,
                Err(e)=>return Err(format!("Cannot create private analysis buffer: {e}")),
            }
        }
        Err("Cannot allocate private analysis buffer".into())
    }
    pub fn block(&mut self,l:&[f32],r:&[f32])->Result<()>{
        use std::io::Write;
        let mut bytes=[0u8;128*8];
        for (&a,&b) in l.iter().zip(r){self.meter.pair(a,b);if self.preview_l.len()<self.preview_limit{self.preview_l.push(a);self.preview_r.push(b);}}
        for (a,b) in l.chunks(128).zip(r.chunks(128)){
            for (i,(&x,&y)) in a.iter().zip(b).enumerate(){bytes[i*8..i*8+4].copy_from_slice(&x.to_le_bytes());bytes[i*8+4..i*8+8].copy_from_slice(&y.to_le_bytes());}
            self.file.as_mut().unwrap().write_all(&bytes[..a.len()*8]).map_err(|e|format!("Cannot buffer analysis audio: {e}"))?;
        }
        Ok(())
    }
    pub fn finalize(mut self,cancel:&std::sync::atomic::AtomicBool)->Result<(Value,Vec<f32>,Vec<f32>)>{
        use std::io::{Write,Read,Seek,SeekFrom};
        self.file.as_mut().unwrap().flush().map_err(|e|e.to_string())?;
        let f=self.file.as_mut().unwrap().get_mut();f.seek(SeekFrom::Start(0)).map_err(|e|e.to_string())?;
        let mut w=Waveform::new(self.meter.frames);let mut bytes=[0u8;64*1024];let mut remain=self.meter.frames;
        while remain>0{if cancel.load(std::sync::atomic::Ordering::Relaxed){return Err("Render cancelled".into());}let n=remain.min(bytes.len()/8);f.read_exact(&mut bytes[..n*8]).map_err(|e|e.to_string())?;for v in bytes[..n*8].chunks_exact(8){w.pair(f32::from_le_bytes(v[..4].try_into().unwrap()),f32::from_le_bytes(v[4..].try_into().unwrap()));}remain-=n;}
        if self.meter.nonfinite>0{return Err("Native render produced non-finite audio; inspect device and routing settings".into());}
        let fresh=Meter::new(self.meter.sr);let meter=std::mem::replace(&mut self.meter,fresh);
        let l=std::mem::take(&mut self.preview_l);let r=std::mem::take(&mut self.preview_r);
        Ok((meter.finish(w.finish()),l,r))
    }
}
