use engine::{Engine,build::Nobody,files::Roots,seq::Mode};
use song::{Song,Device};
use std::sync::{Arc,atomic::Ordering::Relaxed};

#[test]
fn zero_frame_plan_setup_is_not_a_device_callback() {
    let (mut engine,mut core)=Engine::new(48000.0,0,Roots::default(),Arc::new(Nobody),false,||{});
    let mut song=Song::new();
    let p=song.patterns[0].id;
    let ch=song.add_channel("diagnostic",Device::new("wave"));
    song.toggle_step(p,ch,0);
    engine.sync(&song,Mode::Pattern(p));engine.play(true);
    core.render(&mut [],&mut [],None);
    assert_eq!(core.shared.blocks.load(Relaxed),0);
    assert_eq!(core.shared.late.load(Relaxed),0);
    assert_eq!(core.shared.peak_load.get(),0.0);
    let mut l=[0.0;128];let mut r=l;
    core.render(&mut l,&mut r,None);
    assert_eq!(core.shared.blocks.load(Relaxed),1);
    assert_eq!(core.shared.frames.load(Relaxed),128);
    assert!(core.shared.peak_load.get()>0.0);
    assert_eq!(core.shared.master.as_ref().unwrap().at(),128);
    assert!(l.iter().chain(r.iter()).all(|v|v.is_finite()));
}
