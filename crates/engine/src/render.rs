//! Sound without a sound card: for writing files.
use crate::{build::*, files::Roots, seq::Mode};
use song::*;
use std::sync::Arc;
pub struct Out { pub l: Vec<f32>, pub r: Vec<f32>, pub sr: u32 }
#[derive(Clone)] pub struct Want { pub sr: u32, pub mode: Mode, /// Part of the song in ticks.
    pub part: Option<(i64, i64)>, /// Seconds to let echoes ring out.
    pub tail: f32, /// Only this mixer track.
    pub only: Option<Id> }
impl Default for Want { fn default() -> Self { Want { sr: 48000, mode: Mode::Song, part: None, tail: 6.0, only: None } } }
/// Plays the whole song as fast as it can. `tell` hears how far it is and may stop it.
pub fn render(s: &Song, w: &Want, roots: Roots, host: Arc<dyn Host>, tell: &mut dyn FnMut(f32) -> bool) -> Option<Out> {
    render_limited(s, w, roots, host, usize::MAX, None, tell)
}
/// Like render, but aborts before collecting more than max_frames (used by untrusted MCP requests).
pub fn render_limited(s: &Song, w: &Want, roots: Roots, host: Arc<dyn Host>, max_frames: usize, guard: Option<crate::files::MediaGuard>, tell: &mut dyn FnMut(f32) -> bool) -> Option<Out> {
    let mut o=Out{l:vec![],r:vec![],sr:w.sr};
    // A nominal reservation avoids the power-of-two capacity jump for long PCM
    // exports. The actual frame limit still handles tempo automation and tails.
    if max_frames!=usize::MAX {
        let (a,b)=w.part.unwrap_or((0,match w.mode{Mode::Song=>s.len(),Mode::Pattern(p)=>s.pattern(p).map_or(0,|p|p.len(s.bar()))}));
        let seconds=(b-a).max(0)as f64/PPQ as f64*60./s.tempo as f64+w.tail as f64;
        if seconds.is_finite(){let n=((seconds*w.sr as f64).ceil()as usize).saturating_add(128).min(max_frames);o.l.try_reserve_exact(n).ok()?;o.r.try_reserve_exact(n).ok()?;}
    }
    render_raw(s,w,roots,host,max_frames,guard,tell,&mut|l,r| {o.l.extend_from_slice(l);o.r.extend_from_slice(r);true}).ok()?;
    let m=o.l.len();let f=(w.sr as usize/50).min(m);for i in 0..f{let g=i as f32/f as f32;o.l[m-1-i]*=g;o.r[m-1-i]*=g;}
    Some(o)
}
/// Stream precisely the same samples as render_limited, including its final
/// 20-ms fade. Hold only that tail, not the whole stereo PCM in memory.
pub fn render_stream_limited(s:&Song,w:&Want,roots:Roots,host:Arc<dyn Host>,max_frames:usize,guard:Option<crate::files::MediaGuard>,tell:&mut dyn FnMut(f32)->bool,emit:&mut dyn FnMut(&[f32],&[f32])->bool)->Option<usize>{
    render_stream_checked(s,w,roots,host,max_frames,guard,tell,emit).ok()
}
/// Checked streaming render for editor, CLI and MCP publication.
pub fn render_stream_checked(s:&Song,w:&Want,roots:Roots,host:Arc<dyn Host>,max_frames:usize,guard:Option<crate::files::MediaGuard>,tell:&mut dyn FnMut(f32)->bool,emit:&mut dyn FnMut(&[f32],&[f32])->bool)->Result<usize,String>{
    use std::collections::VecDeque;
    let fade=w.sr as usize/50;
    let mut pending=VecDeque::<(f32,f32)>::with_capacity(fade.saturating_add(128));
    let count=render_raw(s,w,roots,host,max_frames,guard,tell,&mut|l,r|{
        let mut old_l=[0f32;128];let mut old_r=[0f32;128];let mut n=0;
        for (&a,&b) in l.iter().zip(r){pending.push_back((a,b));if pending.len()>fade{let (x,y)=pending.pop_front().unwrap();old_l[n]=x;old_r[n]=y;n+=1;}}
        n==0||emit(&old_l[..n],&old_r[..n])
    })?;
    let f=pending.len();let mut end_l=[0f32;128];let mut end_r=[0f32;128];let mut n=0;
    for (i,(a,b)) in pending.into_iter().enumerate(){let g=(f-1-i)as f32/f as f32;end_l[n]=a*g;end_r[n]=b*g;n+=1;if n==128{if !emit(&end_l,&end_r){return Err("Output sink stopped".into());}n=0;}}
    if n>0&&!emit(&end_l[..n],&end_r[..n]){return Err("Output sink stopped".into());}
    Ok(count)
}
/// Shared native DSP block loop; output sinks decide how to retain/stream audio.
fn render_raw(s:&Song,w:&Want,roots:Roots,host:Arc<dyn Host>,max_frames:usize,guard:Option<crate::files::MediaGuard>,tell:&mut dyn FnMut(f32)->bool,emit:&mut dyn FnMut(&[f32],&[f32])->bool)->Result<usize,String>{
    if !tell(0.){return Err("stopped".into());}
    let mut s=s.clone();s.round=None;if let Some(t)=w.only{for x in &mut s.tracks{let on=x.id==t;if x.solo!=on{Arc::make_mut(x).solo=on;}}}
    let threads=std::thread::available_parallelism().map_or(2,|n|n.get()).saturating_sub(1).min(7);let threads=std::env::var("HEADROOM_THREADS").ok().and_then(|t|t.parse().ok()).unwrap_or(threads).min(7);
    let (mut e,mut c)=Engine::new_guarded(w.sr as f32,threads,roots,host,true,||{},guard.clone());
    c.offline=true;c.loop_song=false;e.sync(&s,w.mode);
    let check=|e:&Engine|->Result<(),String>{
        let mut issues=e.render_issues();
        if let Some(g)=&guard{issues.extend(g.errors.lock().unwrap().iter().cloned());}
        if issues.is_empty(){Ok(())}else{Err(format!("Cannot render every source: {}",issues.join("; ")))}
    };
    check(&e)?;
    let(a,b)=w.part.unwrap_or((0,match w.mode{Mode::Song=>s.len(),Mode::Pattern(p)=>s.pattern(p).map_or(0,|p|p.len(s.bar()))}));
    e.seek(a as f64);e.play(true);let(mut l,mut r)=([0f32;128],[0f32;128]);let mut frames=0usize;c.render(&mut l[..0],&mut r[..0],None);let mut skip=c.latency();let mut ended=false;let mut left=(w.tail*w.sr as f32)as usize;let mut n=0u32;
    loop{
        if frames.saturating_add(128)>max_frames{return Err("Render exceeded frame limit".into());}
        c.render(&mut l,&mut r,None);let k=skip.min(128);skip-=k;
        if !emit(&l[k..],&r[k..]){return Err("Output sink stopped".into());}frames+=128-k;
        if !ended&&c.shared.now()>=b as f64-1.{ended=true;e.play(false);left+=skip;}
        if ended{if left<128{break;}left-=128;if l.iter().chain(&r).all(|x|x.abs()<2e-5)&&c.latency()==0{break;}}
        n+=1;if n%256==0{e.tick();check(&e)?;if !tell(((c.shared.now()-a as f64)/(b-a).max(1)as f64).clamp(0.,1.)as f32){return Err("stopped".into());}}
    }
    check(&e)?;
    if !tell(1.){return Err("stopped".into());}
    Ok(frames)
}
/// Loudness as people hear it (ITU BS.1770), and the highest peak in dB.
pub struct LoudnessMeter{
    hs:dsp::filter::Bq,hp:dsp::filter::Bq,st:[[dsp::filter::BqS;2];2],
    hop:usize,in_block:usize,energy:f64,z:Vec<f64>,peak:f32,
}
impl LoudnessMeter{
    pub fn new(sr:f32)->Self{use dsp::filter::*;Self{hs:Bq::new(Shape::HighShelf,1681.97,0.7071,4.,sr),hp:Bq::new(Shape::LowCut,38.13,0.5003,0.,sr),st:[[BqS::default();2];2],hop:((sr*0.1)as usize).max(1),in_block:0,energy:0.,z:Vec::new(),peak:0.}}
    pub fn push(&mut self,l:&[f32],r:&[f32]){
        for (&l,&r) in l.iter().zip(r){
            for(c,x)in[l,r].into_iter().enumerate(){let y=self.st[c][0].run(&self.hs,x);let y=self.st[c][1].run(&self.hp,y);self.energy+=(y*y)as f64;self.peak=self.peak.max(x.abs());}
            self.in_block+=1;if self.in_block==self.hop{self.z.push(self.energy/self.hop as f64);self.in_block=0;self.energy=0.;}
        }
    }
    pub fn finish(self)->(f32,f32){
        let b:Vec<f64>=self.z.windows(4).map(|w|w.iter().sum::<f64>()/4.).collect();let lk=|e:f64|-0.691+10.*e.max(1e-12).log10();
        let g:Vec<f64>=b.iter().copied().filter(|e|lk(*e)>-70.).collect();
        if g.is_empty(){return(-70.,dsp::util::db(self.peak));}let m=lk(g.iter().sum::<f64>()/g.len()as f64)-10.;let g:Vec<f64>=g.into_iter().filter(|e|lk(*e)>m).collect();
        (lk(g.iter().sum::<f64>()/g.len()as f64)as f32,dsp::util::db(self.peak))
    }
}
pub fn loudness(l:&[f32],r:&[f32],sr:f32)->(f32,f32){let mut meter=LoudnessMeter::new(sr);meter.push(l,r);meter.finish()}
