//! Lightweight, local-only MCP stdio server. No GUI, audio device, port or worker until explicitly requested.
mod edit;
mod measure;
mod paths;
#[path = "../../../app/src/presets.rs"]
mod presets;
mod project;
use project::*;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};
const LATEST: &str = "2025-11-25";
const VERSIONS: &[&str] = &["2024-11-05", "2025-03-26", "2025-06-18", LATEST];
const LINE_LIMIT: usize = 4 * 1024 * 1024;
const INSTRUCTIONS: &str = "Work in an explicitly scoped local Headroom workspace. Use headroom_project_create or headroom_project_open, then inspect current IDs/revision and native device catalog. Apply transactions with headroom_edit; aliases can refer to objects created earlier in the batch. Reinspect and validate, render a bounded preview for loudness/clipping/silence and listen when supported, refine, then save to a NEW .headroom file. Do not overwrite the open GUI project's file unless the user has explicitly closed it and approved replacement. No external plugin execution, live audio/MIDI recording, networking or GUI control. The server never edits disk just by changing session state; unsaved edits are discarded on exit.";
fn input_schema<T: JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).expect("static schema")
}
fn tool<T: JsonSchema>(
    name: &str,
    desc: &str,
    ro: bool,
    destructive: bool,
    idempotent: bool,
) -> Value {
    json!({"name":name,"description":desc,"inputSchema":input_schema::<T>(),"annotations":{"readOnlyHint":ro,"destructiveHint":destructive,"idempotentHint":idempotent,"openWorldHint":false}})
}
fn list() -> Value {
    json!({"tools":[
        tool::<Empty>("headroom_info","Discover configured roots, library, limits, capabilities and recommended workflow.",true,false,true),
        tool::<Create>("headroom_project_create","Start a new in-memory Headroom project. Returns the initial pattern and master IDs. Nothing on disk changes.",false,false,false),
        tool::<Open>("headroom_project_open","Open a .headroom project from an authorized root; retain exact bytes for later overwrite conflict checks. Inspect warnings before editing.",false,false,true),
        tool::<Inspect>("headroom_project_inspect","Inspect paginated summary, channels, patterns, notes by pattern and channel, clips, mixer tracks/effects, automation, lanes, markers, MIDI mappings or song settings. All timeline positions are ticks (960 per quarter). Use returned revision and stable IDs for edits.",true,false,true),
        tool::<Catalog>("headroom_device_catalog","Discover all native instruments and effects or inspect one kind's full knob IDs, ranges, units, descriptions and real built-in presets. Use returned numeric parameter values.",true,false,true),
        tool::<Empty>("headroom_theory","Return key roots, scale IDs, chord intervals and tick constants for understanding musical settings.",true,false,true),
        tool::<Apply>("headroom_edit","Apply an all-or-nothing transaction of 1–256 edits against the exact current revision. Supports native song/channel/pattern/note/playlist/mixer/effect/automation/audio/MIDI edits, aliases for new object IDs, and safe validation. Edits remain in memory, with undo/redo. No live device is started.",false,true,false),
        tool::<Revision>("headroom_undo","Undo one transaction using the current revision; returns new revision.",false,true,false),
        tool::<Revision>("headroom_redo","Redo one transaction using the current revision; returns new revision.",false,true,false),
        tool::<Empty>("headroom_project_validate","Validate project invariants and referenced asset paths without decoding media. Report missing files, opaque plugins, silent instruments and arrangement warnings. Render rechecks paths and media.",true,false,true),
        tool::<Asset>("headroom_asset_inspect","Inspect authorized local audio metadata, waveform, loudness and clipping, or list SoundFont presets. Never fetches media from the internet.",true,false,true),
        tool::<Render>("headroom_project_render","Render with the actual native offline audio engine, analyze LUFS/peak/RMS/clipping/stereo correlation/waveform, optionally export to a new file, or return an opt-in four-second audio preview. Scope to an arrangement tick range, pattern or mixer track. Rejects missing media, external plugins and over-limit duration.",false,false,false),
        tool::<Save>("headroom_project_save","Atomically save current project to a new .headroom file (preferred). Replacing only the unchanged opened file requires explicit overwrite_opened permission, and detects external disk edits. Closing the desktop GUI project first is required to avoid unsaved GUI conflicts.",false,true,false),
        tool::<Close>("headroom_project_close","Close active in-memory project; must explicitly discard unsaved edits if any.",false,true,false),
    ]})
}
fn args<T: DeserializeOwned>(v: Value) -> edit::Result<T> {
    serde_json::from_value(v).map_err(|e| format!("Invalid tool arguments: {e}"))
}
fn dispatch(
    session: &mut Session,
    name: &str,
    p: Value,
    cancel: &AtomicBool,
) -> edit::Result<Value> {
    match name {
        "headroom_info" => {
            args::<Empty>(p)?;
            Ok(session.info())
        }
        "headroom_project_create" => session.create(args(p)?),
        "headroom_project_open" => session.open(args(p)?),
        "headroom_project_inspect" => session.inspect(args(p)?),
        "headroom_device_catalog" => catalog(args(p)?),
        "headroom_theory" => {
            args::<Empty>(p)?;
            Ok(theory())
        }
        "headroom_edit" => session.apply(args(p)?),
        "headroom_undo" => session.undo(args(p)?, false),
        "headroom_redo" => session.undo(args(p)?, true),
        "headroom_project_validate" => {
            args::<Empty>(p)?;
            session.validate()
        }
        "headroom_asset_inspect" => session.asset(args(p)?),
        "headroom_project_render" => session.render(args(p)?, cancel),
        "headroom_project_save" => session.save(args(p)?),
        "headroom_project_close" => session.close(args(p)?),
        _ => Err(format!("Unknown tool {name:?}; use tools/list")),
    }
}
fn result(id: Value, r: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":r})
}
fn error(id: Value, code: i32, message: impl Into<String>) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message.into()}})
}
fn tool_result(id: Value, r: edit::Result<Value>, version: &str) -> Value {
    match r {
        Err(e) => result(
            id,
            json!({"content":[{"type":"text","text":e}],"isError":true}),
        ),
        Ok(mut v) => {
            let mut contents = Vec::new();
            let audio = v
                .as_object_mut()
                .and_then(|x| x.remove("audio_preview_base64"));
            contents.push(json!({"type":"text","text":serde_json::to_string(&v).unwrap()}));
            if let Some(audio) = audio {
                if version >= "2025-03-26" {
                    contents.push(json!({"type":"audio","data":audio,"mimeType":"audio/wav"}));
                } else {
                    contents.push(json!({"type":"text","text":"Audio content requires MCP 2025-03-26 or newer; request an output file instead."}));
                }
            }
            let mut r = json!({"isError":false,"content":contents});
            if version >= "2025-06-18" {
                r["structuredContent"] = v;
            }
            result(id, r)
        }
    }
}
enum Frame {
    Json(Value),
    Bad(String),
}
fn request_key(id: &Value) -> Option<String> {
    if id.is_string() || id.is_number() {
        Some(id.to_string())
    } else {
        None
    }
}
fn read_frame(r: &mut impl BufRead) -> io::Result<Option<Frame>> {
    let mut data = Vec::new();
    let mut overflow = false;
    loop {
        let b = r.fill_buf()?;
        if b.is_empty() {
            if data.is_empty() && !overflow {
                return Ok(None);
            }
            break;
        }
        let i = b.iter().position(|x| *x == b'\n');
        let take = i.map_or(b.len(), |i| i + 1);
        if !overflow {
            if data.len().saturating_add(take) > LINE_LIMIT {
                overflow = true;
                data.clear()
            } else {
                data.extend_from_slice(&b[..take])
            }
        }
        r.consume(take);
        if i.is_some() {
            break;
        }
    }
    if overflow {
        return Ok(Some(Frame::Bad(
            "JSON-RPC message exceeds 4 MiB limit".into(),
        )));
    }
    Ok(Some(match serde_json::from_slice(&data) {
        Ok(v) => Frame::Json(v),
        Err(e) => Frame::Bad(format!("Invalid JSON: {e}")),
    }))
}
fn write_rpc(writer:&Mutex<io::BufWriter<io::Stdout>>,response:&Value)->io::Result<()>{
    let mut w=writer.lock().map_err(|_|io::Error::other("stdout lock poisoned"))?;
    serde_json::to_writer(&mut *w,response)?;
    w.write_all(b"\n")?;
    w.flush()
}
fn serve(mut session: Session) -> io::Result<()> {
    let (tx, rx) = mpsc::sync_channel::<Frame>(8);
    let pending: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let queued = pending.clone();
    // Serialize responses from the normal dispatcher and overflow rejection.
    // The reader never waits for queue capacity, so notifications/EOF are
    // observed even when all eight queued calls are occupied.
    let writer = Arc::new(Mutex::new(io::BufWriter::new(io::stdout())));
    let overflow_writer = writer.clone();
    // One blocked reader thread handles cancellation/EOF during heavy work. No timer, polling or workers at idle.
    thread::Builder::new()
        .name("mcp-stdin".into())
        .spawn(move || {
            let mut reader = BufReader::new(io::stdin().lock());
            while let Ok(Some(frame)) = read_frame(&mut reader) {
                let mut registered=None;
                if let Frame::Json(ref v) = frame {
                    if v["jsonrpc"] == "2.0"
                        && v["method"] == "notifications/cancelled"
                        && v.get("id").is_none()
                    {
                        if let Some(key) = request_key(&v["params"]["requestId"]) {
                            if let Some(cancel) = queued.lock().unwrap().get(&key) {
                                cancel.store(true, Ordering::Relaxed);
                            }
                        }
                        continue;
                    }
                    if v["jsonrpc"] == "2.0" && v["method"] == "tools/call" {
                        if let Some(key) = request_key(&v["id"]) {
                            let mut map=queued.lock().unwrap();
                            if map.contains_key(&key) {
                                drop(map);
                                let id=v["id"].clone();
                                if write_rpc(&overflow_writer,&error(id,-32600,"Duplicate request ID")).is_err(){break;}
                                continue;
                            }
                            map.insert(key.clone(),Arc::new(AtomicBool::new(false)));
                            registered=Some(key);
                        }
                    }
                }
                match tx.try_send(frame) {
                    Ok(())=>{},
                    Err(mpsc::TrySendError::Disconnected(_))=>break,
                    Err(mpsc::TrySendError::Full(frame))=>{
                        if let Some(key)=registered{queued.lock().unwrap().remove(&key);}
                        let reply=match frame{
                            Frame::Json(v)=>v.get("id").map(|id|error(id.clone(),-32001,"Server queue is full; retry after active request completes")),
                            Frame::Bad(msg)=>Some(error(Value::Null,-32700,msg)),
                        };
                        if let Some(reply)=reply{if write_rpc(&overflow_writer,&reply).is_err(){break;}}
                    }
                }
            }
            for cancel in queued.lock().unwrap().values() {
                cancel.store(true, Ordering::Relaxed);
            }
        })?;
    let mut version = LATEST.to_owned();
    let mut initialized = false;
    let mut ready = false;
    let mut tools: Option<Value> = None;
    for frame in rx {
        let response = match frame {
            Frame::Bad(e) => Some(error(Value::Null, -32700, e)),
            Frame::Json(v) => {
                let id = v.get("id").cloned();
                let method = v["method"].as_str();
                if v["jsonrpc"] != "2.0"
                    || method.is_none()
                    || id
                        .as_ref()
                        .is_some_and(|x| !(x.is_string() || x.is_number()))
                {
                    Some(error(
                        id.unwrap_or(Value::Null),
                        -32600,
                        "Invalid JSON-RPC request",
                    ))
                } else if id.is_none() {
                    if method == Some("notifications/initialized") && initialized {
                        ready = true
                    }
                    None
                } else {
                    let id = id.unwrap();
                    let p = v.get("params").cloned().unwrap_or(json!({}));
                    Some(match method.unwrap() {
                        "initialize" if !initialized => {
                            if let Some(req) = p["protocolVersion"].as_str() {
                                version = if VERSIONS.contains(&req) {
                                    req.to_owned()
                                } else {
                                    LATEST.to_owned()
                                };
                                initialized = true;
                                result(
                                    id,
                                    json!({"protocolVersion":version,"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"headroom-mcp","version":env!("CARGO_PKG_VERSION")},"instructions":INSTRUCTIONS}),
                                )
                            } else {
                                error(id, -32602, "initialize requires protocolVersion")
                            }
                        }
                        "initialize" => error(id, -32600, "Session already initialized"),
                        "ping" => result(id, json!({})),
                        _ if !ready => {
                            pending.lock().unwrap().remove(&id.to_string());
                            error(
                                id,
                                -32002,
                                "Initialize and send notifications/initialized first",
                            )
                        }
                        "tools/list" => {
                            let v = tools.get_or_insert_with(list);
                            if p.get("cursor").is_some() {
                                error(id, -32602, "Invalid tools/list cursor")
                            } else {
                                result(id, v.clone())
                            }
                        }
                        "tools/call" => {
                            if let Some(name) = p["name"].as_str() {
                                let listed = tools.get_or_insert_with(list)["tools"]
                                    .as_array()
                                    .unwrap()
                                    .iter()
                                    .any(|t| t["name"] == name);
                                if !listed {
                                    pending.lock().unwrap().remove(&id.to_string());
                                    error(id, -32602, format!("Unknown tool {name:?}"))
                                } else {
                                    let key = id.to_string();
                                    let cancel = pending
                                        .lock()
                                        .unwrap()
                                        .get(&key)
                                        .cloned()
                                        .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
                                    let p = p.get("arguments").cloned().unwrap_or(json!({}));
                                    let r = if cancel.load(Ordering::Relaxed) {
                                        Err("Request cancelled before execution".into())
                                    } else {
                                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(||dispatch(&mut session,name,p,&cancel))).unwrap_or_else(|_|Err("Native operation failed unexpectedly; inspect project state before retrying".into()))
                                    };
                                    pending.lock().unwrap().remove(&key);
                                    if matches!(name,"headroom_asset_inspect"|"headroom_project_render"|"headroom_edit"|"headroom_project_close"){reclaim_unused_heap();}
                                    tool_result(id, r, &version)
                                }
                            } else {
                                pending.lock().unwrap().remove(&id.to_string());
                                error(
                                    id,
                                    -32602,
                                    "tools/call requires a name and optional arguments object",
                                )
                            }
                        }
                        _ => error(
                            id,
                            -32601,
                            "Method not found (only tools capability advertised)",
                        ),
                    })
                }
            }
        };
        if let Some(r) = response {
            write_rpc(&writer,&r)?
        }
    }
    Ok(())
}
fn help() {
    println!(
        "headroom-mcp {}\nLocal Headroom Model Context Protocol server (stdio only).\n\nUsage: headroom-mcp --root DIRECTORY [--root DIRECTORY ...] [--library DIRECTORY] [--max-render-seconds 120] [--max-decoded-mib 256]\n\nRoots must already exist. Only project paths inside --root are writable.\nLibrary is optional read-only media. The server starts no GUI/audio/network services,\nwaits on stdin while idle, and exits on client EOF. Configure the host to launch it.\n--max-render-seconds accepts 1..600; applies to media too.\n--max-decoded-mib accepts 64..4096; bounds estimated decoded source/transform PCM per render.\n--version and --help exit immediately.",
        env!("CARGO_PKG_VERSION")
    )
}
fn run() -> edit::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut roots = Vec::new();
    let mut library = None;
    let mut max = 120;
    let mut decoded_mib=256;
    while let Some(a) = args.next() {
        match a.to_str() {
            Some("--help" | "-h") => {
                help();
                return Ok(());
            }
            Some("--version" | "-V") => {
                println!("headroom-mcp {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--root") => roots.push(PathBuf::from(
                args.next().ok_or("--root needs a directory")?,
            )),
            Some("--library") => {
                if library.is_some() {
                    return Err("--library supplied twice".into());
                }
                library = Some(PathBuf::from(
                    args.next().ok_or("--library needs a directory")?,
                ));
            }
            Some("--max-render-seconds") => {
                max = args
                    .next()
                    .and_then(|x| x.to_str()?.parse().ok())
                    .filter(|v| (1..=600).contains(v))
                    .ok_or("--max-render-seconds must be 1..600")?
            }
            Some("--max-decoded-mib") => {decoded_mib=args.next().and_then(|x|x.to_str()?.parse().ok()).filter(|v|(64..=4096).contains(v)).ok_or("--max-decoded-mib must be 64..4096")?;}
            _ => return Err(format!("Unrecognized argument: {a:?}. See --help.")),
        }
    }
    let scope = paths::Scope::new(roots, library, max, decoded_mib)?;
    serve(Session::new(scope)).map_err(|e| e.to_string())
}
// Native temporary PCM is already dropped. On GNU/Linux, return free heap
// pages to the OS after expensive requests rather than retaining allocator RSS.
fn reclaim_unused_heap(){
    #[cfg(all(target_os="linux",target_env="gnu"))]
    unsafe { unsafe extern "C" { fn malloc_trim(pad:usize)->std::ffi::c_int; } let _=malloc_trim(0); }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("headroom-mcp: {e}");
        std::process::exit(1)
    }
}
