// SPDX-License-Identifier: MIT
//! Boot ROMs are bring-your-own, and the real one is the default (gameboy-python `boot.py`;
//! its docs/start-here.md "Boot ROMs").
//!
//! Order: a configured path (`override` or `GAMEBOY_BOOT_ROM`, a raw image or a No-Intro
//! `.zip`), then a local No-Intro set's `[BIOS]` zips read in place and checked by SHA-256
//! (`GAMEBOY_NOINTRO_DIR` moves the directory), then SameBoy's open ROM from the reference's
//! `reference/` tree (`GAMEBOY_REFERENCE_ROOT`, default the pinned checkout under `external/`),
//! labelled, because it fails three Mooneye boot-state tests (C7). Nothing is ever copied into
//! this repository.
//!
//! Until 2026-11-26 dmg-sim's `quickboot.bin` came before SameBoy's ROM; dmg-sim is set aside
//! for the author's wishes (furrtek's lineage: docs/provenance.md "Author respect").

use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// boot ROM name (machines::Machine::boot_rom) -> (zip under the No-Intro directory, SHA-256)
pub const LOCAL: [(&str, &str, &str); 6] = [
    (
        "DMG",
        "Nintendo - Game Boy/[BIOS] Nintendo Game Boy Boot ROM (World) (Rev 1).zip",
        "cf053eccb4ccafff9e67339d4e78e98dce7d1ed59be819d2a1ba2232c6fce1c7",
    ),
    (
        "DMG0",
        "Nintendo - Game Boy/[BIOS] Nintendo Game Boy Boot ROM (Japan) (En).zip",
        "26e71cf01e301e5dc40e987cd2ecbf6d0276245890ac829db2a25323da86818e",
    ),
    (
        "CGB",
        "Nintendo - Game Boy Color/[BIOS] Nintendo Game Boy Color Boot ROM (World) (Rev 1).zip",
        "b4f2e416a35eef52cba161b159c7c8523a92594facb924b3ede0d722867c50c7",
    ),
    (
        "MGB",
        "Nintendo - Game Boy/[BIOS] Nintendo Game Boy Pocket Boot ROM (World).zip",
        "a8cb5f4f1f16f2573ed2ecd8daedb9c5d1dd2c30a481f9b179b5d725d95eafe2",
    ),
    // The SGB-CPU's boot ROMs sit in No-Intro's SNES set as the cartridges' enhancement chips
    // (2026-12-09)
    (
        "SGB",
        "Nintendo - Super Nintendo Entertainment System/Super Game Boy SGB-CPU (World) (Enhancement Chip).zip",
        "0e4ddff32fc9d1eeaae812a157dd246459b00c9e14f2f61751f661f32361e360",
    ),
    (
        "SGB2",
        "Nintendo - Super Nintendo Entertainment System/Super Game Boy 2 SGB2-CPU (Japan) (Enhancement Chip).zip",
        "fd243c4fb27008986316ce3df29e9cfbcdc0cd52704970555a8bb76edbec3988",
    ),
];

pub fn nointro() -> PathBuf {
    PathBuf::from(
        std::env::var("GAMEBOY_NOINTRO_DIR")
            .or_else(|_| std::env::var("NO_INTRO_DIR"))
            .unwrap_or_else(|_| "No-Intro".into()),
    )
}

fn reference_root() -> PathBuf {
    std::env::var("GAMEBOY_REFERENCE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("external/gameboy-python"))
}

fn sameboy_open() -> PathBuf {
    reference_root().join("reference/src/SameBoy/build/bin/BootROMs/dmg_boot.bin")
}

fn is_zip(path: &Path) -> bool {
    path.extension()
        .map(|e| e.eq_ignore_ascii_case("zip"))
        .unwrap_or(false)
}

/// The image: a raw file, or the first `.gb`/`.gbc` in a zip, else its first member
/// (gameboy-python `frontend.py` `read_rom`).
pub fn read_rom(path: &Path) -> std::io::Result<Vec<u8>> {
    if !is_zip(path) {
        return std::fs::read(path);
    }
    let file = std::fs::File::open(path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(std::io::Error::other)?;
    let mut chosen = 0; // in an empty zip there is no member 0: an error
    for i in 0..archive.len() {
        let name = archive.by_index_raw(i).map_err(std::io::Error::other)?;
        let name = name.name().to_ascii_lowercase();
        if name.ends_with(".gb") || name.ends_with(".gbc") {
            chosen = i;
            break;
        }
    }
    let mut member = archive.by_index(chosen).map_err(std::io::Error::other)?;
    let mut out = Vec::new();
    member.read_to_end(&mut out)?;
    Ok(out)
}

/// The first member of a zip, or the file itself.
pub fn read_image(path: &Path) -> std::io::Result<Vec<u8>> {
    if is_zip(path) {
        let file = std::fs::File::open(path)?;
        let mut archive = zip::ZipArchive::new(file).map_err(std::io::Error::other)?;
        let mut member = archive.by_index(0).map_err(std::io::Error::other)?;
        let mut out = Vec::new();
        member.read_to_end(&mut out)?;
        return Ok(out);
    }
    std::fs::read(path)
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The boot image for `name` and a label saying where it came from (None: skip boot).
pub fn find_boot_rom(name: &str, override_path: Option<&Path>) -> (Option<Vec<u8>>, String) {
    let env = std::env::var("GAMEBOY_BOOT_ROM").ok().map(PathBuf::from);
    let chosen = override_path.map(Path::to_path_buf).or(env);
    if let Some(chosen) = chosen {
        if let Ok(image) = read_image(&chosen) {
            let label = format!(
                "boot ROM {}",
                chosen.file_name().unwrap_or_default().to_string_lossy()
            );
            return (Some(image), label);
        }
    }
    if let Some((_, relative, digest)) = LOCAL.iter().find(|(n, _, _)| *n == name) {
        let path = nointro().join(relative);
        if path.exists() {
            if let Ok(image) = read_image(&path) {
                if sha256_hex(&image) == *digest {
                    return (Some(image), "real boot ROM".into());
                }
            }
        }
    }
    if name == "DMG" && sameboy_open().exists() {
        if let Ok(image) = std::fs::read(sameboy_open()) {
            return (
                Some(image),
                "SameBoy open boot ROM: boot-state tests unreliable".into(),
            );
        }
    }
    (None, "none found: skip-boot state".into())
}
