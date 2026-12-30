//! Incremental audio file encoders. All retained PCM is bounded by codec
//! block size. A private same-filesystem stage is published only on success.
use crate::files::Kind;
use dsp::util::Rng;
use flacenc::{bitsink::ByteSink, component::{BitRepr,StreamInfo}, error::{Verified,Verify}, source::{Context,Fill,FrameBuf}};
use mp3lame_encoder::{Bitrate, Builder, DualPcm, FlushGap, Quality};
use std::{fs::{self,File,OpenOptions}, io::{BufWriter,Seek,SeekFrom,Write}, path::{Path,PathBuf}, sync::atomic::{AtomicU64,Ordering}};
type Writer=BufWriter<File>;
type Result<T>=std::result::Result<T,String>;
fn err(e:impl std::fmt::Display)->String{e.to_string()}
fn codec(e:impl std::fmt::Debug)->String{format!("{e:?}")}
static NEXT:AtomicU64=AtomicU64::new(0);

struct Stage{dir:PathBuf,path:PathBuf}
impl Stage{
    fn new(target:&Path,kind:Kind)->Result<Self>{
        let parent=target.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        for _ in 0..128{
            let n=NEXT.fetch_add(1,Ordering::Relaxed);
            let dir=parent.join(format!(".headroom-audio-{}-{n}",std::process::id()));
            match fs::create_dir(&dir){
                Ok(())=>{
                    let stage=Self{path:dir.join(format!("audio.{}",kind.ext())),dir};
                    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;fs::set_permissions(&stage.dir,fs::Permissions::from_mode(0o700)).map_err(err)?;}
                    return Ok(stage);
                }
                Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,
                Err(e)=>return Err(err(e)),
            }
        }
        Err("Cannot create audio export stage".into())
    }
}
impl Drop for Stage{fn drop(&mut self){let _=fs::remove_dir_all(&self.dir);}}

struct Flac{
    file:Writer,config:Verified<flacenc::config::Encoder>,info:StreamInfo,
    context:Context,buffer:FrameBuf,pcm:Vec<i32>,sink:ByteSink,
    min:usize,max:usize,number:usize
}
impl Flac{
    fn new(mut file:Writer,sr:u32)->Result<Self>{
        let config=flacenc::config::Encoder::default().into_verified().map_err(codec)?;
        let size=config.block_size;
        let mut info=StreamInfo::new(sr as usize,2,24).map_err(codec)?;
        info.set_block_sizes(size,size).map_err(codec)?;
        info.set_frame_sizes(0,0).map_err(codec)?;
        file.write_all(b"fLaC\x80\x00\x00\x22").map_err(err)?;
        file.write_all(&[0;34]).map_err(err)?;
        Ok(Self{file,config,info,context:Context::new(24,2),buffer:FrameBuf::with_size(2,size).map_err(codec)?,pcm:Vec::with_capacity(size*2),sink:ByteSink::new(),min:usize::MAX,max:0,number:0})
    }
    fn write(&mut self,l:&[f32],r:&[f32])->Result<()>{
        for (&l,&r) in l.iter().zip(r){
            for x in [l,r]{self.pcm.push((x.clamp(-1.,1.)*8388607.).round() as i32);}
            if self.pcm.len()==self.config.block_size*2{self.flush_frame()?;}
        }Ok(())
    }
    fn flush_frame(&mut self)->Result<()>{
        if self.pcm.is_empty(){return Ok(());}
        self.buffer.fill_interleaved(&self.pcm).map_err(codec)?;
        self.context.fill_interleaved(&self.pcm).map_err(codec)?;
        let frame=flacenc::encode_fixed_size_frame(&self.config,&self.buffer,self.number,&self.info).map_err(codec)?;
        self.sink.clear();frame.write(&mut self.sink).map_err(codec)?;
        let data=self.sink.as_slice();self.file.write_all(data).map_err(err)?;
        self.min=self.min.min(data.len());self.max=self.max.max(data.len());self.number+=1;
        self.pcm.clear();Ok(())
    }
    fn finish(mut self)->Result<Writer>{
        self.flush_frame()?;
        self.info.set_total_samples(self.context.total_samples());
        self.info.set_md5_digest(&self.context.md5_digest());
        self.info.set_frame_sizes(if self.number==0{0}else{self.min},self.max).map_err(codec)?;
        self.sink.clear();self.info.write(&mut self.sink).map_err(codec)?;
        self.file.seek(SeekFrom::Start(8)).map_err(err)?;
        self.file.write_all(self.sink.as_slice()).map_err(err)?;
        Ok(self.file)
    }
}
enum Codec{
    Wav(Writer,Kind,u32,Rng),Flac(Box<Flac>),
    Ogg(vorbis_rs::VorbisEncoder<Writer>),
    Mp3(Writer,mp3lame_encoder::Encoder,Vec<u8>),
}
pub struct AudioWriter{stage:Stage,target:PathBuf,codec:Option<Codec>,frames:usize}
impl AudioWriter{
    pub fn new(target:&Path,sr:u32,kind:Kind)->Result<Self>{
        if sr==0{return Err("Invalid sample rate".into());}if kind==Kind::Mp3&&sr>48000{return Err("MP3 supports sample rates up to 48 kHz; choose WAV, FLAC or OGG for a higher rate".into());}
        let stage=Stage::new(target,kind)?;
        let file=BufWriter::new(OpenOptions::new().write(true).read(true).create_new(true).open(&stage.path).map_err(err)?);
        let codec=match kind{
            Kind::Wav16|Kind::Wav24|Kind::Wav32=>{let mut f=file;f.write_all(&[0;44]).map_err(err)?;Codec::Wav(f,kind,sr,Rng::new(77))}
            Kind::Flac=>Codec::Flac(Box::new(Flac::new(file,sr)?)),
            Kind::Ogg=>{
                use std::num::{NonZeroU32,NonZeroU8};
                let mut b=vorbis_rs::VorbisEncoderBuilder::new(NonZeroU32::new(sr).ok_or("rate")?,NonZeroU8::new(2).unwrap(),file).map_err(err)?;
                b.bitrate_management_strategy(vorbis_rs::VorbisBitrateManagementStrategy::QualityVbr{target_quality:0.7});
                Codec::Ogg(b.build().map_err(err)?)
            }
            Kind::Mp3=>{
                let mut b=Builder::new().ok_or("mp3")?;
                b.set_num_channels(2).map_err(codec)?;b.set_sample_rate(sr).map_err(codec)?;b.set_brate(Bitrate::Kbps320).map_err(codec)?;b.set_quality(Quality::Best).map_err(codec)?;b.set_to_write_vbr_tag(true).map_err(codec)?;
                Codec::Mp3(file,b.build().map_err(codec)?,Vec::with_capacity(mp3lame_encoder::max_required_buffer_size(2048)+8192))
            }
        };
        Ok(Self{stage,target:target.into(),codec:Some(codec),frames:0})
    }
    pub fn block(&mut self,l:&[f32],r:&[f32])->Result<()>{
        if l.len()!=r.len()||l.iter().chain(r).any(|v|!v.is_finite()){return Err("Invalid PCM block".into());}
        let frames=self.frames.checked_add(l.len()).ok_or("Audio frame count overflow")?;
        match self.codec.as_mut().ok_or("Encoder was finished")?{
            Codec::Wav(f,kind,_,rng)=>{
                let bytes=wav_bytes(*kind) as usize;
                if frames.checked_mul(2*bytes).is_none_or(|n|n>u32::MAX as usize-36){return Err("WAV exceeds 4 GiB; export FLAC or split the range".into());}
                for (&l,&r) in l.iter().zip(r){for x in [l,r]{
                    match kind{
                        Kind::Wav16=>{let v=((x.clamp(-1.,1.)*32767.+rng.unit()-rng.unit()).round()).clamp(-32768.,32767.) as i16;f.write_all(&v.to_le_bytes())}
                        Kind::Wav24=>f.write_all(&((x.clamp(-1.,1.)*8388607.).round() as i32).to_le_bytes()[..3]),
                        _=>f.write_all(&x.to_le_bytes()),
                    }.map_err(err)?;
                }}
            }
            Codec::Flac(f)=>f.write(l,r)?,
            Codec::Ogg(enc)=>for (a,b) in l.chunks(2048).zip(r.chunks(2048)){enc.encode_audio_block([a,b]).map_err(err)?;},
            Codec::Mp3(f,enc,buf)=>for (a,b) in l.chunks(2048).zip(r.chunks(2048)){
                buf.clear();let n=enc.encode(DualPcm{left:a,right:b},buf.spare_capacity_mut()).map_err(codec)?;
                unsafe{buf.set_len(n)};f.write_all(buf).map_err(err)?;
            },
        }
        self.frames=frames;Ok(())
    }
    pub fn finish(self,replace:bool)->Result<()>{self.finish_checked(replace,||true)}
    pub fn finish_checked(mut self,replace:bool,can_publish:impl FnOnce()->bool)->Result<()>{
        let mut file=match self.codec.take().ok_or("Encoder was finished")?{
            Codec::Wav(mut f,kind,sr,_)=>{
                let by=wav_bytes(kind);let data=(self.frames*2*by as usize)as u32;
                let mut h=Vec::with_capacity(44);h.extend(b"RIFF");h.extend((36+data).to_le_bytes());h.extend(b"WAVEfmt ");h.extend(16u32.to_le_bytes());h.extend(if kind==Kind::Wav32{3u16}else{1}.to_le_bytes());h.extend(2u16.to_le_bytes());h.extend(sr.to_le_bytes());h.extend((sr*2*by).to_le_bytes());h.extend((2*by as u16).to_le_bytes());h.extend((by as u16*8).to_le_bytes());h.extend(b"data");h.extend(data.to_le_bytes());f.seek(SeekFrom::Start(0)).map_err(err)?;f.write_all(&h).map_err(err)?;f
            }
            Codec::Flac(f)=>f.finish()?,
            Codec::Ogg(enc)=>enc.finish().map_err(err)?,
            Codec::Mp3(mut f,mut enc,mut buf)=>{
                buf.clear();let n=enc.flush::<FlushGap>(buf.spare_capacity_mut()).map_err(codec)?;unsafe{buf.set_len(n)};f.write_all(&buf).map_err(err)?;
                // LAME initialized the bitstream with a dummy VBR/Info frame.
                // Replace it in place with the finalized delay/padding, frame
                // count and seek information (never insert an extra frame).
                let length=enc.lame_tag_size();
                if length>0{
                    buf.clear();buf.reserve(length);
                    let got=enc.lame_tag_encode_to_vec(&mut buf).ok_or("Cannot finalize MP3 gapless metadata")?;
                    if got.get()!=length{return Err("MP3 header size mismatch".into());}
                    f.seek(SeekFrom::Start(enc.id3v2_tag_size() as u64)).map_err(err)?;
                    f.write_all(&buf).map_err(err)?;
                }
                f
            }
        };
        file.flush().map_err(err)?;file.get_ref().sync_all().map_err(err)?;drop(file);
        if !can_publish(){return Err("stopped".into());}
        if replace{fs::rename(&self.stage.path,&self.target).map_err(err)?;}
        else{fs::hard_link(&self.stage.path,&self.target).map_err(|e|format!("Cannot publish new output (will never overwrite): {e}"))?;}
        Ok(())
    }
}
fn wav_bytes(kind:Kind)->u32{match kind{Kind::Wav16=>2,Kind::Wav24=>3,_=>4}}
