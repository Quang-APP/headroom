#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
fn main() {
    rack::maybe();
    let arg = std::env::args_os().nth(1);
    if arg.as_deref().is_some_and(|a| a == "--version") { println!("{} {}", headroom::NAME, headroom::VERSION); return; }
    if arg.as_deref().is_some_and(|a| a == "--render") { std::process::exit(headroom::files::render_cli(std::env::args_os().skip(2).collect())); }
    if arg.as_deref().is_some_and(|a| a == "--icon") { let p = std::env::args_os().nth(2).expect("a file"); let n = 256; std::fs::write(p, headroom::shell::ppm(n)).unwrap(); return; }
    if let Err(e) = headroom::shell::run(arg.map(Into::into)) { eprintln!("{}: {e}", headroom::NAME); std::process::exit(1); }
}
