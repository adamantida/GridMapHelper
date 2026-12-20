//! Встраивает иконку приложения в ресурсы Windows-исполняемого файла.
//!
//! Использует `rc.exe` из Windows SDK (без дополнительных крейтов); на
//! не-Windows целях шаг пропускается. Ресурс линкуется только в bin-цели,
//! поэтому библиотека и тесты не получают лишних зависимостей.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let resource = out_dir.join("gridmap_helper_icon.res");
    let rc = find_rc(&manifest_dir)
        .expect("rc.exe не найден: установите Windows SDK или укажите путь в переменной RC");

    let status = Command::new(&rc)
        .current_dir(&manifest_dir)
        .arg("/nologo")
        .arg("/fo")
        .arg(&resource)
        .arg("assets/app.rc")
        .status()
        .unwrap_or_else(|error| panic!("не удалось запустить {}: {error}", rc.display()));
    assert!(
        status.success(),
        "rc.exe не смог собрать ресурс иконки (код {status})"
    );

    println!("cargo:rustc-link-arg-bins={}", resource.display());
}

fn find_rc(manifest_dir: &Path) -> Option<PathBuf> {
    if let Some(path) = env::var_os("RC").map(PathBuf::from)
        && path.is_file()
    {
        return Some(path);
    }
    if let Some(path) = env::var_os("PATH") {
        for directory in env::split_paths(&path) {
            for name in ["rc.exe", "rc"] {
                let candidate = directory.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let kits = env::var_os("ProgramFiles(x86)").or_else(|| env::var_os("ProgramFiles"))?;
    let bin_root = PathBuf::from(kits)
        .join("Windows Kits")
        .join("10")
        .join("bin");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&bin_root)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    for version in versions.into_iter().rev() {
        let candidate = version.join(arch).join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    // Запасной путь для нестандартной раскладки SDK рядом с проектом.
    let fallback = manifest_dir
        .join("target")
        .join("windows-sdk")
        .join("rc.exe");
    fallback.is_file().then_some(fallback)
}
