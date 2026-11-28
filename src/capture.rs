//! 트레이 메뉴 Capture: 창을 그대로 한 번 더 그려서 바탕화면에 PNG로 저장한다.
//! 화면을 찍는 게 아니라서 다른 창이 가려도 이 창만 나온다.
//! 파일 이름은 `<exe 이름>-<yyyy-mm-dd>-<HHMMSS>.png` (같은 초에 또 찍으면 뒤에 -2, -3 …).

use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath};

/// 창을 찍어 저장하고 저장한 경로를 돌려준다.
pub fn save(window: &slint::Window) -> Result<PathBuf, String> {
    let shot = window.take_snapshot().map_err(|e| e.to_string())?;
    let dir = desktop().or_else(exe_dir).ok_or("저장할 폴더를 찾지 못함")?;
    let (file, path) = new_file(&dir, &file_stem()).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), shot.width(), shot.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(shot.as_bytes()))
        .map_err(|e| {
            let _ = std::fs::remove_file(&path);
            e.to_string()
        })?;
    Ok(path)
}

/// `minesweeper-2026-11-28-153012` 꼴. exe 이름을 바꾸면 앞부분도 따라 바뀐다.
fn file_stem() -> String {
    let exe = std::env::current_exe().ok();
    let name = exe.as_ref().and_then(|p| p.file_stem()).map_or("minesweeper".into(), |s| s.to_string_lossy());
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!(
        "{name}-{:04}-{:02}-{:02}-{:02}{:02}{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

/// 이미 있는 파일은 덮어쓰지 않고 뒤에 번호를 붙인다
fn new_file(dir: &std::path::Path, stem: &str) -> std::io::Result<(File, PathBuf)> {
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem}.png") } else { format!("{stem}-{n}.png") };
        let path = dir.join(name);
        match File::create_new(&path) {
            Ok(file) => return Ok((file, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// 실제 바탕화면 폴더 (OneDrive가 옮겨 둔 경우도 포함)
fn desktop() -> Option<PathBuf> {
    let mut raw = std::ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, 0, std::ptr::null_mut(), &mut raw) };
    let path = (hr >= 0 && !raw.is_null()).then(|| {
        let len = (0..).take_while(|&i| unsafe { *raw.add(i) } != 0).count();
        PathBuf::from(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(raw, len) }))
    });
    unsafe { CoTaskMemFree(raw as *const _) };
    path.filter(|p| p.is_dir())
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}
