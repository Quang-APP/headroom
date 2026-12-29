//! A short-lived real stdio MCP client. Only explicit health checks create a process.
use super::{Launch,Result};
use serde_json::{Value,json};
use std::{io::{BufRead,BufReader,Write},process::{Child,ChildStdin,Command,Stdio},sync::{atomic::{AtomicBool,Ordering},mpsc},thread,time::{Duration,Instant}};

const TIMEOUT:Duration=Duration::from_secs(10);
const MAX_RESPONSE:usize=2*1024*1024;
#[derive(Clone,Debug)]
pub struct Health { pub version:String, pub protocol:String, pub tools:usize, pub elapsed_ms:u128, pub exited:bool }

struct ChildGuard(Child);
impl Drop for ChildGuard{
    fn drop(&mut self){if self.0.try_wait().ok().flatten().is_none(){let _=self.0.kill();}let _=self.0.wait();}
}
fn frame(reader:&mut impl BufRead)->std::io::Result<Option<Vec<u8>>>{
    let mut v=Vec::new();
    loop{
        let b=reader.fill_buf()?;if b.is_empty(){return Ok(if v.is_empty(){None}else{Some(v)})}
        let end=b.iter().position(|c|*c==b'\n');let n=end.map_or(b.len(),|x|x+1);
        if v.len().saturating_add(n)>MAX_RESPONSE{return Err(std::io::Error::other("MCP response exceeds limit"))}
        v.extend_from_slice(&b[..n]);reader.consume(n);
        if end.is_some(){return Ok(Some(v))}
    }
}
fn send(input:&mut ChildStdin,v:Value)->Result<()> {
    serde_json::to_writer(&mut *input,&v).map_err(|e|e.to_string())?;
    input.write_all(b"\n").and_then(|_|input.flush()).map_err(|e|format!("Could not write to MCP server: {e}"))
}
fn recv(rx:&mpsc::Receiver<Result<Value>>,id:u32,deadline:Instant,cancel:&AtomicBool)->Result<Value>{
    loop{
        if cancel.load(Ordering::Relaxed){return Err("Connection test cancelled.".into())}
        if Instant::now()>=deadline{return Err("Connection test timed out. The MCP process was stopped.".into())}
        match rx.recv_timeout(Duration::from_millis(50)){
            Ok(v)=>{
                let v=v?;
                if v["jsonrpc"]!="2.0"{return Err("Companion did not return a valid MCP response.".into())}
                // Notifications can arrive between responses. Do not mistake them for replies.
                if v.get("id").is_none(){continue;}
                if v["id"]!=id{return Err("Companion returned an unexpected MCP response.".into())}
                if v.get("error").is_some(){return Err("MCP server returned a protocol error.".into())}
                return v.get("result").cloned().ok_or("MCP response has no result.".into())
            }
            Err(mpsc::RecvTimeoutError::Timeout)=>{},
            Err(mpsc::RecvTimeoutError::Disconnected)=>return Err("MCP companion exited before completing the connection test.".into()),
        }
    }
}
fn request(input:&mut ChildStdin,rx:&mpsc::Receiver<Result<Value>>,id:u32,method:&str,params:Value,deadline:Instant,cancel:&AtomicBool)->Result<Value>{
    send(input,json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
    recv(rx,id,deadline,cancel)
}
pub fn probe(launch:&Launch,cancel:&AtomicBool)->Result<Health>{
    if cancel.load(Ordering::Relaxed){return Err("Connection test cancelled.".into())}
    // Recheck that the path is still the expected dedicated executable. No shell, no client executable.
    let exe=super::validate_binary(std::path::Path::new(&launch.program))?;
    let start=Instant::now();let deadline=start+TIMEOUT;
    let mut command=Command::new(exe);
    command.args(&launch.args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]{use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
    let child=command.spawn().map_err(|e|format!("Could not start Headroom MCP: {e}"))?;
    let mut child=ChildGuard(child);
    let mut input=child.0.stdin.take().ok_or("Could not open MCP stdin.")?;
    let output=child.0.stdout.take().ok_or("Could not open MCP stdout.")?;
    let (tx,rx)=mpsc::sync_channel::<Result<Value>>(8);
    // A blocking reader is confined to this short-lived probe; dropping stdin closes the server.
    let reader=thread::Builder::new().name("headroom-mcp-probe".into()).spawn(move||{
        let mut r=BufReader::new(output);
        loop{match frame(&mut r){
            Ok(Some(line))=>{let v=serde_json::from_slice(&line).map_err(|_|"Companion returned invalid JSON.".into());if tx.send(v).is_err(){break}},
            Ok(None)=>break,
            Err(e)=>{let _=tx.send(Err(e.to_string()));break},
        }}
    }).map_err(|e|e.to_string())?;
    let tested=(||->Result<Health>{
        let init=request(&mut input,&rx,1,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"headroom-settings","version":env!("CARGO_PKG_VERSION")},"capabilities":{}}),deadline,cancel)?;
        if init["serverInfo"]["name"]!="headroom-mcp"||!init["capabilities"]["tools"].is_object(){return Err("The executable is not a compatible Headroom MCP server.".into())}
        let protocol=init["protocolVersion"].as_str().filter(|p|matches!(*p,"2024-11-05"|"2025-03-26"|"2025-06-18"|"2025-11-25")).ok_or("Unsupported MCP protocol version.")?.to_owned();
        let version=init["serverInfo"]["version"].as_str().ok_or("Companion did not report its version.")?.to_owned();
        send(&mut input,json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        let list=request(&mut input,&rx,2,"tools/list",json!({}),deadline,cancel)?;
        let tools=list["tools"].as_array().ok_or("Companion returned no tool list.")?;
        for name in ["headroom_info","headroom_project_open","headroom_edit","headroom_project_render","headroom_project_save"]{
            if !tools.iter().any(|t|t["name"]==name&&t["inputSchema"].is_object()){return Err(format!("Companion is missing expected tool {name}."))}
        }
        let info=request(&mut input,&rx,3,"tools/call",json!({"name":"headroom_info","arguments":{}}),deadline,cancel)?;
        if info["isError"]==true{return Err("Companion could not verify its scoped workspace.".into())}
        let data=info.get("structuredContent").cloned().or_else(||info["content"].as_array().and_then(|a|a.first()).and_then(|c|c["text"].as_str()).and_then(|s|serde_json::from_str(s).ok())).ok_or("Companion returned no workspace information.")?;
        let expected=launch.root.to_str().ok_or("Project path is not Unicode.")?;
        if data["transport"]!="stdio"||data["project_open"]!=false||data["live_audio"]!=false||!data["roots"].as_array().is_some_and(|r|r.len()==1&&r[0]==expected){return Err("Companion did not confirm the selected project scope or idle audio state.".into())}
        let expected_library=launch.library.as_ref().map(|p|p.to_string_lossy().into_owned());
        if data["library"]!=json!(expected_library){return Err("Companion did not confirm the selected sound library.".into())}
        Ok(Health{version,protocol,tools:tools.len(),elapsed_ms:start.elapsed().as_millis(),exited:false})
    })();
    drop(input);drop(rx); // EOF, including cancellation/error paths.
    let exit_deadline=Instant::now()+Duration::from_secs(2);
    let exited=loop{
        match child.0.try_wait(){
            Ok(Some(status))=>break status.success(),
            Ok(None) if Instant::now()<exit_deadline=>thread::sleep(Duration::from_millis(20)),
            _=>break false,
        }
    };
    // Always reap the child; kill only if it failed to exit on EOF.
    drop(child);
    if reader.is_finished(){let _=reader.join();}
    let mut health=tested?;
    if !exited{return Err("Companion did not exit cleanly after stdin closed; it was stopped.".into())}
    health.exited=true;Ok(health)
}
