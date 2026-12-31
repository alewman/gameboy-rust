// SPDX-License-Identifier: MIT
//! Where the boot ROM is looked for when none is named. The search reads the environment, which
//! belongs to the whole process, so this file has one test and stays by itself.

use gameboy_rust::boot::find_boot_rom;

/// The file is this test's own, 256 equal bytes: SameBoy's open boot ROM stands in for a DMG's
/// alone.
#[test]
fn the_open_boot_rom_is_a_dmgs_alone() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("boot-search");
    let folder = root.join("reference/src/SameBoy/build/bin/BootROMs");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("dmg_boot.bin"), [0x5A; 256]).unwrap();
    std::env::remove_var("GAMEBOY_BOOT_ROM");
    std::env::set_var("GAMEBOY_NOINTRO_DIR", &root);
    std::env::set_var("GAMEBOY_REFERENCE_ROOT", &root);
    assert_eq!(find_boot_rom("DMG", None).0, Some(vec![0x5A; 256]));
    for name in ["DMG-0", "MGB", "SGB", "SGB2", "CGB"] {
        assert_eq!(find_boot_rom(name, None).0, None, "{name}");
    }
}
