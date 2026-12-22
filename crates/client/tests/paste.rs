use std::time::{Duration, SystemTime};

use wraith_client::paste::{dib_to_png, paths_text, save_png};

/// A BITMAPINFOHEADER DIB, `w`x`h` (negative `h` = top-down), followed by `pixels`.
fn dib(w: i32, h: i32, bpp: u16, compression: u32, pixels: &[u8]) -> Vec<u8> {
    let mut d = Vec::new();
    for v in [40u32, w as u32, h as u32] {
        d.extend(v.to_le_bytes());
    }
    d.extend(1u16.to_le_bytes());
    d.extend(bpp.to_le_bytes());
    d.extend(compression.to_le_bytes());
    d.extend([0u8; 20]); // size, resolution, colours used (0), important
    if compression == 3 {
        for m in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF] {
            d.extend(m.to_le_bytes());
        }
    }
    d.extend(pixels);
    d
}

fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut r = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

#[test]
fn bottom_up_24_bit_dib_becomes_opaque_rgba() {
    // 1x2, bottom row first, each row padded to 4 bytes: blue below, red on top.
    let d = dib(1, 2, 24, 0, &[255, 0, 0, 0, 0, 0, 255, 0]);
    assert_eq!(decode(&dib_to_png(&d).unwrap()), (1, 2, vec![255, 0, 0, 255, 0, 0, 255, 255]));
}

#[test]
fn top_down_32_bit_bitfields_keeps_alpha_unless_all_zero() {
    let d = dib(2, -1, 32, 3, &[0, 0, 255, 128, 0, 255, 0, 0]);
    assert_eq!(decode(&dib_to_png(&d).unwrap()).2, vec![255, 0, 0, 128, 0, 255, 0, 0]);
    let d = dib(1, -1, 32, 0, &[1, 2, 3, 0]);
    assert_eq!(decode(&dib_to_png(&d).unwrap()).2, vec![3, 2, 1, 255]);
}

/// The same bitmap as a CF_DIBV5: the masks sit inside a 124-byte header, and Windows repeats them after it.
#[test]
fn v5_dib_with_or_without_repeated_masks() {
    let v4 = dib(1, -1, 32, 3, &[]);
    let mut d = 124u32.to_le_bytes().to_vec();
    d.extend(&v4[4..52]);
    d.resize(124, 0);
    let px = [9, 8, 7, 255];
    let plain = [&d[..], &px].concat();
    let repeated = [&d[..], &d[40..52], &px].concat();
    assert_eq!(decode(&dib_to_png(&plain).unwrap()).2, vec![7, 8, 9, 255]);
    assert_eq!(decode(&dib_to_png(&repeated).unwrap()).2, vec![7, 8, 9, 255]);
}

#[test]
fn unreadable_dibs_are_none() {
    assert!(dib_to_png(&dib(1, 1, 8, 0, &[0; 8])).is_none(), "palette bitmaps are not read");
    assert!(dib_to_png(&dib(4, 4, 24, 0, &[0; 4])).is_none(), "truncated pixels");
    assert!(dib_to_png(&dib(i32::MAX, i32::MAX, 32, 0, &[])).is_none(), "huge sizes don't overflow");
    assert!(dib_to_png(&[1, 2]).is_none());
}

#[test]
fn paths_quote_when_needed_and_map_to_wsl() {
    let p = [r"C:\a.png".to_string(), r"D:\My Files\b.png".to_string()];
    assert_eq!(paths_text(&p, false), r#"C:\a.png "D:\My Files\b.png""#);
    assert_eq!(paths_text(&p, true), "/mnt/c/a.png '/mnt/d/My Files/b.png'");
    assert_eq!(paths_text(&[r"C:\it's.png".to_string()], true), r"'/mnt/c/it'\''s.png'");
}

#[test]
fn save_png_sweeps_old_pastes_only() {
    let dir = std::env::temp_dir().join(format!("wraith-paste-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let first = save_png(&dir, b"one", SystemTime::now()).unwrap();
    std::fs::write(dir.join("keep.txt"), b"x").unwrap();
    assert_eq!(std::fs::read(&first).unwrap(), b"one");
    // Two days on, the first paste is old enough to go; other files stay.
    let later = SystemTime::now() + Duration::from_secs(2 * 24 * 60 * 60);
    let second = save_png(&dir, b"two", later).unwrap();
    assert!(!first.exists() && second.exists() && dir.join("keep.txt").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}
