//! The Library page: every recording, export and clip in the recordings folder, with
//! cached facts (length, size of the picture) and thumbnails, the free space on that
//! drive, and delete (to the Recycle Bin, so a wrong click can be undone).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use scaler_core::Platform;
use scaler_core::job::{is_our_output, is_video};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::{Res, lock};

#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A recording (from NovaScreen or OBS).
    Recording,
    /// An instant replay clip (NovaScreen Clip <time>.mp4): edited and exported like a recording.
    Replay,
    /// A full-length export for one platform.
    Export,
    /// One of the short clips from auto clips.
    Clip,
    /// One part of a split export.
    Part,
}

#[derive(Serialize)]
pub struct Item {
    path: PathBuf,
    name: String,
    kind: Kind,
    /// The export's platform ("tiktok", "youtube", "discord").
    platform: Option<&'static str>,
    /// The clip or part number.
    number: Option<u32>,
    /// For exports, clips and parts: the recording they came from, when it is still here.
    source: Option<PathBuf>,
    bytes: u64,
    /// Last change, milliseconds since 1970.
    modified: u64,
    duration: Option<f64>,
    width: Option<u32>,
    height: Option<u32>,
    /// Edits saved in the editor (`<name>.scaler.json`).
    edited: bool,
    /// A cursor log (`<name>.cursor.json`): the editor can zoom on clicks.
    cursor: bool,
}

#[derive(Serialize)]
pub struct Listing {
    folder: PathBuf,
    items: Vec<Item>,
    /// Free and total bytes on the folder's drive.
    free: Option<u64>,
    total: Option<u64>,
}

/// Facts that need ffprobe, remembered per file (by size and change time).
#[derive(Serialize, Deserialize, Clone, Copy)]
struct Facts {
    bytes: u64,
    modified: u64,
    duration: Option<f64>,
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Default)]
pub struct LibraryState {
    facts: Mutex<Option<HashMap<PathBuf, Facts>>>,
    /// One thumbnail at a time: gentle on a PC that may be recording with OBS.
    thumbs: Mutex<()>,
}

fn no_window(mut c: Command) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

fn facts_path() -> PathBuf {
    scaler_core::captions::data_dir().join("library.json")
}

fn millis(t: std::io::Result<std::time::SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// What a file in the folder is, from its name; None for files the Library leaves out.
fn classify(p: &Path) -> Option<(Kind, Option<&'static str>, Option<u32>, Option<String>)> {
    if !is_video(p) {
        return None;
    }
    let stem = p.file_stem()?.to_str()?;
    // The recorder's file while it is still recording.
    if stem.ends_with(".part") {
        return None;
    }
    if !is_our_output(p) {
        let kind = if stem.starts_with("NovaScreen Clip ") { Kind::Replay } else { Kind::Recording };
        return Some((kind, None, None, None));
    }
    // `<rec>.<platform>[.partN|.clipN].mp4`
    let numbered = |label: &str| match stem.rsplit_once(label) {
        Some((head, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => Some((head, n.parse().ok())),
        _ => None,
    };
    let (kind, head, number) = if let Some((h, n)) = numbered(".clip") {
        (Kind::Clip, h, n)
    } else if let Some((h, n)) = numbered(".part") {
        (Kind::Part, h, n)
    } else {
        (Kind::Export, stem, None)
    };
    let (rec, platform) = [Platform::TikTok, Platform::YouTube, Platform::Discord]
        .into_iter()
        .find_map(|pl| head.strip_suffix(&format!(".{}", pl.name())).map(|r| (r.to_owned(), pl.name())))?;
    Some((kind, Some(platform), number, Some(rec)))
}

fn default_folder(handle: &AppHandle) -> Res<PathBuf> {
    handle.path().video_dir().map(|d| d.join("Scaler")).map_err(|e| e.to_string())
}

/// Everything in the recordings folder (`folder`, or Videos\Scaler), newest first.
#[tauri::command]
pub async fn library_list(folder: Option<PathBuf>, handle: AppHandle) -> Res<Listing> {
    let folder = match folder {
        Some(f) => f,
        None => default_folder(&handle)?,
    };
    let h = handle.clone();
    tauri::async_runtime::spawn_blocking(move || list(folder, &h)).await.map_err(|e| e.to_string())?
}

fn list(folder: PathBuf, handle: &AppHandle) -> Res<Listing> {
    let (free, total) = disk_space(&folder);
    let entries = match std::fs::read_dir(&folder) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Listing { folder, items: Vec::new(), free, total }),
        Err(e) => return Err(format!("cannot read {}: {e}", folder.display())),
    };
    let mut files: Vec<(PathBuf, std::fs::Metadata)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.path(), e.metadata().ok()?)))
        .filter(|(p, m)| m.is_file() && classify(p).is_some())
        .collect();
    files.sort_by_key(|(_, m)| std::cmp::Reverse(millis(m.modified())));

    // Facts from the cache; ffprobe the new and changed files, a few at a time.
    let state = handle.state::<LibraryState>();
    let mut cache = lock(&state.facts).take().unwrap_or_else(|| {
        std::fs::read(facts_path()).ok().and_then(|b| serde_json::from_slice::<HashMap<PathBuf, Facts>>(&b).ok()).unwrap_or_default()
    });
    let stale: Vec<(PathBuf, u64, u64)> = files
        .iter()
        .map(|(p, m)| (p.clone(), m.len(), millis(m.modified())))
        .filter(|(p, b, t)| !cache.get(p).is_some_and(|f| f.bytes == *b && f.modified == *t))
        .collect();
    let mut changed = !stale.is_empty();
    for chunk in stale.chunks(4) {
        let found: Vec<Facts> = std::thread::scope(|s| {
            let jobs: Vec<_> = chunk
                .iter()
                .map(|(p, bytes, modified)| {
                    s.spawn(move || {
                        let info = scaler_core::probe::probe(p).ok();
                        Facts {
                            bytes: *bytes,
                            modified: *modified,
                            duration: info.as_ref().map(|i| i.duration_s).filter(|d| d.is_finite() && *d > 0.0),
                            width: info.as_ref().map(|i| i.width),
                            height: info.as_ref().map(|i| i.height),
                        }
                    })
                })
                .collect();
            jobs.into_iter().map(|j| j.join().unwrap_or(Facts { bytes: 0, modified: 0, duration: None, width: None, height: None })).collect()
        });
        for ((p, ..), f) in chunk.iter().zip(found) {
            cache.insert(p.clone(), f);
        }
    }
    // Forget files that are gone from this folder.
    let before = cache.len();
    cache.retain(|p, _| p.parent() != Some(folder.as_path()) || p.exists());
    changed |= cache.len() != before;
    if changed {
        if let Some(dir) = facts_path().parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(b) = serde_json::to_vec(&cache) {
            let _ = std::fs::write(facts_path(), b);
        }
    }

    let items = files
        .into_iter()
        .filter_map(|(path, meta)| {
            let (kind, platform, number, rec) = classify(&path)?;
            let f = cache.get(&path).copied();
            let stem = path.file_stem()?.to_string_lossy().into_owned();
            let source = rec.and_then(|r| {
                ["mkv", "mp4", "mov", "flv", "ts"].iter().map(|e| folder.join(format!("{r}.{e}"))).find(|p| p.exists())
            });
            Some(Item {
                name: path.file_name()?.to_string_lossy().into_owned(),
                edited: matches!(kind, Kind::Recording | Kind::Replay) && folder.join(format!("{stem}.scaler.json")).exists(),
                cursor: matches!(kind, Kind::Recording | Kind::Replay) && folder.join(format!("{stem}.cursor.json")).exists(),
                kind,
                platform,
                number,
                source,
                bytes: meta.len(),
                modified: millis(meta.modified()),
                duration: f.and_then(|f| f.duration),
                width: f.and_then(|f| f.width),
                height: f.and_then(|f| f.height),
                path,
            })
        })
        .collect();
    *lock(&state.facts) = Some(cache);
    Ok(Listing { folder, items, free, total })
}

/// A JPEG picture from the video (cached in the app's cache folder): its path.
#[tauri::command]
pub async fn library_thumb(path: PathBuf, duration: Option<f64>, handle: AppHandle) -> Res<PathBuf> {
    let dir = handle.path().app_cache_dir().map_err(|e| e.to_string())?.join("thumbs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut h);
        millis(meta.modified()).hash(&mut h);
        meta.len().hash(&mut h);
        h.finish()
    };
    let out = dir.join(format!("{key:016x}.jpg"));
    if out.exists() {
        return Ok(out);
    }
    let h = handle.clone();
    tauri::async_runtime::spawn_blocking(move || -> Res<PathBuf> {
        let state = h.state::<LibraryState>();
        let _one = lock(&state.thumbs);
        if out.exists() {
            return Ok(out); // made while this one waited
        }
        let src = path.to_str().ok_or("path is not valid UTF-8")?;
        let part = out.with_extension("part.jpg");
        let dst = part.to_str().ok_or("bad cache path")?;
        // A moment a little way in (the first frames are often a blank screen or a countdown).
        let at = duration.map(|d| (d * 0.1).min(3.0)).unwrap_or(1.0);
        for seek in [at, 0.0] {
            let ok = no_window(Command::new("ffmpeg"))
                .args(["-hide_banner", "-v", "error", "-y", "-ss", &format!("{seek:.2}"), "-i", src, "-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "4", dst])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if ok && part.metadata().is_ok_and(|m| m.len() > 0) {
                std::fs::rename(&part, &out).map_err(|e| e.to_string())?;
                return Ok(out);
            }
        }
        let _ = std::fs::remove_file(&part);
        Err("could not read a picture from this video".into())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Move videos to the Recycle Bin, each with its own side files (cursor log and editor
/// changes for recordings; captions and chapters for exports). Returns how many moved.
#[tauri::command]
pub async fn library_trash(paths: Vec<PathBuf>) -> Res<usize> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut all = Vec::new();
        for p in &paths {
            if classify(p).is_none() {
                return Err(format!("{} is not a video in the library", p.display()));
            }
            all.push(p.clone());
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else { continue };
            for side in [format!("{stem}.cursor.json"), format!("{stem}.scaler.json"), format!("{stem}.srt"), format!("{stem}.chapters.txt")] {
                let s = p.with_file_name(side);
                if s.exists() {
                    all.push(s);
                }
            }
        }
        recycle(&all)?;
        Ok(paths.len())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
fn recycle(paths: &[PathBuf]) -> Res<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW};
    if paths.is_empty() {
        return Ok(());
    }
    // A list of paths, each ending in a 0, and a second 0 at the end.
    let mut from: Vec<u16> = Vec::new();
    for p in paths {
        from.extend(p.as_os_str().encode_wide());
        from.push(0);
    }
    from.push(0);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 {
        return Err(format!("Windows could not move it to the Recycle Bin (error {code}); is it open in another program?"));
    }
    if op.fAnyOperationsAborted != 0 {
        return Err("moving to the Recycle Bin was cancelled".into());
    }
    Ok(())
}

#[cfg(not(windows))]
fn recycle(paths: &[PathBuf]) -> Res<()> {
    for p in paths {
        std::fs::remove_file(p).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(windows)]
fn disk_space(folder: &Path) -> (Option<u64>, Option<u64>) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    // The folder may not exist yet: ask about the closest one that does.
    let mut dir = folder;
    while !dir.exists() {
        match dir.parent() {
            Some(p) => dir = p,
            None => return (None, None),
        }
    }
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total) = (0u64, 0u64);
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) } != 0;
    if ok { (Some(free), Some(total)) } else { (None, None) }
}

#[cfg(not(windows))]
fn disk_space(_: &Path) -> (Option<u64>, Option<u64>) {
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_tell_what_a_file_is() {
        let k = |n: &str| classify(Path::new(n)).map(|c| (c.0, c.1, c.2, c.3));
        assert!(matches!(k("NovaScreen 2026-12-09 10-00-00.mkv"), Some((Kind::Recording, None, None, None))));
        assert!(k("NovaScreen 2026-12-09 10-00-00.part.mkv").is_none());
        assert!(matches!(k("NovaScreen Clip 2026-12-09 10-00-00.mp4"), Some((Kind::Replay, None, None, None))));
        assert!(matches!(k("NovaScreen Clip 2026-12-09 10-00-00.tiktok.mp4"), Some((Kind::Export, Some("tiktok"), None, Some(_)))));
        assert!(k("rec.cursor.json").is_none());
        assert!(matches!(k("rec.tiktok.mp4"), Some((Kind::Export, Some("tiktok"), None, Some(r))) if r == "rec"));
        assert!(matches!(k("rec.tiktok.clip3.mp4"), Some((Kind::Clip, Some("tiktok"), Some(3), Some(r))) if r == "rec"));
        assert!(matches!(k("a b.discord.part12.mp4"), Some((Kind::Part, Some("discord"), Some(12), Some(r))) if r == "a b"));
    }
}
