use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let assets = manifest_dir.join("..").join("..").join("assets");
    let icon = assets.join("salah-time.ico");
    let manifest = manifest_dir.join("app.manifest");
    let chime = assets.join("Audio").join("chime.wav");

    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rerun-if-changed={}", chime.display());

    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "2.2.0".into());
    let mut res = winresource::WindowsResource::new();
    res.set_icon(icon.to_str().expect("icon path is valid UTF-8"));
    res.set_manifest_file(manifest.to_str().expect("manifest path is valid UTF-8"));
    res.set("ProductName", "SalahTime");
    res.set("FileDescription", "SalahTime");
    res.set("ProductVersion", &version);
    res.set("FileVersion", &format!("{version}.0"));
    res.set("OriginalFilename", "SalahTime.exe");
    res.set("InternalName", "SalahTime");
    res.set("LegalCopyright", "SalahTime contributors");
    if let Err(error) = res.compile() {
        println!("cargo:warning=Windows resources could not be embedded: {error}");
    }

    // Copy the built-in chime next to the produced executable (the app resolves it as
    // `<exe dir>\Audio\chime.wav`, exactly like the original WPF build output).
    copy_chime(&chime);
}

/// Copies the built-in chime into `<target>/<profile>/Audio/chime.wav`.
fn copy_chime(chime: &Path) {
    // Walk up from OUT_DIR to the directory whose parent is named `target`
    // (`target/<profile>/build/<pkg>-<hash>/out`).
    let out_dir = env::var("OUT_DIR").ok().map(PathBuf::from);
    let target_dir = match out_dir.as_deref().and_then(profile_dir_from_out) {
        Some(profile_dir) => profile_dir,
        None => return,
    };
    let target_dir = target_dir.join("Audio");
    if let Err(error) = fs::create_dir_all(&target_dir) {
        println!(
            "cargo:warning=could not create {}: {error}",
            target_dir.display()
        );
        return;
    }
    if let Err(error) = fs::copy(chime, target_dir.join("chime.wav")) {
        println!("cargo:warning=could not copy chime.wav: {error}");
    }
}

/// From `target/<profile>/build/<pkg>-<hash>/out`, returns `target/<profile>`.
fn profile_dir_from_out(out_dir: &Path) -> Option<PathBuf> {
    let mut current = out_dir;
    loop {
        let parent = current.parent()?;
        if parent
            .file_name()
            .map(|name| name == "target")
            .unwrap_or(false)
        {
            return Some(current.to_path_buf());
        }
        current = parent;
    }
}
