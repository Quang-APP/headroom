use dsp::*;
use std::sync::Arc;

// Artificial cropped sample with a nonzero value at both region boundaries;
// not a musical sample, intentionally constructed to stress the exact seam.
fn cropped_keys(sr: f32, block: usize, packed: bool) -> Vec<f32> {
    let k = kind("keys").unwrap();
    let mut p: Vec<_> = k.params.iter().map(|p| p.def).collect();
    for (id, v) in [("room",0.0),("loose",0.0),("dyn",0.0)] {
        p[k.params.iter().position(|p| p.id==id).unwrap()] = v;
    }
    let mut d = make("keys",sr,&p).unwrap();
    let mut sample = Sample { sr, l: vec![0.6; 3000], ..Default::default() };
    if packed { sample.pack(); }
    let mut set = inst::keys::Set { regions: vec![inst::keys::Region {
        lo: 0, hi:127,vlo:0,vhi:127,root:60.0, gain:0.0,pan:0.0,turn:0,turns:1,
        sample:Arc::new(sample),start:200,end:2200,lp:None,
        env:env::Adsr {a:0.0,h:0.0,d:1.0,s:1.0,r:0.1},
        choke:0,track:1.0,release:false,cut:0.0
    }],..Default::default() };
    set.index();d.load(Material::Many(Arc::new(set)));
    let mut out=vec![];
    for at in (0..3000).step_by(block) {
        let n=(3000-at).min(block);
        let mut l=vec![0.0;n];let mut r=l.clone();
        let ev=if at==0 {vec![Event {at:0,ev:Ev::On{id:1,key:60,vel:1.0,pan:0.0,fine:0.0}}]}else{vec![]};
        let cx=Ctx{sr,tempo:120.0,beat:0.0,playing:true,events:&ev,side:None};
        d.run(&cx,&mut l,&mut r);out.extend(l);
    }
    out
}
#[test]
fn cropped_keys_are_declicked_without_changing_body() {
    for sr in [44100.0,48000.0,96000.0] {
        for packed in [false,true] {
            for block in [64,128,256] {
                let x=cropped_keys(sr,block,packed);
                let max_jump=x.windows(2).map(|w|(w[0]-w[1]).abs()).fold(x[0].abs(),f32::max);
                assert!(max_jump < 0.06,"edge click sr={sr} block={block} packed={packed}: {max_jump}");
                assert!(x[600..1400].iter().all(|v|*v>0.55 && *v<0.61),"body was attenuated");
                assert!(x[2050..].iter().all(|v|v.abs()<0.0001),"ended region continues");
            }
        }
    }
}
