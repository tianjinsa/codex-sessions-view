#[cfg(windows)]
#[path = "src/brand.rs"]
mod brand;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=src/brand.rs");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        use ico::{IconDir, IconDirEntry, IconImage, ResourceType};
        let mut icons = IconDir::new(ResourceType::Icon);
        for size in [16, 24, 32, 48, 64, 128, 256] {
            let img = IconImage::from_rgba_data(size, size, brand::rgba(size));
            icons.add_entry(IconDirEntry::encode(&img)?);
        }
        let path =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("ledger.ico");
        icons.write(std::fs::File::create(&path)?)?;
        winresource::WindowsResource::new()
            .set("ProductName", "Codex Session Ledger")
            .set("FileDescription", "Codex Session Ledger")
            .set("OriginalFilename", "codex-sessions-view.exe")
            .set_icon(&path.to_string_lossy())
            .compile_for("codex-sessions-view")?;
    }
    Ok(())
}
