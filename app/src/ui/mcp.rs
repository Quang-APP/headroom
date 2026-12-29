//! Local MCP settings. Reuses the normal Settings layout; no server outside an explicit health check.
use super::{dialogs::{big, foot, line}, icons, theme::*, widgets::*};
use crate::{i18n::tr, studio::{Asked, Mail, Studio}};
use egui::{Align, Layout, Ui};
use mcp_setup::{Change,Client,Discovery,Health,Launch,Plan,Published,Result};
use std::{path::PathBuf,sync::{Arc,atomic::{AtomicBool,Ordering},mpsc},thread};

#[derive(Clone,Copy,PartialEq,Eq)]
enum Work{Discover,Probe,Review,Apply}
enum Answer{Discovery(Discovery),Probe(Result<Health>),Review(Result<Plan>),Apply(Result<Published>)}
struct Worker{kind:Work,rx:mpsc::Receiver<Answer>,stop:Arc<AtomicBool>}
impl Drop for Worker{fn drop(&mut self){self.stop.store(true,Ordering::Relaxed)}}

pub struct Setup {
    client:Client, discovery:Option<Discovery>, binary:Option<PathBuf>,
    suggestion:Option<PathBuf>, root:Option<PathBuf>, library:Option<PathBuf>, use_library:bool,
    launch:Option<Launch>, launch_error:Option<String>, snippet:String, pending:Option<Plan>,
    health:Option<Health>, published:Option<Published>, error:Option<String>, worker:Option<Worker>, client_open:bool, details:bool, show_result:bool, fresh:bool,
}
impl Setup {
    pub fn start(ctx:&egui::Context,suggestion:Option<PathBuf>,library:PathBuf)->Self{
        let library=library.is_dir().then_some(library);
        let mut s=Self{client:Client::Codex,discovery:None,binary:None,suggestion,root:None,use_library:library.is_some(),library,launch:None,launch_error:None,snippet:String::new(),pending:None,health:None,published:None,error:None,worker:None,client_open:false,details:false,show_result:false,fresh:true};
        s.refresh(ctx);s
    }
    fn run(&mut self,ctx:&egui::Context,kind:Work,f:impl FnOnce(Arc<AtomicBool>)->Answer+Send+'static){
        if self.worker.is_some(){return}
        let (tx,rx)=mpsc::channel();let stop=Arc::new(AtomicBool::new(false));let flag=stop.clone();let ui=ctx.clone();
        match thread::Builder::new().name("headroom-mcp-setup".into()).spawn(move||{let result=f(flag);let _=tx.send(result);ui.request_repaint();}){
            Ok(_)=>self.worker=Some(Worker{kind,rx,stop}),
            Err(e)=>self.error=Some(e.to_string()),
        }
    }
    fn refresh(&mut self,ctx:&egui::Context){self.error=None;self.run(ctx,Work::Discover,|_|Answer::Discovery(mcp_setup::discover()))}
    pub fn pick_root(&mut self,path:PathBuf){if self.worker.is_none(){self.root=Some(path);self.changed();}}
    pub fn pick_binary(&mut self,path:PathBuf){if self.worker.is_none(){self.binary=Some(path);self.changed();}}
    fn changed(&mut self){
        self.pending=None;self.health=None;self.published=None;self.error=None;self.show_result=false;self.launch_error=None;self.launch=None;self.snippet.clear();
        if let (Some(bin),Some(root))=(&self.binary,&self.root){
            match Launch::new(bin,root,if self.use_library{self.library.as_deref()}else{None}){
                Ok(l)=>{match l.snippet(self.client){Ok(text)=>self.snippet=text,Err(e)=>self.launch_error=Some(e)} self.launch=Some(l)}
                Err(e)=>self.launch_error=Some(e),
            }
        }
    }
    fn change_client(&mut self,c:Client){if self.client!=c{self.client=c;self.changed();}}
    fn poll(&mut self){
        let message=match self.worker.as_ref().map(|w|w.rx.try_recv()){
            Some(Ok(v))=>Some(v),
            Some(Err(mpsc::TryRecvError::Disconnected))=>{self.error=Some(tr("The setup task ended unexpectedly. Please try again.").into());self.worker=None;self.show_result=true;None},
            _=>None,
        };
        if let Some(v)=message{
            self.worker=None;
            match v{
                Answer::Discovery(d)=>{if self.binary.is_none()||self.binary.as_ref().is_some_and(|p|mcp_setup::validate_binary(p).is_err()){self.binary=d.binary.clone();}self.discovery=Some(d);self.changed();}
                Answer::Probe(Ok(h))=>{self.health=Some(h);self.error=None;self.show_result=true;}
                Answer::Probe(Err(e))=>{self.health=None;self.error=Some(e);self.show_result=true;}
                Answer::Review(Ok(p))=>{self.pending=Some(p);self.error=None;}
                Answer::Review(Err(e))=>{self.error=Some(e);self.show_result=true;},
                Answer::Apply(Ok(p))=>{self.published=Some(p);self.error=None;self.show_result=true;}
                Answer::Apply(Err(e))=>{self.error=Some(e);self.show_result=true;},
            }
        }
    }
    fn test(&mut self,ctx:&egui::Context){
        self.error=None;self.health=None;
        if let Some(l)=self.launch.clone(){self.run(ctx,Work::Probe,move|stop|Answer::Probe(mcp_setup::probe(&l,&stop)));}
    }
    fn review(&mut self,ctx:&egui::Context){
        self.error=None;self.published=None;
        let Some(launch)=self.launch.clone()else{return};
        let Some(d)=self.discovery.as_ref().and_then(|d|d.for_client(self.client)).cloned()else{return};
        self.run(ctx,Work::Review,move|_|Answer::Review(mcp_setup::prepare(&d,&launch)));
    }
    fn apply(&mut self,ctx:&egui::Context){
        self.error=None;
        let Some(plan)=self.pending.take()else{return};
        self.run(ctx,Work::Apply,move|_|Answer::Apply(plan.apply()));
    }
}

enum Action { None, PickRoot, PickBinary, Back, Close }

fn path_text(ui: &mut Ui, path: Option<&std::path::Path>, none: &str) {
    let text = path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| none.into());
    ui.add(egui::Label::new(egui::RichText::new(text).font(font(12.0)).color(theme().dim)).wrap().selectable(true));
}
fn value(ui: &mut Ui, s: &str) {
    ui.add(egui::Label::new(egui::RichText::new(s).font(font(13.0))).wrap());
}
fn client_name(c: Client) -> &'static str {
    match c { Client::Other => tr("Other local MCP client"), _ => c.name() }
}
fn client_help(c: Client) -> &'static str { match c {
    Client::Codex => tr("Restart Codex. In the CLI, use codex mcp list or /mcp. ChatGPT web cannot launch local stdio servers."),
    Client::Claude => tr("Quit and reopen Claude Desktop. Manual setup: Settings → Developer → Edit Config."),
    Client::Cursor => tr("Restart Cursor and check MCP servers in Cursor Settings."),
    Client::Copilot => tr("Restart Copilot CLI or the local Copilot agent session."),
    Client::Other => tr("Merge the snippet into your client's configuration, then restart it."),
} }
fn status(ui: &mut Ui, s: &str, good: bool) {
    let t = theme();
    ui.add(egui::Label::new(egui::RichText::new(s).font(font(12.0)).color(if good {t.good} else {t.bad})).wrap());
}
fn path_row(ui: &mut Ui, name: &str, path: Option<&std::path::Path>, none: &str) {
    line(ui, name, |ui| { path_text(ui, path, none); });
}
fn client_picker(ui: &mut Ui, s: &mut Setup, busy: bool) {
    line(ui, tr("AI client"), |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            let width = ui.available_width().min(300.0);
            if drop_button_limit(ui, None, client_name(s.client), tr("Choose a local AI client"), width).clicked() {
                s.client_open = !s.client_open;
            }
        });
    });
    if s.client_open {
        // Keep the menu in the scrolling dialog. A popup around the bottom of a small
        // modal can be covered by that modal's foreground layer.
        ui.horizontal(|ui| {
            ui.add_space(156.0);
            ui.vertical(|ui| {
                ui.set_max_width(300.0); ui.set_width(300.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_enabled_ui(!busy,|ui|{
                    for c in Client::ALL {
                        if item_on(ui, None, client_name(c), "", s.client == c).clicked() {
                            s.change_client(c); s.client_open = false;
                        }
                    }
                });
            });
        });
    }
    if s.client.is_manual() {
        note(ui, tr("Manual configuration. Copy the snippet below."));
    } else if let Some(d) = s.discovery.as_ref().and_then(|d| d.for_client(s.client)) {
        if !d.found { note(ui, tr("Client not detected. Install or open it, then refresh.")); }
    } else { note(ui, tr("Detecting local clients…")); }
}
fn connection(ui: &mut Ui, s: &mut Setup) {
    if let Some(h) = &s.health {
        status(ui, tr("Connection test passed"), true);
        note(ui, &format!("MCP {} · {} · {} {} · {} ms",h.version,h.protocol,h.tools,tr("tools"),h.elapsed_ms));
        note(ui, tr("Scope verified; companion exited. The AI client still needs to connect."));
        if h.version != crate::VERSION {
            note(ui, tr("Companion version differs from Headroom. Update both from the same package."));
        }
    }
    if let Some(p) = &s.published {
        status(ui, if p.change == Change::Unchanged {tr("Already configured")} else {tr("Configuration saved")}, true);
        if let Some(b) = &p.backup { path_row(ui,tr("Backup"),Some(b),""); }
        note(ui, client_help(s.client));
    }
    if let Some(e) = &s.launch_error { status(ui,e,false); }
    if let Some(e) = &s.error { status(ui,e,false); }
}
fn details(ui: &mut Ui, s: &mut Setup) {
    if !s.details { return; }
    path_row(ui, tr("Executable"), s.binary.as_deref(), tr("Companion not found"));
    if let Some(d) = s.discovery.as_ref().and_then(|d|d.for_client(s.client)) {
        path_row(ui,tr("Configuration file"),d.target.as_deref(),tr("Configuration location unavailable"));
    }
    if s.use_library { path_row(ui,tr("Sound library (read only)"),s.library.as_deref(),""); }
    if s.launch.is_some() && !s.snippet.is_empty() {
        note(ui,tr("Merge this snippet; do not replace the whole file."));
        let mut preview = s.snippet.as_str();
        let width = ui.available_width();
        egui::ScrollArea::vertical().id_salt("mcp-snippet").max_height(115.0).show(ui,|ui|{
            ui.add(egui::TextEdit::multiline(&mut preview).font(egui::TextStyle::Monospace).desired_width(width).interactive(false));
        });
        ui.horizontal_wrapped(|ui|{
            if button(ui,Some(icons::COPY),tr("Copy configuration"),false).clicked(){ui.ctx().copy_text(s.snippet.clone());}
            if button(ui,Some(icons::COPY),if s.client==Client::Codex{tr("Copy setup command")}else{tr("Copy launch command")},false).clicked(){
                if let Some(l)=&s.launch{ui.ctx().copy_text(l.copy_command(s.client));}
            }
        });
    }
    if s.published.is_none() { note(ui, client_help(s.client)); }
}
fn page(ui: &mut Ui, s: &mut Setup) -> Action {
    s.poll();
    let mut action = Action::None;
    let busy = s.worker.is_some(); let reviewing = s.pending.is_some();
    ui.horizontal(|ui|{
        big(ui,tr("AI / MCP"));
        ui.with_layout(Layout::right_to_left(Align::Center),|ui| {
            if small(ui,icons::X,false,tr("Close")).clicked(){action=Action::Close;}
        });
    });
    let height = (ui.ctx().content_rect().height() - 190.0).max(150.0);
    let area=egui::ScrollArea::vertical().id_salt("mcp-settings-scroll").auto_shrink([false,true]).max_height(height);
    let area=if std::mem::take(&mut s.fresh){area.vertical_scroll_offset(0.0)}else{area};
    area.show(ui,|ui|{
        if reviewing { review(ui,s); return; }
        title(ui,tr("Connection"));
        client_picker(ui,s,busy);
        line(ui,tr("Executable"),|ui|{
            ui.add_enabled_ui(!busy,|ui|{
                let n = s.binary.as_ref().and_then(|p|p.file_name()).and_then(|n|n.to_str()).unwrap_or(tr("Choose executable"));
                if button(ui,Some(icons::FOLDER),n,false).on_hover_text(tr("Choose executable")).clicked(){action=Action::PickBinary;}
                if small(ui,icons::SYNC,false,tr("Refresh detection")).clicked(){s.refresh(ui.ctx());}
            });
            if s.binary.is_none() {note(ui,tr("Companion not found"));}
        });
        note(ui,tr("Server starts only when the AI client connects."));
        rule(ui);
        title(ui,tr("Project access"));
        path_row(ui,tr("Project folder"),s.root.as_deref(),tr("No project folder selected"));
        line(ui,"",|ui|{
            ui.add_enabled_ui(!busy,|ui|{
                ui.horizontal_wrapped(|ui|{
                    if button(ui,Some(icons::FOLDER),tr("Choose…"),false).clicked(){action=Action::PickRoot;}
                    if let Some(p)=s.suggestion.clone(){
                        if button(ui,None,tr("Use current folder"),false).on_hover_text(p.display().to_string()).clicked(){s.pick_root(p);}
                    }
                });
            });
        });
        note(ui,tr("The AI can read and edit projects in this folder."));
        if s.library.is_some(){
            ui.add_enabled_ui(!busy,|ui|{
                let mut use_lib=s.use_library;
                if toggle(ui,&mut use_lib,tr("Allow read-only access to sound library")).changed(){s.use_library=use_lib;s.changed();}
            });
        }else{note(ui,tr("No installed sound library detected. Native instruments still work."));}
        rule(ui);
        let result=ui.scope(|ui|connection(ui,s));
        if std::mem::take(&mut s.show_result){result.response.scroll_to_me(Some(Align::Center));}
        ui.horizontal(|ui|{
            if small(ui,if s.details{icons::UP}else{icons::DOWN},s.details,tr("Configuration details")).clicked(){s.details=!s.details;}
            if ui.add(egui::Label::new(egui::RichText::new(tr("Configuration details")).font(font(13.0))).sense(egui::Sense::click())).clicked(){s.details=!s.details;}
        });
        details(ui,s);
    });
    rule(ui);
    if reviewing {
        foot(ui,|ui|{
            let change=s.pending.as_ref().map(|p|p.change);
            if change==Some(Change::Unchanged){
                if button(ui,None,tr("Done"),true).clicked(){
                    if let Some(p)=s.pending.take(){s.published=Some(Published{target:p.target,backup:None,change:p.change});s.show_result=true;}
                }
            }else if button(ui,Some(icons::CHECK),tr("Apply configuration"),true).clicked(){s.apply(ui.ctx());}
            if button(ui,None,tr("Cancel"),false).clicked(){s.pending=None;}
        });
    } else {
        ui.horizontal_wrapped(|ui|{
            if button(ui,None,tr("Back to settings"),false).clicked(){action=Action::Back;}
            if let Some(w)=&s.worker{
                ui.spinner();note(ui,match w.kind{Work::Discover=>tr("Detecting local clients…"),Work::Probe=>tr("Testing connection…"),Work::Review=>tr("Reviewing configuration…"),Work::Apply=>tr("Saving configuration…")});
                if w.kind==Work::Probe&&button(ui,None,tr("Cancel test"),false).clicked(){w.stop.store(true,Ordering::Relaxed);}
            }else{
                ui.add_enabled_ui(s.launch.is_some(),|ui|if button(ui,Some(icons::CHECK),tr("Test connection"),false).clicked(){s.test(ui.ctx());});
                let can_write=s.launch.is_some()&&!s.snippet.is_empty()&&s.discovery.as_ref().and_then(|d|d.for_client(s.client)).is_some_and(|d|d.found&&d.target.is_some())&&!s.client.is_manual();
                ui.add_enabled_ui(can_write,|ui|if button(ui,None,tr("Review configuration"),true).clicked(){s.review(ui.ctx());});
            }
        });
    }
    action
}
fn review(ui: &mut Ui, s: &Setup) {
    let Some(plan)=s.pending.as_ref()else{return};
    title(ui,tr("Review configuration"));
    line(ui,tr("AI client"),|ui|value(ui,client_name(plan.client)));
    path_row(ui,tr("Configuration file"),Some(&plan.target),"");
    if let Some(l)=&s.launch{
        path_row(ui,tr("Project folder"),Some(&l.root),"");
        if let Some(p)=&l.library{path_row(ui,tr("Sound library (read only)"),Some(p),"");}
    }
    rule(ui);
    value(ui,match plan.change {
        Change::Create=>tr("Create a new client configuration file."),
        Change::Insert=>tr("Add only the Headroom entry to the existing configuration."),
        Change::Update=>tr("Update the existing Headroom launch command and arguments; keep other settings."),
        Change::Unchanged=>tr("The selected client already has this exact Headroom configuration."),
    });
    if plan.will_backup(){note(ui,tr("The original file will be backed up before any change. Close the AI client first to avoid concurrent edits."));}
    if plan.change!=Change::Unchanged{note(ui,tr("Applying grants this client access to the selected project folder through Headroom MCP. Nothing runs until the client starts the server."));}
}
/// Called only when Asked::Mcp is open; closing it drops and cancels any probe.
pub fn dialog(ui:&mut Ui,st:&mut Studio)->bool{
    if st.mcp_setup.is_none(){
        let suggested=st.path.as_ref().and_then(|p|p.parent().map(PathBuf::from));
        st.mcp_setup=Some(Setup::start(ui.ctx(),suggested,crate::studio::library_dir()));
    }
    let action=page(ui,st.mcp_setup.as_mut().unwrap());
    match action{
        Action::None=>false,
        Action::Close=>true,
        Action::Back=>{st.asked=Some(Asked::Settings);st.mcp_setup=None;false},
        Action::PickRoot=>{
            let dir=st.mcp_setup.as_ref().and_then(|s|s.root.clone().or(s.suggestion.clone()));
            st.choose(desk::Ask{title:tr("Choose project folder").into(),save:false,folder:true,kinds:vec![],name:String::new(),dir},Mail::McpRoot);
            false
        }
        Action::PickBinary=>{
            let dir=st.mcp_setup.as_ref().and_then(|s|s.binary.as_ref()).and_then(|p|p.parent().map(PathBuf::from));
            st.choose(desk::Ask{title:tr("Choose executable").into(),save:false,folder:false,kinds:if cfg!(windows){vec![(tr("Executable").into(),vec!["exe"])]}else{vec![]},name:String::new(),dir},Mail::McpBinary);
            false
        }
    }
}
