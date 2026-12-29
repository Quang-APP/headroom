//! English and Vietnamese. The English words are the key, so the code stays readable;
//! a test makes sure that every one of them has its Vietnamese.
use std::{cell::Cell, collections::HashMap, sync::OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Lang { #[default] En, Vi }

thread_local!(static NOW: Cell<Lang> = const { Cell::new(Lang::En) });
static ALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set(l: Lang) { NOW.set(l); ALL.store(l == Lang::Vi, std::sync::atomic::Ordering::Relaxed); }
/// The language as other threads see it.
pub fn shared() -> Lang { if ALL.load(std::sync::atomic::Ordering::Relaxed) { Lang::Vi } else { Lang::En } }
pub fn now() -> Lang { NOW.get() }

pub fn tr(s: &'static str) -> &'static str {
    if now() == Lang::En { return s; }
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| table().collect()).get(s).copied().unwrap_or(s)
}
/// Pairs from vi.txt: a line of English, a line of Vietnamese, an empty line. `\n` stands for a new line.
pub fn table() -> impl Iterator<Item = (&'static str, &'static str)> {
    table_from(include_str!("vi.txt"))
}
fn table_from(text: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    fn un(s: &'static str) -> &'static str { if s.contains("\\n") { Box::leak(s.replace("\\n", "\n").into_boxed_str()) } else { s } }
    // lines() handles LF, CRLF, and mixed line endings without copying the dictionary.
    let mut lines = text.lines().peekable();
    std::iter::from_fn(move || loop {
        let a = lines.find(|line| !line.is_empty())?;
        let b = lines.next()?;
        if b.is_empty() { continue; }
        // A valid entry occupies exactly two lines. Skip malformed paragraphs rather than
        // treating a third line as the key for a different entry.
        if lines.peek().is_some_and(|line| !line.is_empty()) {
            while lines.next().is_some_and(|line| !line.is_empty()) {}
            continue;
        }
        return Some((un(a), un(b)));
    })
}
/// For words that are not known when the app is built, such as parts of a longer text.
pub fn find(s: &str) -> &str {
    if now() == Lang::En { return s; }
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| table().collect()).get(s).copied().unwrap_or(s)
}

#[cfg(test)]
mod test {
    #[test]
    fn line_endings() {
        let raw = include_str!("vi.txt").replace("\r\n", "\n");
        let expected: Vec<_> = raw.split("\n\n").filter(|p| !p.trim_matches('\n').is_empty()).map(|p| {
            let entry: Vec<_> = p.trim_matches('\n').lines().collect();
            assert_eq!(entry.len(), 2, "malformed translation entry: {p:?}");
            (entry[0].replace("\\n", "\n"), entry[1].replace("\\n", "\n"))
        }).collect();
        let lf = Box::leak(raw.clone().into_boxed_str());
        let crlf = Box::leak(raw.replace('\n', "\r\n").into_boxed_str());
        let actual = |text: &'static str| super::table_from(text).map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        assert_eq!(actual(lf), expected);
        assert_eq!(actual(crlf), expected);
        assert_eq!(super::table().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>(), expected);
        assert_eq!(super::table_from("\r\nHello\\nworld\r\nXin chào\\nthế giới\n\r\nBad\r\nParagraph\r\nExtra\n\nClose\nĐóng").collect::<Vec<_>>(),
                   vec![("Hello\nworld", "Xin chào\nthế giới"), ("Close", "Đóng")]);
    }
    /// Every text the interface asks for by name has its Vietnamese.
    #[test]
    fn sound_words() { let have: std::collections::HashSet<_> = super::table().map(|t| t.0).collect(); let m: Vec<String> = super::others().into_iter().filter(|w| !have.contains(w.as_str())).collect(); assert!(m.is_empty(), "no Vietnamese for {m:?}"); }
    #[test]
    fn all_there() {
        let have: std::collections::HashSet<_> = super::table().map(|t| t.0).collect();
        let mut missing = vec![];
        let mut dirs = vec![std::path::PathBuf::from("src")];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { dirs.push(p); continue; }
                if p.extension().is_none_or(|e| e != "rs") || p.ends_with("i18n.rs") { continue; }
                let s = std::fs::read_to_string(&p).unwrap();
                for part in s.split("tr(\"").skip(1) { let t = part.split('"').next().unwrap().replace("\\n", "\n"); if !have.contains(t.as_str()) { missing.push(t.to_string()); } }
            }
        }
        assert!(missing.is_empty(), "no Vietnamese for {missing:?}");
    }
}
/// Every word that comes from the sound part and not from this code: names, help, lists, presets, scales.
pub fn others() -> Vec<String> {
    let mut o: Vec<String> = vec![]; let mut add = |s: &str| if !s.is_empty() && s.chars().any(|c| c.is_alphabetic()) && !o.iter().any(|x| x == s) { o.push(s.into()); };
    for k in dsp::kinds() { add(k.name); add(k.help); for p in k.params { add(p.name); add(p.help); if let dsp::Unit::Pick(l) = p.unit { for x in l { add(x); } } } }
    for p in crate::presets::all() { add(p.group); add(p.help); } for (n, _, h) in song::theory::SCALES { add(n); add(h); } for n in crate::ui::device::group_names() { add(n); }
    // What the steps back are called.
    fn walk(d: &std::path::Path, f: &mut impl FnMut(&str)) { for e in std::fs::read_dir(d).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { walk(&p, f); } else if p.extension().is_some_and(|e| e == "rs") && !p.ends_with("i18n.rs") { let s = std::fs::read_to_string(&p).unwrap(); for part in s.split("touch(\"").skip(1) { f(part.split('"').next().unwrap()); } } } }
    walk(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut add); for w in rack::words() { add(w); } o
}
