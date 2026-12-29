//! A damaged program file is an error, never a panic: the loader shows the error to the user.

#![cfg(windows)]

use larp_pe::ImageInfo;
use larp_pe::implib::ImportLibrary;

/// This test's own program: a real PE32+ image with imports, TLS, relocations and unwind tables.
fn image() -> Vec<u8> {
    std::fs::read(std::env::current_exe().unwrap()).unwrap()
}

#[test]
fn a_real_image_is_read() {
    let data = image();
    let info = ImageInfo::parse(&data).expect("parses");
    assert!(!info.is_dll() && info.has_relocations && info.has_exception_table);
    assert!(info.imports.iter().any(|m| m.dll.eq_ignore_ascii_case("kernel32.dll")));
    assert!(info.sections.iter().any(|s| s.name.starts_with(".text")));
    assert!(info.rva_to_file_offset(info.entry_rva).is_some());
}

/// The same damage every run: a linear congruential generator from a fixed seed.
fn damaged(data: &[u8], seed: u64, within: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut next = move || {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 24) as usize
    };
    let mut bytes = data.to_vec();
    for _ in 0..1 + next() % 8 {
        let at = next() % within.min(bytes.len() - 4);
        // Extremes find more than noise does.
        let value = [0u32, 1, u32::MAX, 0x7fff_ffff, 0x8000_0000, next() as u32][next() % 6];
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn never_panics(bytes: &[u8], what: &str) {
    let read = std::panic::catch_unwind(|| {
        if let Ok(info) = ImageInfo::parse(bytes) {
            let _ = (info.rva_to_file_offset(info.entry_rva), info.import_count(), info.subsystem_name());
        }
        let _ = ImportLibrary::parse(bytes);
    });
    assert!(read.is_ok(), "panic reading {what}");
}

#[test]
fn a_cut_off_file_never_panics() {
    let data = image();
    for len in (0..4096).chain((4096..data.len()).step_by(997)) {
        never_panics(&data[..len], &format!("the first {len} bytes"));
    }
}

#[test]
fn damaged_headers_and_tables_never_panic() {
    let data = image();
    let info = ImageInfo::parse(&data).unwrap();
    // The headers, then each section that holds tables.
    let mut places = vec![(0, 4096)];
    places.extend(
        info.sections.iter().filter(|s| !s.name.starts_with(".text")).map(|s| (s.file_offset as usize, s.file_size as usize)),
    );
    let mut bytes = data.clone();
    for (start, len) in places {
        if len < 8 {
            continue;
        }
        let end = (start + len).min(data.len());
        for seed in 0..600 {
            let part = damaged(&data[start..end], seed, len);
            bytes[start..end].copy_from_slice(&part);
            never_panics(&bytes, &format!("damage {seed} at {start:#x}"));
            bytes[start..end].copy_from_slice(&data[start..end]);
        }
    }
}
