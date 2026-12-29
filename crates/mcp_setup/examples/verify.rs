//! CI verifies the UI backend's actual short-lived health probe using the packaged server.
use headroom_mcp_setup::{Launch,probe};
use std::{fs,path::PathBuf,sync::atomic::AtomicBool,time::{SystemTime,UNIX_EPOCH}};
struct Temp(PathBuf);impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn main(){
    let exe=std::env::args_os().nth(1).expect("MCP executable");
    let unique=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir=Temp(std::env::temp_dir().join(format!("Headroom MCP kiểm thử {unique} {}",std::process::id())));
    fs::create_dir(&dir.0).unwrap();let root=dir.0.join("nhạc riêng");let lib=dir.0.join("thư viện âm thanh");fs::create_dir(&root).unwrap();fs::create_dir(&lib).unwrap();
    let launch=Launch::new(&PathBuf::from(exe),&root,Some(&lib)).unwrap();
    let h=probe(&launch,&AtomicBool::new(false)).expect("real MCP handshake, scoped info and EOF");
    assert!(h.exited&&h.tools>=14);
    println!("Verified Headroom MCP {}: {} tools, protocol {}, {}ms, EOF exit",h.version,h.tools,h.protocol,h.elapsed_ms);
}
