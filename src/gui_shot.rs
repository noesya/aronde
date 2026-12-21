// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Development only (debug builds): saves a picture of the window to
//! check the screens without a person in front of them.
//! ARONDE_SCREENSHOT=<file.png> and ARONDE_SCREEN=home | read:<id> |
//! dry:<id>. The app opens that screen, waits until it is settled,
//! saves the picture and quits.

use eframe::egui;
use std::sync::Arc;

pub fn wanted() -> Option<(String, String)> {
    let path = std::env::var("ARONDE_SCREENSHOT").ok()?;
    let screen = std::env::var("ARONDE_SCREEN").unwrap_or_else(|_| "home".into());
    Some((path, screen))
}

pub fn take(ctx: &egui::Context, path: String) {
    ctx.request_screenshot(move |image: Arc<egui::ColorImage>| {
        let [width, height] = image.resolution();
        let _ = std::fs::write(&path, png(width as u32, height as u32, image.as_raw()));
        std::process::exit(0);
    });
    ctx.request_repaint();
}

/// Minimal PNG writer: RGBA, no compression (stored deflate blocks).
fn png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(rgba.len() + height as usize);
    for row in rgba.chunks(width as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &raw {
        a = (a + *byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    for (kind, data) in [(b"IHDR", ihdr), (b"IDAT", zlib), (b"IEND", Vec::new())] {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut chunk = kind.to_vec();
        chunk.extend_from_slice(&data);
        out.extend_from_slice(&chunk);
        out.extend_from_slice(&crc(&chunk).to_be_bytes());
    }
    out
}

fn crc(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in data {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 == 1 { 0xedb8_8320 ^ (crc >> 1) } else { crc >> 1 };
        }
    }
    !crc
}
