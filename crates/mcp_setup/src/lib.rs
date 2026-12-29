//! Local companion setup. No discovery, subprocesses, sockets or file writes until called by the UI.
mod config;
mod probe;
pub use config::{Change, Plan, Published, prepare};
pub use probe::{Health, probe};

use serde_json::{Value, json};
use std::{env, fs, path::{Path, PathBuf}};

pub type Result<T> = std::result::Result<T, String>;
pub const SERVER: &str = "headroom";
pub const BINARY: &str = if cfg!(windows) { "headroom-mcp.exe" } else { "headroom-mcp" };

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Client { Codex, Claude, Cursor, Copilot, Other }
impl Client {
    pub const ALL: [Self; 5] = [Self::Codex, Self::Claude, Self::Cursor, Self::Copilot, Self::Other];
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex / ChatGPT local",
            Self::Claude => "Claude Desktop",
            Self::Cursor => "Cursor",
            Self::Copilot => "GitHub Copilot (VS Code / CLI)",
            Self::Other => "Other local MCP client",
        }
    }
    pub fn is_manual(self) -> bool { self == Self::Other }
    fn document_key(self) -> &'static str { if self == Self::Codex { "mcp_servers" } else { "mcpServers" } }
    pub fn config_path(self, home: &Path, config_dir: &Path, codex_home: Option<&Path>, copilot_home: Option<&Path>) -> Option<PathBuf> {
        Some(match self {
            Self::Codex => codex_home.map(Path::to_owned).unwrap_or_else(|| home.join(".codex")).join("config.toml"),
            Self::Claude => config_dir.join("Claude/claude_desktop_config.json"),
            Self::Cursor => home.join(".cursor/mcp.json"),
            Self::Copilot => copilot_home.map(Path::to_owned).unwrap_or_else(|| home.join(".copilot")).join("mcp-config.json"),
            Self::Other => return None,
        })
    }
    fn json_entry(self, launch: &Launch) -> Value {
        let mut e = json!({"command":launch.program, "args":launch.args});
        if self == Self::Copilot { e["type"] = json!("stdio"); e["tools"] = json!(["*"]); }
        e
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detection {
    pub client: Client, pub target: Option<PathBuf>,
    /// The default configuration directory or an executable was found. Not proof of a live client connection.
    pub found: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Discovery {
    pub binary: Option<PathBuf>,
    pub clients: Vec<Detection>,
}
impl Discovery {
    pub fn for_client(&self, c: Client) -> Option<&Detection> { self.clients.iter().find(|d|d.client==c) }
}
fn absolute_env(name: &str) -> Option<PathBuf> {
    env::var_os(name).map(PathBuf::from).filter(|p|p.is_absolute())
}
fn home() -> Option<PathBuf> { env::home_dir().filter(|p|p.is_absolute()) }
fn path_program(names: &[&str]) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths).filter(|p|p.is_absolute()).flat_map(|p|names.iter().map(move|n|p.join(n)))
        .find(|p| fs::metadata(p).is_ok_and(|m|m.is_file()))
}
fn local_installed(home: &Path, names: &[&str]) -> bool {
    names.iter().any(|n|home.join(".local/bin").join(n).is_file()) ||
    path_program(names).is_some()
}
pub fn find_binary() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(app)=env::current_exe() && let Some(dir)=app.parent() { candidates.push(dir.join(BINARY)); }
    if let Some(h)=home() { candidates.push(h.join(".local/bin").join(BINARY)); }
    #[cfg(windows)] if let Some(d)=absolute_env("LOCALAPPDATA") { candidates.push(d.join("Programs/Headroom").join(BINARY)); }
    if let Some(p)=path_program(&[BINARY]) { candidates.push(p); }
    candidates.iter().find_map(|p|validate_binary(p).ok())
}
pub fn discover() -> Discovery {
    let binary=find_binary();
    let Some(h)=home() else { return Discovery{binary,clients:Client::ALL.into_iter().map(|client|Detection{client,target:None,found:false}).collect()} };
    let config=if cfg!(windows){absolute_env("APPDATA").unwrap_or_else(||h.join("AppData/Roaming"))} else {absolute_env("XDG_CONFIG_HOME").unwrap_or_else(||h.join(".config"))};
    let codex=absolute_env("CODEX_HOME");let copilot=absolute_env("COPILOT_HOME");
    let clients=Client::ALL.into_iter().map(|client|{
        let target=client.config_path(&h,&config,codex.as_deref(),copilot.as_deref());
        let parent_found=target.as_ref().and_then(|p|p.parent()).is_some_and(Path::is_dir);
        let exe_found=match client {
            Client::Codex=>local_installed(&h,if cfg!(windows){&["codex.exe","codex.cmd"]}else{&["codex"]}),
            Client::Claude=>local_installed(&h,if cfg!(windows){&["Claude.exe","claude.exe"]}else{&["claude-desktop","Claude"]}),
            Client::Cursor=>local_installed(&h,if cfg!(windows){&["Cursor.exe","cursor.cmd"]}else{&["cursor"]}),
            Client::Copilot=>local_installed(&h,if cfg!(windows){&["copilot.exe","copilot.cmd"]}else{&["copilot"]}),
            Client::Other=>false,
        };
        #[cfg(windows)] let exe_found=exe_found||absolute_env("LOCALAPPDATA").is_some_and(|d|match client{
            Client::Claude=>["Programs/Claude/Claude.exe","AnthropicClaude/Claude.exe","Microsoft/WindowsApps/Claude.exe"].iter().any(|p|d.join(p).is_file()),
            Client::Cursor=>["Programs/cursor/Cursor.exe","Programs/Cursor/Cursor.exe"].iter().any(|p|d.join(p).is_file()),
            Client::Codex=>["Programs/Codex/codex.exe","Microsoft/WindowsApps/codex.exe"].iter().any(|p|d.join(p).is_file()),
            _=>false,
        });
        Detection{client,target,found:parent_found||exe_found}
    }).collect();
    Discovery{binary,clients}
}
pub fn validate_binary(path: &Path) -> Result<PathBuf> {
    // Never execute an arbitrary command entered into the app. The user selects the dedicated companion.
    let named=path.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.eq_ignore_ascii_case(BINARY));
    if !named {return Err(format!("Choose the {BINARY} executable."))}
    let p=fs::canonicalize(path).map_err(|e| format!("MCP executable not found: {e}"))?;
    let m=fs::metadata(&p).map_err(|e|e.to_string())?;
    if !m.is_file(){return Err("MCP executable must be a regular file.".into())}
    #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;if m.permissions().mode()&0o111==0{return Err("MCP file is not executable.".into())}}
    // A symlink named headroom-mcp must still resolve to that companion rather than an unrelated executable.
    if !p.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.eq_ignore_ascii_case(BINARY)){return Err(format!("MCP executable resolves to another file; choose an actual {BINARY}."))}
    Ok(p)
}
pub fn validate_root(path: &Path) -> Result<PathBuf> {
    let p=fs::canonicalize(path).map_err(|e|format!("Project folder not found: {e}"))?;
    if !p.is_dir(){return Err("Choose an existing project folder.".into())}
    if p.parent().is_none()||home().and_then(|h|fs::canonicalize(h).ok()).is_some_and(|h|h==p) {
        return Err("Choose a dedicated project folder, not a whole drive or your home folder.".into())
    }
    Ok(p)
}
fn path_utf8(p:&Path)->Result<String>{p.to_str().map(str::to_owned).ok_or_else(||"This path is not valid Unicode.".into())}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch { pub program: String, pub args: Vec<String>, pub root: PathBuf, pub library: Option<PathBuf> }
impl Launch {
    pub fn new(binary:&Path,root:&Path,library:Option<&Path>)->Result<Self>{
        let binary=validate_binary(binary)?;let root=validate_root(root)?;
        let library=library.map(|p|fs::canonicalize(p).map_err(|e|format!("Sound library not found: {e}"))).transpose()?;
        if library.as_ref().is_some_and(|p|!p.is_dir()){return Err("Sound library must be a folder.".into())}
        let mut args=vec!["--root".into(),path_utf8(&root)?];
        if let Some(p)=&library{args.extend(["--library".into(),path_utf8(p)?]);}
        Ok(Self{program:path_utf8(&binary)?,args,root,library})
    }
    fn validate_client_paths(&self,client:Client)->Result<()> {
        let ambiguous=std::iter::once(&self.program).chain(&self.args).any(|s|s.contains("${") || client==Client::Copilot&&s.contains('$'));
        if ambiguous {return Err("This client can expand environment-variable syntax in paths. Choose an absolute path without that syntax, or configure it manually after checking the client's expansion rules.".into())}
        Ok(())
    }
    pub fn snippet(&self,client:Client)->Result<String>{
        self.validate_client_paths(client)?;
        if client==Client::Codex {
            let mut doc=toml_edit::DocumentMut::new();
            let mut entry=toml_edit::Table::new();
            entry["command"]=toml_edit::value(&self.program);
            entry["args"]=toml_edit::value(toml_array(&self.args));
            let mut servers=toml_edit::Table::new();servers.set_implicit(true);servers.insert(SERVER,toml_edit::Item::Table(entry));
            doc.as_table_mut().insert(client.document_key(),toml_edit::Item::Table(servers));
            Ok(doc.to_string())
        } else {
            let mut servers=serde_json::Map::new();servers.insert(SERVER.into(),client.json_entry(self));
            let mut doc=serde_json::Map::new();doc.insert(client.document_key().into(),Value::Object(servers));
            serde_json::to_string_pretty(&Value::Object(doc)).map(|s|s+"\n").map_err(|e|e.to_string())
        }
    }
    /// This is display/copy only. Every spawned process uses the program and argument vector directly.
    pub fn copy_command(&self,client:Client)->String {
        let mut args=Vec::new();
        if client==Client::Codex {
            args.extend(["codex".to_owned(),"mcp".into(),"add".into(),SERVER.into(),"--".into()]);
        }
        args.push(self.program.clone());args.extend(self.args.iter().cloned());
        shell_command(&args,cfg!(windows))
    }
}
fn toml_array(args:&[String])->toml_edit::Array{let mut a=toml_edit::Array::new();for s in args{a.push(s.as_str());}a}
fn shell_command(args:&[String],windows:bool)->String{
    let quoted=args.iter().map(|s|if windows{format!("'{}'",s.replace('\'',"''"))}else{format!("'{}'",s.replace('\'',"'\"'\"'"))}).collect::<Vec<_>>().join(" ");
    if windows {format!("& {quoted}")} else {quoted}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn exact_client_locations(){
        let h=PathBuf::from("/home/test space");let c=h.join(".config");
        assert_eq!(Client::Codex.config_path(&h,&c,None,None),Some(h.join(".codex/config.toml")));
        assert_eq!(Client::Codex.config_path(&h,&c,Some(&h.join("custom")),None),Some(h.join("custom/config.toml")));
        assert_eq!(Client::Claude.config_path(&h,&c,None,None),Some(c.join("Claude/claude_desktop_config.json")));
        assert_eq!(Client::Cursor.config_path(&h,&c,None,None),Some(h.join(".cursor/mcp.json")));
        assert_eq!(Client::Copilot.config_path(&h,&c,None,Some(&h.join("other"))),Some(h.join("other/mcp-config.json")));
        assert_eq!(Client::Other.config_path(&h,&c,None,None),None);
    }
    #[test] fn quoting_preserves_spaces_and_unicode(){
        let args=vec!["/tmp/Ứng dụng O'Brien/headroom-mcp".into(),"--root".into(),"/tmp/nhạc $HOME;*".into()];
        assert_eq!(shell_command(&args,false),"'/tmp/Ứng dụng O'\"'\"'Brien/headroom-mcp' '--root' '/tmp/nhạc $HOME;*'");
        assert_eq!(shell_command(&args,true),"& '/tmp/Ứng dụng O''Brien/headroom-mcp' '--root' '/tmp/nhạc $HOME;*'");
    }
}
