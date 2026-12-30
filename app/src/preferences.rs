//! Per-user preferences, independent of projects and install location.
use crate::studio::{Prefs, SIZES};
use serde_json::{Map, Value};
use std::{fs::{self, OpenOptions}, io::{self, Write}, path::{Path, PathBuf}, sync::atomic::{AtomicU64, Ordering}, time::{Duration, Instant}};

fn json_map(prefs: &Prefs) -> Result<Map<String, Value>, String> {
    serde_json::to_value(prefs).map_err(|e| e.to_string())?.as_object().cloned()
        .ok_or_else(|| "Invalid settings representation".into())
}
fn read_map(file: &Path) -> Result<Map<String, Value>, String> {
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(format!("{}: {e}", file.display())),
    };
    serde_json::from_slice::<Map<String, Value>>(&bytes)
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// Only a broken field falls back to its default. A future enum or unknown
/// field must not reset language, theme, library folders or audio preferences.
fn decode(values: &Map<String, Value>) -> (Prefs, Vec<String>) {
    let mut invalid = Vec::new();
    let mut safe = json_map(&Prefs::default()).expect("default settings serialize");
    for (key, value) in values {
        if !safe.contains_key(key) { continue; }
        let old = safe.insert(key.clone(), value.clone()).expect("known field");
        if serde_json::from_value::<Prefs>(Value::Object(safe.clone())).is_err() {
            safe.insert(key.clone(), old);
            invalid.push(key.clone());
        }
    }
    let mut p: Prefs = serde_json::from_value(Value::Object(safe)).expect("validated settings");
    let d = Prefs::default();
    if !SIZES.contains(&p.frames) { p.frames = d.frames; invalid.push("frames".into()); }
    if p.good_frames.is_some_and(|v| !SIZES.contains(&v)) { p.good_frames = None; invalid.push("good_frames".into()); }
    if ![0.85, 1.0, 1.15, 1.3, 1.5].contains(&p.scale) { p.scale = d.scale; invalid.push("scale".into()); }
    if p.threads > 64 { p.threads = 0; invalid.push("threads".into()); }
    if !(190.0..=420.0).contains(&p.browser_w) { p.browser_w = d.browser_w; invalid.push("browser_w".into()); }
    if !(0.18..=0.82).contains(&p.dock_h) { p.dock_h = d.dock_h; invalid.push("dock_h".into()); }
    if !(980.0..=32768.0).contains(&p.size[0]) || !(620.0..=32768.0).contains(&p.size[1]) {
        p.size = d.size; invalid.push("size".into());
    }
    if !(-4..=4).contains(&p.octave) { p.octave = d.octave; invalid.push("octave".into()); }
    if !(0..=song::PPQ*64).contains(&p.grid_roll) { p.grid_roll = d.grid_roll; invalid.push("grid_roll".into()); }
    if !(0..=song::PPQ*64).contains(&p.grid_list) { p.grid_list = d.grid_list; invalid.push("grid_list".into()); }
    (p, invalid)
}

pub(crate) struct Store {
    file: PathBuf,
    written: Prefs,
    last_attempt: Option<Instant>,
    failed: bool,
}

impl Store {
    pub(crate) fn open(file: PathBuf) -> (Self, Prefs, Option<String>) {
        let (prefs, warning) = match read_map(&file) {
            Ok(values) => {
                let (prefs, invalid) = decode(&values);
                let warning = (!invalid.is_empty()).then(|| format!("Invalid settings fields: {}", invalid.join(", ")));
                (prefs, warning)
            }
            Err(e) => (Prefs::default(), Some(e)),
        };
        (Self { file, written: prefs.clone(), last_attempt: None, failed: false }, prefs, warning)
    }

    /// Record only successful writes. An unsuccessful write remains pending,
    /// retried at a bounded rate and once more on normal exit.
    pub(crate) fn flush(&mut self, prefs: &Prefs, force: bool) -> Option<Result<(), String>> {
        if self.written == *prefs { return None; }
        let delay = if self.failed { Duration::from_secs(2) } else { Duration::from_millis(500) };
        if !force && self.last_attempt.is_some_and(|t| t.elapsed() < delay) { return None; }
        self.last_attempt = Some(Instant::now());
        let result = merge(&self.file, &self.written, prefs);
        if result.is_ok() { self.written = prefs.clone(); self.failed = false; }
        else { self.failed = true; }
        Some(result)
    }
    pub(crate) fn failed(&self) -> bool { self.failed }
}

fn merge(file: &Path, before: &Prefs, after: &Prefs) -> Result<(), String> {
    let parent = file.parent().ok_or("Missing settings directory")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    // Coordinate instances. Never erase the lock file while another instance
    // may hold its inode, and never wait on the UI thread for another process.
    let lock = OpenOptions::new().create(true).truncate(false).read(true).write(true)
        .open(file.with_extension("lock")).map_err(|e| e.to_string())?;
    lock.try_lock().map_err(|e| e.to_string())?;
    // Re-read under lock: preserve unrelated changes made by another instance,
    // future fields and untouched invalid values; never replace malformed JSON.
    let mut current = read_map(file)?;
    let old = json_map(before)?;
    let new = json_map(after)?;
    for (key, value) in new { if old.get(&key) != Some(&value) { current.insert(key, value); } }
    let bytes = serde_json::to_vec_pretty(&current).map_err(|e| e.to_string())?;
    atomic_write(file, &bytes).map_err(|e| format!("{}: {e}", file.display()))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().ok_or_else(|| io::Error::other("Missing settings directory"))?;
    for _ in 0..128 {
        let tmp = parent.join(format!(".settings-{}-{}.part", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let mut f = match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let result = (|| { f.write_all(bytes)?; f.sync_all()?; drop(f); fs::rename(&tmp, path) })();
        if result.is_err() { let _ = fs::remove_file(&tmp); }
        return result;
    }
    Err(io::Error::other("Cannot reserve temporary settings file"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!("headroom-prefs-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir(&p).unwrap(); Self(p)
        }
        fn file(&self) -> PathBuf { self.0.join("settings.json") }
    }
    impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn settings_round_trip_and_preserve_future_fields() {
        let t = Fixture::new(); let file = t.file();
        fs::write(&file, br#"{"lang":"Vi","dark":false,"frames":256,"future":{"ok":true},"scale":"future","browser_w":-200}"#).unwrap();
        let (mut store, mut p, warning) = Store::open(file.clone());
        assert!(warning.unwrap().contains("scale"));
        assert_eq!(p.lang, Lang::Vi); assert!(!p.dark); assert_eq!(p.frames,256);
        assert_eq!(p.scale,1.0); assert_eq!(p.browser_w,236.0);
        p.frames = 512; p.calm = true; p.count_in = false; p.quantize = false;
        p.folders.push("samples".into()); p.to = "selected-device".into();
        assert!(store.flush(&p,true).unwrap().is_ok());
        let raw=read_map(&file).unwrap(); assert_eq!(raw["future"]["ok"],true); assert_eq!(raw["scale"],"future");
        let (_, again, _) = Store::open(file);
        assert_eq!(p,again);
    }
    #[test]
    fn concurrent_instances_merge_disjoint_fields_and_keep_last_same_field() {
        let t = Fixture::new(); let file = t.file();
        let (mut a, mut pa, _) = Store::open(file.clone());
        let (mut b, mut pb, _) = Store::open(file.clone());
        pa.dark = false; pa.lang = Lang::Vi; assert!(a.flush(&pa,true).unwrap().is_ok());
        pb.frames = 512; pb.learn = false; assert!(b.flush(&pb,true).unwrap().is_ok());
        let (_, p, _) = Store::open(file.clone()); assert!(!p.dark); assert_eq!(p.lang,Lang::Vi);
        assert_eq!(p.frames,512); assert!(!p.learn);
        pa.frames=1024; assert!(a.flush(&pa,true).unwrap().is_ok());
        let (_, p, _) = Store::open(file); assert_eq!(p.frames,1024); assert!(!p.learn);
    }
    #[test]
    fn failed_write_is_not_marked_saved_and_retries() {
        let t=Fixture::new(); let file=t.0.join("blocked").join("settings.json");
        fs::write(t.0.join("blocked"),b"not a directory").unwrap();
        let (mut store,mut p,_) = Store::open(file.clone());
        p.lang=Lang::Vi; p.dark=false;
        assert!(store.flush(&p,true).unwrap().is_err()); assert!(store.failed());
        assert!(store.flush(&p,false).is_none());
        fs::remove_file(t.0.join("blocked")).unwrap();
        assert!(store.flush(&p,true).unwrap().is_ok()); assert!(!store.failed());
        assert!(store.flush(&p,true).is_none());
        let (_,again,w)=Store::open(file); assert!(w.is_none()); assert_eq!(p,again);
    }
    #[test]
    fn malformed_file_is_left_intact_and_later_save_can_retry() {
        let t=Fixture::new(); let file=t.file(); let broken=b"{not valid";
        fs::write(&file,broken).unwrap();
        let (mut store,mut p,w)=Store::open(file.clone()); assert!(w.is_some());
        p.lang=Lang::Vi;
        assert!(store.flush(&p,true).unwrap().is_err()); assert_eq!(fs::read(&file).unwrap(),broken);
        fs::write(&file,br#"{"dark":false}"#).unwrap();
        assert!(store.flush(&p,true).unwrap().is_ok());
        let (_,again,_)=Store::open(file); assert_eq!(again.lang,Lang::Vi); assert!(!again.dark);
    }
}
