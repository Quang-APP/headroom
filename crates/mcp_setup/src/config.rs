//! Review first, then publish only the intended local server entry. Never execute a client or overwrite unrelated entries.
use super::{Client, Detection, Launch, Result, SERVER, toml_array};
use serde_json::Value;
use std::{fs::{self, File, OpenOptions}, io::{Read,Write}, path::{Path,PathBuf}, sync::atomic::{AtomicU64,Ordering}, time::{SystemTime,UNIX_EPOCH}};
const MAX_CONFIG: u64=2*1024*1024;
static SERIAL:AtomicU64=AtomicU64::new(0);

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Change { Create, Insert, Update, Unchanged }
pub struct Plan {
    pub client:Client, pub target:PathBuf, pub change:Change,
    parent_before:Option<PathBuf>, before:Option<Vec<u8>>, after:Vec<u8>,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Published { pub target:PathBuf, pub backup:Option<PathBuf>, pub change:Change }
impl Plan {
    pub fn will_backup(&self)->bool {self.before.is_some()&&self.change!=Change::Unchanged}
    pub fn apply(self)->Result<Published> {
        let parent=self.target.parent().ok_or("Config location has no directory.")?;
        if canonical_parent(parent)?!=self.parent_before {
            return Err("Client configuration directory changed. Review the setup again.".into())
        }
        if current(&self.target)?.as_deref()!=self.before.as_deref() {
            return Err("Client configuration changed since review. Review it again; nothing was overwritten.".into())
        }
        if self.change==Change::Unchanged{return Ok(Published{target:self.target,backup:None,change:self.change})}
        if self.parent_before.is_none(){fs::create_dir_all(parent).map_err(|e|format!("Could not create client configuration folder: {e}"))?;}
        let parent_real=fs::canonicalize(parent).map_err(|e|e.to_string())?;
        let name=self.target.file_name().ok_or("Config path must name a file.")?;
        let target=parent_real.join(name);
        let current_bytes=current(&target)?;
        if current_bytes.as_deref()!=self.before.as_deref(){return Err("Client configuration changed. Review the setup again.".into())}
        let original_permissions=if current_bytes.is_some(){Some(fs::metadata(&target).map_err(|e|e.to_string())?.permissions())}else{None};
        if original_permissions.as_ref().is_some_and(|p|p.readonly()) {return Err("Client configuration is read-only. Copy the snippet or change its permissions yourself.".into())}
        let mut staged=TempFile::create(&parent_real,".headroom-mcp-config", "tmp")?;
        staged.write(&self.after)?;
        // A config can contain secrets. Backups and new files are private by default on Unix.
        // Preserve existing Unix permission bits for the replacement instead of broadening them.
        if let Some(p)=original_permissions{fs::set_permissions(&staged.path,p).map_err(|e|format!("Could not preserve configuration permissions: {e}"))?;}
        let backup=if let Some(old)=&self.before{
            let name=target.file_name().and_then(|s|s.to_str()).unwrap_or("config");
            let mut b=TempFile::create(&parent_real,&format!(".{name}.headroom-backup"),"bak")?;
            b.write(old)?;
            let path=b.path.clone();b.keep=true;Some(path)
        }else{None};
        // Optimistic concurrency check directly before publication. Clients should be closed while configuring.
        let publish=(||->Result<()>{
            if current(&target)?.as_deref()!=self.before.as_deref(){return Err("Client configuration changed during setup. Review it again.".into())}
            if self.before.is_some(){ fs::rename(&staged.path,&target).map_err(|e|format!("Could not atomically replace configuration: {e}"))?; }
            else { fs::hard_link(&staged.path,&target).map_err(|e|format!("Could not create configuration without overwriting another file: {e}"))?; }
            #[cfg(unix)] {let _=File::open(&parent_real).and_then(|f|f.sync_all());}
            Ok(())
        })();
        if let Err(e)=publish{return Err(if let Some(b)=&backup{format!("{e} Backup: {}",b.display())}else{e})}
        Ok(Published{target:self.target,backup,change:self.change})
    }
}
fn canonical_parent(p:&Path)->Result<Option<PathBuf>>{
    match fs::canonicalize(p){
        Ok(p) if p.is_dir()=>Ok(Some(p)),
        Ok(_)=>Err("Client configuration parent is not a folder.".into()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(None),
        Err(e)=>Err(format!("Could not access client configuration directory: {e}"))
    }
}
pub fn prepare(d:&Detection,launch:&Launch)->Result<Plan>{
    if d.client.is_manual(){return Err("This client uses manual configuration. Copy the snippet.".into())}
    launch.validate_client_paths(d.client)?;
    if !d.found{return Err("This AI client was not detected. Install/open it, refresh, or copy the configuration manually.".into())}
    let target=d.target.clone().ok_or("Client configuration location is unavailable.")?;
    if !target.is_absolute(){return Err("Client configuration path must be absolute.".into())}
    let parent_before=canonical_parent(target.parent().ok_or("Config path must name a file.")?)?;
    let before=current(&target)?;
    let old=before.as_deref().map(|b|std::str::from_utf8(b).map_err(|_|"Existing client configuration is not UTF-8. Copy the snippet and edit it manually.".to_string())).transpose()?.unwrap_or("");
    let (change,after)=if d.client==Client::Codex{merge_toml(old,before.is_some(),launch)?}else{merge_json(d.client,old,before.is_some(),launch)?};
    Ok(Plan{client:d.client,target,change,parent_before,before,after:after.into_bytes()})
}
fn current(path:&Path)->Result<Option<Vec<u8>>>{
    let m=match fs::symlink_metadata(path){Ok(m)=>m,Err(e)if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e.to_string())};
    if !m.is_file()||m.file_type().is_symlink(){return Err("Client configuration is a symlink or not a regular file. Use manual setup.".into())}
    if m.len()>MAX_CONFIG{return Err("Client configuration exceeds the 2 MiB safety limit. Use manual setup.".into())}
    let mut out=Vec::new();File::open(path).map_err(|e|e.to_string())?.take(MAX_CONFIG+1).read_to_end(&mut out).map_err(|e|e.to_string())?;
    if out.len() as u64>MAX_CONFIG{return Err("Client configuration exceeds the safety limit.".into())}
    Ok(Some(out))
}
struct TempFile {path:PathBuf,file:Option<File>,keep:bool}
impl TempFile {
    fn create(dir:&Path,prefix:&str,ext:&str)->Result<Self>{
        for _ in 0..64{
            let now=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
            let n=SERIAL.fetch_add(1,Ordering::Relaxed);
            let path=dir.join(format!("{prefix}-{now}-{}-{n}.{ext}",std::process::id()));
            let mut opts=OpenOptions::new();opts.create_new(true).write(true);
            #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
            match opts.open(&path){
                Ok(f)=>return Ok(Self{path,file:Some(f),keep:false}),
                Err(e)if e.kind()==std::io::ErrorKind::AlreadyExists=>{},
                Err(e)=>return Err(format!("Could not stage client configuration: {e}")),
            }
        }
        Err("Could not create unique staged configuration.".into())
    }
    fn write(&mut self,bytes:&[u8])->Result<()>{
        let mut f=self.file.take().ok_or("Staged file already written.")?;
        f.write_all(bytes).and_then(|_|f.sync_all()).map_err(|e|format!("Could not persist staged configuration: {e}"))
    }
}
impl Drop for TempFile{fn drop(&mut self){self.file.take();if !self.keep{let _=fs::remove_file(&self.path);}}}
fn our_command(cmd:Option<&str>)->bool{
    cmd.and_then(|s|s.rsplit(['/', '\\']).next()).is_some_and(|s|s.eq_ignore_ascii_case("headroom-mcp")||s.eq_ignore_ascii_case("headroom-mcp.exe"))
}
fn conflict()->String{"A different server already uses the name 'headroom'. It was not changed. Copy the configuration and choose a distinct name in the AI client.".into()}
fn merge_toml(old:&str,exists:bool,launch:&Launch)->Result<(Change,String)>{
    use toml_edit::{DocumentMut,Item,Table,value};
    let mut doc=if old.trim().is_empty(){DocumentMut::new()}else{old.parse::<DocumentMut>().map_err(|_|"Existing Codex TOML could not be parsed. It was not changed; use manual setup.".to_string())?};
    if !doc.as_table().contains_key("mcp_servers"){
        let mut t=Table::new();t.set_implicit(true);doc.as_table_mut().insert("mcp_servers",Item::Table(t));
    }
    let servers=doc.as_table_mut().get_mut("mcp_servers").and_then(Item::as_table_mut).ok_or("Codex mcp_servers is not a standard table. Use manual setup.")?;
    let change=if let Some(existing)=servers.get_mut(SERVER){
        let t=existing.as_table_like_mut().ok_or_else(conflict)?;
        if t.contains_key("url")||!our_command(t.get("command").and_then(Item::as_str)){return Err(conflict())}
        let same=t.get("command").and_then(Item::as_str)==Some(launch.program.as_str()) &&
            t.get("args").and_then(Item::as_array).is_some_and(|a|a.len()==launch.args.len()&&a.iter().zip(&launch.args).all(|(v,s)|v.as_str()==Some(s)));
        if same{return Ok((Change::Unchanged,old.into()))}
        t.insert("command",value(&launch.program));t.insert("args",value(toml_array(&launch.args)));
        Change::Update
    }else{
        let mut t=Table::new();t.insert("command",value(&launch.program));t.insert("args",value(toml_array(&launch.args)));
        servers.insert(SERVER,Item::Table(t));if exists{Change::Insert}else{Change::Create}
    };
    Ok((change,doc.to_string()))
}
fn merge_json(client:Client,old:&str,exists:bool,launch:&Launch)->Result<(Change,String)>{
    let new_entry=client.json_entry(launch);
    if old.trim().is_empty(){
        return Ok((if exists{Change::Insert}else{Change::Create},launch.snippet(client)?));
    }
    // Strict JSON is intentional. JSON-with-comments or malformed content is never reformatted or overwritten.
    let parsed:Value=serde_json::from_str(old).map_err(|_|"Existing client JSON could not be parsed. It may contain comments or trailing commas; use the client editor and copy the snippet. Nothing was changed.".to_string())?;
    if !parsed.is_object(){return Err("Client JSON must contain a top-level object. Use manual setup.".into())}
    let bytes=old.as_bytes();let root=skip_ws(bytes,0);
    let (server_span,root_last,root_close)=member(bytes,root,"mcpServers")?;
    let (change,out)=if let Some((begin,end))=server_span{
        if bytes.get(begin)!=Some(&b'{'){return Err("Client mcpServers is not an object; use manual setup.".into())}
        let (span,last,close)=member(bytes,begin,SERVER)?;
        debug_assert!(close<end);
        if let Some((a,b))=span{
            let mut entry:Value=serde_json::from_slice(&bytes[a..b]).map_err(|e|e.to_string())?;
            let obj=entry.as_object_mut().ok_or_else(conflict)?;
            if obj.contains_key("url")||obj.get("type").and_then(Value::as_str).is_some_and(|t|!matches!(t,"stdio"|"local"))||!our_command(obj.get("command").and_then(Value::as_str)){return Err(conflict())}
            if obj.get("command")==new_entry.get("command")&&obj.get("args")==new_entry.get("args"){return Ok((Change::Unchanged,old.into()))}
            obj.insert("command".into(),new_entry["command"].clone());
            obj.insert("args".into(),new_entry["args"].clone());
            // Additional environment, tool allowlists and approval options remain unchanged.
            let replacement=pretty(&entry,4)?;
            (Change::Update,format!("{}{}{}",&old[..a],replacement,&old[b..]))
        }else{(Change::Insert,insert(old,begin,last,SERVER,&new_entry,4)?)}
    }else{
        let mut servers=serde_json::Map::new();servers.insert(SERVER.into(),new_entry);
        debug_assert!(root_close<bytes.len());
        (Change::Insert,insert(old,root,root_last,"mcpServers",&Value::Object(servers),2)?)
    };
    // Check the surgical edit before presenting the review. Unrelated JSON is byte-for-byte retained.
    let checked:Value=serde_json::from_str(&out).map_err(|_|"Could not safely merge the client JSON; use manual setup.".to_string())?;
    let mut expected=parsed.clone();
    let entry=&mut expected["mcpServers"];
    if entry.is_null(){*entry=serde_json::json!({});}
    if change==Change::Update{
        entry[SERVER]["command"]=checked["mcpServers"][SERVER]["command"].clone();
        entry[SERVER]["args"]=checked["mcpServers"][SERVER]["args"].clone();
    }else{entry[SERVER]=checked["mcpServers"][SERVER].clone();}
    if expected!=checked{return Err("Client JSON merge changed unrelated settings; use manual setup.".into())}
    Ok((change,out))
}
fn pretty(v:&Value,depth:usize)->Result<String>{serde_json::to_string_pretty(v).map(|s|s.replace('\n',&format!("\n{}"," ".repeat(depth)))).map_err(|e|e.to_string())}
fn insert(old:&str,start:usize,last:Option<usize>,key:&str,v:&Value,depth:usize)->Result<String>{
    let idx=last.unwrap_or(start+1);let pad=" ".repeat(depth);
    let key=serde_json::to_string(key).map_err(|e|e.to_string())?;
    let mut piece=format!("{}\n{pad}{key}: {}",if last.is_some(){","}else{""},pretty(v,depth)?);
    // Existing whitespace between the last value and '}' belongs to the original file.
    if last.is_none()&&old.as_bytes().get(idx)==Some(&b'}'){piece.push_str(&format!("\n{}"," ".repeat(depth.saturating_sub(2))));}
    Ok(format!("{}{}{}",&old[..idx],piece,&old[idx..]))
}
fn skip_ws(s:&[u8],mut i:usize)->usize{while s.get(i).is_some_and(u8::is_ascii_whitespace){i+=1;}i}
fn string_end(s:&[u8],mut i:usize)->Result<usize>{
    if s.get(i)!=Some(&b'"'){return Err("Expected JSON string.".into())}i+=1;
    while let Some(c)=s.get(i){match c{b'\\'=>i=i.saturating_add(2),b'"'=>return Ok(i+1),_=>i+=1}}
    Err("Unterminated JSON string.".into())
}
fn value_end(s:&[u8],mut i:usize)->Result<usize>{
    match s.get(i){
        Some(b'"')=>string_end(s,i),
        Some(b'{'|b'[')=>{
            let mut depth=0usize;
            while let Some(c)=s.get(i){match c{b'"'=>{i=string_end(s,i)?;continue},b'{'|b'['=>depth+=1,b'}'|b']'=>{depth=depth.checked_sub(1).ok_or("Invalid JSON nesting.")?;if depth==0{return Ok(i+1)}},_=>{}}i+=1}
            Err("Unterminated JSON value.".into())
        }
        _=>{let start=i;while let Some(c)=s.get(i){if c.is_ascii_whitespace()||matches!(c,b','|b'}'|b']'){break}i+=1}if i==start{Err("Missing JSON value.".into())}else{Ok(i)}}
    }
}
type Span=(usize,usize);
/// The JSON document has already been parsed. Find the precise byte locations of a single member and final value.
fn member(s:&[u8],start:usize,want:&str)->Result<(Option<Span>,Option<usize>,usize)>{
    if s.get(start)!=Some(&b'{'){return Err("Expected JSON object.".into())}
    let mut i=skip_ws(s,start+1);let mut found=None;let mut last=None;
    while s.get(i)!=Some(&b'}'){
        let key_end=string_end(s,i)?;
        let key:String=serde_json::from_slice(&s[i..key_end]).map_err(|e|e.to_string())?;
        i=skip_ws(s,key_end);if s.get(i)!=Some(&b':'){return Err("Invalid JSON object.".into())}
        let a=skip_ws(s,i+1);let b=value_end(s,a)?;
        if key==want{if found.is_some(){return Err(format!("Duplicate {want} configuration keys; use manual setup."))}found=Some((a,b))}
        last=Some(b);i=skip_ws(s,b);match s.get(i){Some(b',')=>i=skip_ws(s,i+1),Some(b'}')=>break,_=>return Err("Invalid JSON object.".into())}
    }
    Ok((found,last,i))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn launch()->Launch{Launch{program:"/tmp/Ứng dụng O'Brien/headroom-mcp".into(),args:vec!["--root".into(),"/tmp/Nhạc riêng $HOME;{}".into()],root:"/tmp/Nhạc riêng $HOME;{}".into(),library:None}}
    #[test] fn json_inserts_without_rewriting_other_bytes(){
        let old="{\n  \"appearance\": {\"theme\":\"dark\"},\n  \"mcpServers\": { \"different\": {\"url\":\"https://example.invalid\",\"token\":\"{x}\\\"\"} }\n}\n";
        let (c,out)=merge_json(Client::Claude,old,true,&launch()).unwrap();assert_eq!(c,Change::Insert);assert!(out.contains("\"appearance\": {\"theme\":\"dark\"}"));assert!(out.contains("\"different\": {\"url\":\"https://example.invalid\",\"token\":\"{x}\\\"\"}"));
        let x:Value=serde_json::from_str(&out).unwrap();assert_eq!(x["mcpServers"][SERVER]["args"],serde_json::json!(launch().args));
        assert_eq!(merge_json(Client::Claude,&out,true,&launch()).unwrap(),(Change::Unchanged,out.clone()));
        let mut update=launch();update.args[1]="/other".into();
        let (c,out)=merge_json(Client::Claude,&out,true,&update).unwrap();assert_eq!(c,Change::Update);assert!(out.contains("\"appearance\": {\"theme\":\"dark\"}"));
        assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["mcpServers"][SERVER]["args"][1],"/other");
    }
    #[test] fn client_expansion_cannot_silently_change_scope(){
        assert!(launch().snippet(Client::Copilot).is_err());
        let mut l=launch();l.args[1]="${HOME}/projects".into();assert!(l.snippet(Client::Cursor).is_err());
    }
    #[test] fn json_top_level_and_conflicts(){
        let (_,out)=merge_json(Client::Copilot,"{\"a\":1}",true,&launch()).unwrap();let v:Value=serde_json::from_str(&out).unwrap();assert_eq!(v["a"],1);assert_eq!(v["mcpServers"][SERVER]["type"],"stdio");assert_eq!(v["mcpServers"][SERVER]["tools"],serde_json::json!(["*"]));
        assert!(merge_json(Client::Claude,"{\"mcpServers\": {\"headroom\":{\"command\":\"other\"}}}",true,&launch()).is_err());
        assert!(merge_json(Client::Claude,"{\"mcpServers\": {},\"mcpServers\": {}}",true,&launch()).is_err());
        assert!(merge_json(Client::Claude,"{// settings\n}",true,&launch()).is_err());
        assert!(merge_json(Client::Claude,"{\"mcpServers\":[]}",true,&launch()).is_err());
        let old="{\"mcpServers\":{\"headroom\":{\"command\":\"/old/headroom-mcp\",\"args\":[],\"tools\":[\"safe\"],\"env\":{\"KEY\":\"secret\"}}}}";
        let (_,out)=merge_json(Client::Copilot,old,true,&launch()).unwrap();let v:Value=serde_json::from_str(&out).unwrap();assert_eq!(v["mcpServers"][SERVER]["tools"],serde_json::json!(["safe"]));assert_eq!(v["mcpServers"][SERVER]["env"]["KEY"],"secret");
    }
    #[test] fn toml_comments_preserved_and_scoped_update(){
        let old="# personal\nmodel = \"sample\"\n[mcp_servers.other]\ncommand = \"other\" # leave this\n";
        let (c,out)=merge_toml(old,true,&launch()).unwrap();assert_eq!(c,Change::Insert);assert!(out.contains("# personal"));assert!(out.contains("command = \"other\" # leave this"));
        assert_eq!(merge_toml(&out,true,&launch()).unwrap(),(Change::Unchanged,out.clone()));
        let old="[mcp_servers.headroom]\ncommand=\"/old/headroom-mcp\"\nargs=[]\nrequired=false # keep\n";
        let (c,out)=merge_toml(old,true,&launch()).unwrap();assert_eq!(c,Change::Update);assert!(out.contains("required=false # keep"));
        assert!(merge_toml("[mcp_servers.headroom]\nurl=\"https://example.invalid\"\n",true,&launch()).is_err());
        assert!(merge_toml("broken = [",true,&launch()).is_err());
    }
    struct TestDir(PathBuf);
    impl TestDir{fn new()->Self{let p=std::env::temp_dir().join(format!("headroom-setup-test-{}-{}",std::process::id(),SERIAL.fetch_add(1,Ordering::Relaxed)));fs::create_dir(&p).unwrap();Self(p)}}
    impl Drop for TestDir{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    #[test] fn actual_atomic_publish_backup_and_stale_review(){
        let d=TestDir::new();let target=d.0.join("config space.json");
        let det=Detection{client:Client::Claude,target:Some(target.clone()),found:true};
        let old=b"{\"theme\": \"light\", \"mcpServers\": {}}";fs::write(&target,old).unwrap();
        let plan=prepare(&det,&launch()).unwrap();assert_eq!(plan.change,Change::Insert);assert!(plan.will_backup());assert_eq!(fs::read(&target).unwrap(),old);
        let published=plan.apply().unwrap();assert_eq!(fs::read(published.backup.unwrap()).unwrap(),old);
        assert_eq!(prepare(&det,&launch()).unwrap().change,Change::Unchanged);
        let mut l=launch();l.args[1]="/changed".into();let plan=prepare(&det,&l).unwrap();fs::write(&target,b"{\"new_setting\": true}").unwrap();assert!(plan.apply().is_err());assert_eq!(fs::read(&target).unwrap(),b"{\"new_setting\": true}");
        let new_path=d.0.join("newdir/codex.toml");let det=Detection{client:Client::Codex,target:Some(new_path.clone()),found:true};
        let p=prepare(&det,&launch()).unwrap();assert_eq!(p.change,Change::Create);assert!(!new_path.exists());p.apply().unwrap();assert!(new_path.is_file());
    }
    #[cfg(unix)]
    #[test] fn reject_symlink_configuration(){
        let d=TestDir::new();let actual=d.0.join("actual");fs::write(&actual,b"{}").unwrap();
        let link=d.0.join("mcp.json");std::os::unix::fs::symlink(&actual,&link).unwrap();
        assert!(prepare(&Detection{client:Client::Cursor,target:Some(link),found:true},&launch()).is_err());
        assert_eq!(fs::read(actual).unwrap(),b"{}");
    }
}
