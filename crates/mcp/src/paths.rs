//! Explicit, canonicalized workspace confinement. No filesystem scans on startup.
use crate::edit::Result;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
pub const PROJECT_BYTES: u64 = 64 * 1024 * 1024;
const MEDIA_BYTES: u64 = 128 * 1024 * 1024;
static TEMP: AtomicU64 = AtomicU64::new(0);
#[derive(Clone)]
pub struct Scope {
    roots: Vec<PathBuf>,
    pub library: Option<PathBuf>,
    pub project_dir: PathBuf,
    pub max_seconds: u32,
    pub max_decoded_mib: usize,
}
impl Scope {
    pub fn new(roots: Vec<PathBuf>, library: Option<PathBuf>, max_seconds: u32, max_decoded_mib:usize) -> Result<Self> {
        if roots.is_empty() {
            return Err(
                "At least one --root DIRECTORY is required; use an explicit project workspace"
                    .into(),
            );
        }
        let roots = roots.iter().map(|p| dir(p)).collect::<Result<Vec<_>>>()?;
        let library = library.as_ref().map(|p| dir(p)).transpose()?;
        if library.as_ref().is_some_and(|l| roots.iter().any(|r| r.starts_with(l))) {
            return Err("Project root cannot be inside the read-only library".into());
        }
        Ok(Self {
            project_dir: roots[0].clone(),
            roots,
            library,
            max_seconds,
            max_decoded_mib,
        })
    }
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }
    fn in_roots(&self, p: &Path) -> bool {
        self.roots.iter().any(|r| p.starts_with(r))
    }
    fn in_assets(&self, p: &Path) -> bool {
        self.in_roots(p) || self.library.as_ref().is_some_and(|r| p.starts_with(r))
    }
    fn resolve_project(&self, s: &str) -> PathBuf {
        let p = PathBuf::from(s);
        if p.is_absolute() {
            p
        } else {
            self.project_dir.join(p)
        }
    }
    pub fn project(&self, s: &str) -> Result<PathBuf> {
        let p = regular(&self.resolve_project(s))?;
        if !self.in_roots(&p) {
            return Err("File is outside configured --root directories".into());
        }
        if p.extension()
            .and_then(|x| x.to_str())
            .is_none_or(|x| !x.eq_ignore_ascii_case("headroom"))
        {
            return Err("Project files must use the .headroom extension".into());
        }
        Ok(p)
    }
    pub fn output(&self, s: &str) -> Result<PathBuf> {
        let p = self.resolve_project(s);
        let base = p.file_name().ok_or("Output must name a file")?;
        let parent = dir(p.parent().ok_or("Output has no parent directory")?)?;
        let p = parent.join(base);
        if !self.in_roots(&p) {
            return Err("Output is outside configured --root directories".into());
        }
        if self.library.as_ref().is_some_and(|l|p.starts_with(l)) {
            return Err("Output cannot be inside the read-only library".into());
        }
        match fs::symlink_metadata(&p) {
            Ok(m) if m.file_type().is_symlink() || !m.is_file() => {
                return Err("Output must not be a symlink or special file".into());
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
        Ok(p)
    }
    pub fn asset(&self, s: &str) -> Result<PathBuf> {
        let p = if let Some(x) = s.strip_prefix("@/") {
            self.library
                .as_ref()
                .ok_or("Set --library to access library-relative sounds")?
                .join(x)
        } else {
            self.resolve_project(s)
        };
        self.asset_path(&p)
    }
    pub fn asset_path(&self, p: &Path) -> Result<PathBuf> {
        let p = regular(p)?;
        if !self.in_assets(&p) {
            return Err("Media path is outside configured --root/--library directories".into());
        }
        let m = fs::metadata(&p).map_err(ioe)?;
        if m.len() > MEDIA_BYTES {
            return Err("Media file exceeds 128 MiB MCP safety limit".into());
        }
        Ok(p)
    }
    pub fn asset_name(&self, s: &str) -> Result<String> {
        // SoundFont preset syntax used by Headroom: file.sf2#bank:preset.
        if let Some((file, preset)) = s.rsplit_once('#') {
            let (b, q) = preset.split_once(':').unwrap_or(("0", preset));
            b.parse::<u16>().map_err(|_| "Invalid SoundFont bank")?;
            q.parse::<u16>().map_err(|_| "Invalid SoundFont preset")?;
            let path = self.asset(file)?;
            if !ext(&path).eq_ignore_ascii_case("sf2") {
                return Err("SoundFont selector requires .sf2".into());
            }
            return Ok(format!("{}#{b}:{q}", self.name(&path)?));
        }
        self.name(&self.asset(s)?)
    }
    fn name(&self, p: &Path) -> Result<String> {
        if let Some(l) = &self.library {
            if let Ok(p) = p.strip_prefix(l) {
                return Ok(format!("@/{}", utf8(p)?.replace('\\', "/")));
            }
        }
        // Preserve canonical verbatim Windows paths (\\?\) and legitimate Unix backslashes.
        // Only library-relative paths need portable slash separators.
        Ok(utf8(p)?.to_owned())
    }
    pub fn check_audio(&self, p: &Path) -> Result<()> {
        if !matches!(
            ext(p).to_ascii_lowercase().as_str(),
            "wav" | "wave" | "mp3" | "flac" | "ogg" | "aiff" | "aif" | "m4a" | "aac" | "mp4"
        ) {
            return Err("Unsupported audio file; supply WAV, FLAC, MP3, OGG, AIFF, AAC/M4A".into());
        }
        Ok(())
    }
    pub fn engine_roots(&self) -> engine::files::Roots {
        engine::files::Roots {
            library: self.library.clone().unwrap_or_default(),
            song: Some(self.project_dir.clone()),
        }
    }
}
pub fn utf8(p: &Path) -> Result<&str> {
    p.to_str()
        .ok_or_else(|| "Non-UTF-8 paths are not supported by Headroom project format".into())
}
pub fn ext(p: &Path) -> &str {
    p.extension().and_then(|x| x.to_str()).unwrap_or("")
}
fn dir(p: &Path) -> Result<PathBuf> {
    let p = fs::canonicalize(p).map_err(ioe)?;
    if !p.is_dir() {
        return Err("Configured path must be a directory".into());
    }
    Ok(p)
}
fn regular(p: &Path) -> Result<PathBuf> {
    let p = fs::canonicalize(p).map_err(ioe)?;
    if !fs::metadata(&p).map_err(ioe)?.is_file() {
        return Err("File must be regular".into());
    }
    Ok(p)
}
fn ioe(e: std::io::Error) -> String {
    e.to_string()
}
pub fn read_project(path: &Path) -> Result<String> {
    let f = File::open(path).map_err(ioe)?;
    let m = f.metadata().map_err(ioe)?;
    if !m.is_file() || m.len() > PROJECT_BYTES {
        return Err("Project exceeds 64 MiB or is not a regular file".into());
    }
    let mut s = String::new();
    f.take(PROJECT_BYTES + 1)
        .read_to_string(&mut s)
        .map_err(ioe)?;
    if s.len() as u64 > PROJECT_BYTES {
        return Err("Project exceeds 64 MiB".into());
    }
    Ok(s)
}
/// Private temporary directory on the same filesystem as output; avoids unsafe fixed .part names and pre-existing links.
pub struct Staging {
    dir: PathBuf,
}
impl Staging {
    pub fn new(target: &Path) -> Result<Self> {
        let parent = target.parent().ok_or("Output parent missing")?;
        for _ in 0..128 {
            let n = TEMP.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!(".headroom-mcp-{}-{n}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
                            .map_err(ioe)?;
                    }
                    return Ok(Self { dir });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("Could not create private staging directory".into())
    }
    pub fn file(&self, target: &Path) -> PathBuf {
        self.dir.join(target.file_name().unwrap())
    }
    pub fn commit_new(&self, temp: &Path, target: &Path) -> Result<()> {
        // Atomic *no-overwrite*: both paths are same filesystem, and hard_link fails if target exists.
        fs::hard_link(temp, target)
            .map_err(|e| format!("Cannot publish new output (will never overwrite): {e}"))?;
        self.sync_parent(target);
        Ok(())
    }
    pub fn commit_replace(&self, temp: &Path, target: &Path, expected: &str) -> Result<()> {
        let _lock=engine::files::lock_project(target)?;
        if fs::symlink_metadata(target)
            .map_err(ioe)?
            .file_type()
            .is_symlink()
        {
            return Err("Project was replaced with a symlink".into());
        }
        if read_project(target)? != expected {
            return Err(
                "Project changed on disk; save to a new path or reopen it before editing".into(),
            );
        }
        fs::rename(temp, target).map_err(ioe)?;
        self.sync_parent(target);
        Ok(())
    }
    fn sync_parent(&self, target: &Path) {
        #[cfg(unix)]
        if let Some(p) = target.parent() {
            let _ = File::open(p).and_then(|f| f.sync_all());
        }
    }
    pub fn write_file(&self, p: &Path, contents: &[u8]) -> Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
            .map_err(ioe)?;
        f.write_all(contents).map_err(ioe)?;
        f.sync_all().map_err(ioe)
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod audit_tests{
    use super::*;
    #[test]
    fn configured_library_is_read_only_even_under_project_root(){
        let dir=std::env::temp_dir().join(format!("headroom-scope-{}-{}",std::process::id(),TEMP.fetch_add(1,Ordering::Relaxed)));
        let lib=dir.join("library");fs::create_dir_all(&lib).unwrap();
        fs::write(lib.join("sound.wav"),"fixture").unwrap();
        let scope=Scope::new(vec![dir.clone()],Some(lib.clone()),10,64).unwrap();
        assert!(scope.asset_path(&lib.join("sound.wav")).is_ok());
        assert!(scope.output(lib.join("new.wav").to_str().unwrap()).is_err());
        assert!(scope.output(dir.join("project.headroom").to_str().unwrap()).is_ok());
        assert!(Scope::new(vec![lib.clone()],Some(lib.clone()),10,64).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
