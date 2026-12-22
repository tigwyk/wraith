//! What a paste sends when the clipboard holds files or an image instead of text: their paths.
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use wraith_server::profile::to_wsl_path;

/// Saved images older than this are deleted when the next one is saved; the agent reads the file
/// some time after the paste, so it can't be deleted at once.
const KEEP: Duration = Duration::from_secs(24 * 60 * 60);

/// `paths` as one line of text for the pane: WSL paths for a WSL pane, each quoted when it needs it.
/// shortcut: assumes WSL's default `/mnt` automount root; run `wslpath` if someone changes it.
pub fn paths_text(paths: &[String], wsl: bool) -> String {
    let one = |p: &String| {
        if wsl {
            // Windows names may hold a `'`, which would end the quotes in a POSIX shell.
            quote(&to_wsl_path(p), '\'', r"'\''")
        } else {
            quote(p, '"', "") // `"` can't be in a Windows name.
        }
    };
    paths.iter().map(one).collect::<Vec<_>>().join(" ")
}

fn quote(p: &str, q: char, escaped: &str) -> String {
    if p.chars().all(|c| c.is_ascii_alphanumeric() || "._-/\\:~+@=".contains(c)) { p.to_string() } else { format!("{q}{}{q}", p.replace(q, escaped)) }
}

/// Write `png` to `dir` as `paste-<ms>.png`, first deleting saved pastes older than a day.
pub fn save_png(dir: &Path, png: &[u8], now: SystemTime) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    for e in std::fs::read_dir(dir)?.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > KEEP));
        if old && e.file_name().to_string_lossy().starts_with("paste-") {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let ms = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let path = dir.join(format!("paste-{ms}.png"));
    std::fs::write(&path, png)?;
    Ok(path)
}

/// A clipboard `CF_DIB` or `CF_DIBV5` (header + pixels) as a PNG. `None` for layouts it doesn't read.
/// shortcut: 24/32-bit only, with BI_BITFIELDS taken as the usual BGRA masks; add palette and
/// mask handling if a program puts only such bitmaps on the clipboard.
pub fn dib_to_png(d: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |o: usize| d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let header = u32_at(0)? as usize;
    let (w, h) = (u32_at(4)? as i32, u32_at(8)? as i32);
    let bpp = usize::from(u16::from_le_bytes(d.get(14..16)?.try_into().unwrap()));
    let (compression, colors) = (u32_at(16)?, u32_at(32)? as usize);
    if !matches!(bpp, 24 | 32) || !matches!(compression, 0 | 3) || w <= 0 || h == 0 {
        return None;
    }
    // BI_BITFIELDS masks follow a plain BITMAPINFOHEADER. A V5 header holds them itself, but Windows
    // repeats them after it when it converts a bitmap.
    let masks = if compression == 3 && (header == 40 || d.get(header..header + 12) == d.get(40..52)) { 12 } else { 0 };
    let start = header.checked_add(masks)?.checked_add(colors.checked_mul(4)?)?;
    let (w, rows) = (w as usize, h.unsigned_abs() as usize);
    let stride = w.checked_mul(bpp / 8)?.checked_add(3)? & !3;
    let px = d.get(start..start.checked_add(stride.checked_mul(rows)?)?)?;
    let mut rgba = Vec::with_capacity(w * rows * 4);
    for y in 0..rows {
        // A positive height means the rows are stored bottom-up.
        let row = &px[if h > 0 { rows - 1 - y } else { y } * stride..];
        for p in row.chunks(bpp / 8).take(w) {
            rgba.extend([p[2], p[1], p[0], if bpp == 32 { p[3] } else { 255 }]);
        }
    }
    // Most 32-bit bitmaps leave alpha at 0 and mean opaque.
    if bpp == 32 && rgba.chunks(4).all(|p| p[3] == 0) {
        rgba.chunks_mut(4).for_each(|p| p[3] = 255);
    }
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w as u32, rows as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().ok()?.write_image_data(&rgba).ok()?;
    Some(out)
}
