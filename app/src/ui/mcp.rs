//! The local MCP setup wizard. It never runs a server except during an explicit health check.
use super::{icons, theme::*, widgets::*};
use crate::{i18n::tr, studio::{Asked, Mail, Studio}};
use egui::{Align, Layout, Ui, vec2};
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
    health:Option<Health>, published:Option<Published>, error:Option<String>, worker:Option<Worker>,
}
impl Setup {
    pub fn start(ctx:&egui::Context,suggestion:Option<PathBuf>,library:PathBuf)->Self{
        let library=library.is_dir().then_some(library);
        let mut s=Self{client:Client::Codex,discovery:None,binary:None,suggestion,root:None,use_library:library.is_some(),library,launch:None,launch_error:None,snippet:String::new(),pending:None,health:None,published:None,error:None,worker:None};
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
        self.pending=None;self.health=None;self.published=None;self.error=None;self.launch_error=None;self.launch=None;self.snippet.clear();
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
            Some(Err(mpsc::TryRecvError::Disconnected))=>{self.error=Some(tr("The setup task ended unexpectedly. Please try again.").into());self.worker=None;None},
            _=>None,
        };
        if let Some(v)=message{
            self.worker=None;
            match v{
                Answer::Discovery(d)=>{if self.binary.is_none()||self.binary.as_ref().is_some_and(|p|mcp_setup::validate_binary(p).is_err()){self.binary=d.binary.clone();}self.discovery=Some(d);self.changed();}
                Answer::Probe(Ok(h))=>{self.health=Some(h);self.error=None;}
                Answer::Probe(Err(e))=>{self.health=None;self.error=Some(e);}
                Answer::Review(Ok(p))=>{self.pending=Some(p);self.error=None;}
                Answer::Review(Err(e))=>self.error=Some(e),
                Answer::Apply(Ok(p))=>{self.published=Some(p);self.error=None;}
                Answer::Apply(Err(e))=>self.error=Some(e),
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

enum Action{None,PickRoot,PickBinary,Back,Close}
fn label(ui:&mut Ui,s:&str,c:egui::Color32){ui.add(egui::Label::new(egui::RichText::new(s).font(font(12.5)).color(c)).wrap());}
fn path_text(ui:&mut Ui,path:Option<&std::path::Path>,none:&str){
    let s=path.map(|p|p.to_string_lossy().into_owned()).unwrap_or_else(||none.into());
    ui.add(egui::Label::new(egui::RichText::new(s).font(font(12.0)).color(theme().dim)).wrap().selectable(true));
}
fn heading(ui:&mut Ui,n:&str){ui.add_space(3.0);ui.label(egui::RichText::new(n).font(bold(14.0)).color(theme().text));}
fn card(ui:&mut Ui,add:impl FnOnce(&mut Ui)){
    let t=theme();egui::Frame::new().fill(t.table).corner_radius(10).stroke(egui::Stroke::new(1.0,t.line)).inner_margin(10).show(ui,|ui|{ui.set_width(ui.available_width());add(ui);});
}
fn client_name(c:Client)->&'static str{match c{Client::Other=>tr("Other local MCP client"),_=>c.name()}}
fn client_help(c:Client)->&'static str{match c{
    Client::Codex=>tr("Restart your local Codex / ChatGPT session. Codex CLI: run codex mcp list or use /mcp. ChatGPT web cannot run a local stdio server."),
    Client::Claude=>tr("Completely quit and reopen Claude Desktop. For manual setup, open Settings → Developer → Edit Config."),
    Client::Cursor=>tr("Restart Cursor or reload its local agent session, then check the MCP servers in Cursor Settings. Approve the server if asked."),
    Client::Copilot=>tr("Restart the local Copilot CLI or the Copilot agent session in VS Code. Use Chat: Open Customizations → MCP Servers in the Copilot harness."),
    Client::Other=>tr("Merge this snippet into the local client's MCP configuration, then restart that client. Do not replace the whole configuration file."),
}}
fn status(ui:&mut Ui,s:&str,good:bool){
    let t=theme();let c=if good{t.good}else{t.bad};
    ui.horizontal_wrapped(|ui|{let (r,_)=ui.allocate_exact_size(vec2(18.0,18.0),egui::Sense::hover());(if good{icons::CHECK}else{icons::WARNING}).paint(ui.painter(),r.center(),16.0,true,c);label(ui,s,c);});
}
fn page(ui:&mut Ui,s:&mut Setup)->Action{
    s.poll();
    let mut action=Action::None;let t=theme();let busy=s.worker.is_some();let reviewing=s.pending.is_some();
    ui.horizontal(|ui|{
        ui.label(egui::RichText::new(tr("Connect to AI")).font(bold(21.0)));
        ui.with_layout(Layout::right_to_left(Align::Center),|ui|if small(ui,icons::X,false,tr("Close")).clicked(){action=Action::Close});
    });
    label(ui,tr("Headroom's local MCP companion starts on demand and exits when its AI client disconnects. It does not run in the background."),t.dim);
    let height=(ui.ctx().content_rect().height()-185.0).max(150.0);
    egui::ScrollArea::vertical().id_salt("mcp-setup-scroll").auto_shrink([false,true]).max_height(height).show(ui,|ui|{
        if reviewing {
            review_card(ui,s,&mut action);
            return
        }
        heading(ui,tr("1. Companion executable"));
        card(ui,|ui|{
            ui.horizontal_wrapped(|ui|{
                if s.binary.is_some(){status(ui,tr("Companion found"),true)}else{label(ui,tr("Companion not found"),t.dim)}
                ui.add_enabled_ui(!busy,|ui|{
                    if button(ui,Some(icons::FOLDER),tr("Choose executable"),false).clicked(){action=Action::PickBinary;}
                    if small(ui,icons::SYNC,false,tr("Refresh detection")).clicked(){s.refresh(ui.ctx());}
                });
            });
            path_text(ui,s.binary.as_deref(),tr("Install Headroom's package containing headroom-mcp, or choose the installed companion."));
        });
        heading(ui,tr("2. Project access"));
        card(ui,|ui|{
            label(ui,tr("Choose a dedicated folder for the projects the AI may read and edit. It cannot access other folders through Headroom MCP."),t.dim);
            path_text(ui,s.root.as_deref(),tr("No project folder selected"));
            ui.add_enabled_ui(!busy,|ui|{
                ui.horizontal_wrapped(|ui|{
                    if button(ui,Some(icons::FOLDER),tr("Choose project folder"),false).clicked(){action=Action::PickRoot;}
                    if let Some(path)=s.suggestion.clone(){
                        if button(ui,None,tr("Use current project folder"),false).on_hover_text(path.display().to_string()).clicked(){s.pick_root(path);}
                    }
                });
                if s.library.is_some(){
                    let mut use_lib=s.use_library;
                    if toggle(ui,&mut use_lib,tr("Allow read-only access to sound library")).changed(){s.use_library=use_lib;s.changed();}
                    if s.use_library{path_text(ui,s.library.as_deref(),"");}
                }else{note(ui,tr("No installed sound library detected. Native instruments still work."));}
            });
        });
        heading(ui,tr("3. AI client"));
        card(ui,|ui|{
            ui.add_enabled_ui(!busy,|ui|{
                label(ui,tr("Choose a local AI client"),t.dim);
                ui.horizontal_wrapped(|ui|{
                    for c in Client::ALL {
                        if button(ui,Some(if s.client==c{icons::CHECK}else{icons::LINK}),client_name(c),s.client==c).clicked(){s.change_client(c);}
                    }
                });
            });
            if s.client.is_manual(){note(ui,tr("Manual setup only. This client may use a different configuration format."))}
            else if let Some(d)=s.discovery.as_ref().and_then(|d|d.for_client(s.client)){
                if d.found{status(ui,tr("Client or configuration found"),true)}else{note(ui,tr("Client not detected. Copy the snippet or install/open the client, then refresh."))}
                label(ui,tr("Configuration file"),t.text);path_text(ui,d.target.as_deref(),tr("Configuration location unavailable"));
            }else{note(ui,tr("Detecting local clients…"));}
            label(ui,client_help(s.client),t.dim);
        });
        if let Some(e)=&s.launch_error{status(ui,e,false)}
        if let Some(h)=&s.health{
            card(ui,|ui|{status(ui,tr("Connection test passed"),true);
                label(ui,&format!("MCP {} · {} · {} {} · {} ms",h.version,h.protocol,h.tools,tr("tools"),h.elapsed_ms),t.text);
                note(ui,tr("Real handshake completed; project scope verified. The tested server exited cleanly. The AI client's own connection is not tested here.")); if h.version!=crate::VERSION{label(ui,tr("Companion version differs from Headroom. Update both from the same package."),t.dim);}
            });
        }
        if let Some(p)=&s.published{
            card(ui,|ui|{
                status(ui,if p.change==Change::Unchanged{tr("Already configured")}else{tr("Configuration saved")},true);
                path_text(ui,Some(&p.target),"");
                if let Some(b)=&p.backup{label(ui,tr("Original configuration backed up"),t.text);path_text(ui,Some(b),"");}
                label(ui,client_help(s.client),t.text);
            });
        }
        if let Some(e)=&s.error{card(ui,|ui|{status(ui,tr("Setup could not be completed"),false);label(ui,e,t.text);})}
        if s.launch.is_some()&&!s.snippet.is_empty(){
            heading(ui,tr("Configuration preview"));
            note(ui,tr("Only the Headroom entry is shown. Existing client settings are not displayed. Merge this snippet rather than replacing the whole file."));
            card(ui,|ui|{
                let mut preview=s.snippet.as_str();
                egui::ScrollArea::vertical().id_salt("mcp-config-preview").max_height(128.0).show(ui,|ui|{
                    ui.add(egui::TextEdit::multiline(&mut preview).font(egui::TextStyle::Monospace).desired_width(ui.available_width()).interactive(false).frame(egui::Frame::NONE));
                });
                ui.horizontal_wrapped(|ui|{
                    if button(ui,Some(icons::COPY),tr("Copy configuration"),false).clicked(){ui.ctx().copy_text(s.snippet.clone());}
                    if button(ui,Some(icons::COPY),if s.client==Client::Codex{tr("Copy setup command")}else{tr("Copy launch command")},false).clicked(){if let Some(l)=&s.launch{ui.ctx().copy_text(l.copy_command(s.client));}}
                });
            });
        }
    });
    rule(ui);
    if !reviewing {
        ui.horizontal_wrapped(|ui|{
            if button(ui,None,tr("Back to settings"),false).clicked(){action=Action::Back;}
            if let Some(w)=&s.worker{
                ui.spinner();note(ui,match w.kind{Work::Discover=>tr("Detecting local clients…"),Work::Probe=>tr("Testing connection…"),Work::Review=>tr("Reviewing configuration…"),Work::Apply=>tr("Saving configuration…")});
                if w.kind==Work::Probe&&button(ui,None,tr("Cancel test"),false).clicked(){w.stop.store(true,Ordering::Relaxed);}
            }else{
                ui.add_enabled_ui(s.launch.is_some(),|ui|if button(ui,Some(icons::CHECK),tr("Test connection"),false).clicked(){s.test(ui.ctx());});
                let can_write=s.launch.is_some()&&!s.snippet.is_empty()&&s.discovery.as_ref().and_then(|d|d.for_client(s.client)).is_some_and(|d|d.found&&d.target.is_some())&&!s.client.is_manual();
                ui.add_enabled_ui(can_write,|ui|if button(ui,Some(icons::LINK),tr("Review configuration"),true).clicked(){s.review(ui.ctx());});
            }
        });
    }
    action
}
fn review_card(ui:&mut Ui,s:&mut Setup,action:&mut Action){
    let Some(plan)=s.pending.as_ref()else{return};
    let change=plan.change;let target=plan.target.clone();let backup=plan.will_backup();let client=plan.client;
    heading(ui,tr("Review configuration"));
    card(ui,|ui|{
        label(ui,client_name(client),theme().text);
        label(ui,match change{Change::Create=>tr("Create a new client configuration file."),Change::Insert=>tr("Add only the Headroom entry to the existing configuration."),Change::Update=>tr("Update the existing Headroom launch command and arguments; keep other settings."),Change::Unchanged=>tr("The selected client already has this exact Headroom configuration.")},theme().text);
        label(ui,tr("Configuration file"),theme().text);path_text(ui,Some(&target),"");
        if let Some(l)=&s.launch{label(ui,tr("Project folder"),theme().text);path_text(ui,Some(&l.root),"");if let Some(p)=&l.library{label(ui,tr("Sound library (read only)"),theme().text);path_text(ui,Some(p),"");}}
        if backup{label(ui,tr("The original file will be backed up before any change. Close the AI client first to avoid concurrent edits."),theme().dim);}
        if change!=Change::Unchanged {label(ui,tr("Applying grants this client access to the selected project folder through Headroom MCP. Nothing runs until the client starts the server."),theme().text);}
        ui.horizontal_wrapped(|ui|{
            if button(ui,None,tr("Cancel"),false).clicked(){s.pending=None;}
            if change==Change::Unchanged{
                if button(ui,Some(icons::CHECK),tr("Done"),true).clicked(){s.published=Some(Published{target:target.clone(),backup:None,change});s.pending=None;}
            }else if button(ui,Some(icons::CHECK),tr("Apply configuration"),true).clicked(){s.apply(ui.ctx());}
        });
    });
    if button(ui,None,tr("Back to settings"),false).clicked(){*action=Action::Back;}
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
