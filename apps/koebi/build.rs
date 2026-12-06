//! Embeds the application's icons in the Windows executable: Explorer, shortcuts and pinned task
//! bar buttons read them from there (running windows get theirs from `src/app_icon.rs`).
//!
//! - Group 1, `platform/windows/koebi.ico`: the application's icon, the first, which Explorer
//!   shows for the executable.
//! - Group 2, `platform/windows/koebi-document.ico`: the icon of Koebi's documents, which their
//!   registered type names (`DefaultIcon`, `src/association.rs`).
//!
//! Both are drawn from `crates/koebi-icons/icons/app/` and kept up to date by a test of
//! `src/app_icon.rs`. They become a compiled resource file, the format `rc.exe` writes, which the
//! MSVC linker takes as an input. Other targets need nothing here.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a build script talks to Cargo on stdout and reports its errors on stderr"
)]

use std::path::PathBuf;
use std::{env, fs, process};

/// Resource types.
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
/// Movable, discardable (and pure, for the group): what `rc.exe` gives icons.
const ICON_FLAGS: u16 = 0x1010;
const GROUP_FLAGS: u16 = 0x1030;
/// English (United States), `rc.exe`'s default.
const LANGUAGE: u16 = 0x0409;
/// The icon files of `platform/windows`, in the order of their groups' numbers (from 1).
const ICONS: [&str; 2] = ["koebi.ico", "koebi-document.ico"];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    for ico in ICONS {
        println!("cargo::rerun-if-changed=../../platform/windows/{ico}");
    }
    let windows = env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    let msvc = env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|target_env| target_env == "msvc");
    if !windows || !msvc {
        return;
    }
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by Cargo"));
    let icons: Result<Vec<_>, String> = ICONS
        .iter()
        .map(|name| {
            let path = manifest.join("../../platform/windows").join(name);
            fs::read(&path)
                .map(|bytes| (*name, bytes))
                .map_err(|error| format!("{}: {error}", path.display()))
        })
        .collect();
    let resources = icons.and_then(|icons| compile(&icons));
    match resources {
        Ok(res) => {
            let path = out.join("koebi.res");
            if let Err(error) = fs::write(&path, res) {
                eprintln!("error: cannot write {}: {error}", path.display());
                process::exit(1);
            }
            println!("cargo::rustc-link-arg-bins={}", path.display());
        }
        Err(error) => {
            eprintln!("error: {error}");
            process::exit(1);
        }
    }
}

fn u16_at(bytes: &[u8], at: usize, name: &str) -> Result<u16, String> {
    bytes
        .get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| format!("{name} is truncated"))
}

fn u32_at(bytes: &[u8], at: usize, name: &str) -> Result<u32, String> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| format!("{name} is truncated"))
}

/// One resource: its header (numeric type and name) and its data, padded to four bytes.
fn resource(
    out: &mut Vec<u8>,
    kind: u16,
    name: u16,
    flags: u16,
    data: &[u8],
) -> Result<(), String> {
    let size = u32::try_from(data.len()).map_err(|_| "an icon is too large".to_owned())?;
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&32_u32.to_le_bytes());
    out.extend_from_slice(&[0xFF, 0xFF]);
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&[0xFF, 0xFF]);
    out.extend_from_slice(&name.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes()); // data version
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&LANGUAGE.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes()); // version
    out.extend_from_slice(&0_u32.to_le_bytes()); // characteristics
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(4), 0);
    Ok(())
}

/// The resource file of the icons of ICO files: one icon resource per image, numbered on across
/// files, and for each file the group that lists its images, numbered from 1.
fn compile(icos: &[(&str, Vec<u8>)]) -> Result<Vec<u8>, String> {
    // A resource file starts with an empty resource.
    let mut res = vec![0_u8; 32];
    res[4] = 32;
    res[8..10].copy_from_slice(&[0xFF, 0xFF]);
    res[12..14].copy_from_slice(&[0xFF, 0xFF]);
    let mut id = 0_u16;
    for (number, (name, ico)) in (1_u16..).zip(icos) {
        if u16_at(ico, 0, name)? != 0 || u16_at(ico, 2, name)? != 1 {
            return Err(format!("{name} is not an icon file"));
        }
        let count = u16_at(ico, 4, name)?;
        let mut group = Vec::new();
        group.extend_from_slice(&[0, 0, 1, 0]);
        group.extend_from_slice(&count.to_le_bytes());
        for index in 0..count {
            let entry = 6 + 16 * usize::from(index);
            let header = ico
                .get(entry..entry + 8)
                .ok_or_else(|| format!("{name} is truncated"))?;
            let size = u32_at(ico, entry + 8, name)?;
            let offset = u32_at(ico, entry + 12, name)? as usize;
            let image = ico
                .get(offset..offset + size as usize)
                .ok_or_else(|| format!("{name} is truncated"))?;
            id = id
                .checked_add(1)
                .ok_or_else(|| "too many icon images".to_owned())?;
            resource(&mut res, RT_ICON, id, ICON_FLAGS, image)?;
            // The group's entry: the ICO entry with the resource's number for its offset.
            group.extend_from_slice(header);
            group.extend_from_slice(&size.to_le_bytes());
            group.extend_from_slice(&id.to_le_bytes());
        }
        resource(&mut res, RT_GROUP_ICON, number, GROUP_FLAGS, &group)?;
    }
    Ok(res)
}
