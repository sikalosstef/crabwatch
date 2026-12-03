//! Windows only: embed the app icon, version details (shown in Explorer's
//! Properties > Details and Task Manager) and an application manifest.

fn main() {
    println!("cargo:rerun-if-changed=assets/crabwatch.ico");
    println!("cargo:rerun-if-changed=assets/crabwatch.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/crabwatch.ico")
        .set_manifest_file("assets/crabwatch.manifest")
        .set("ProductName", "Crabwatch")
        .set("FileDescription", "Crabwatch - status overlay for AI coding agents")
        .set("CompanyName", "Crabwatch contributors")
        .set("LegalCopyright", "Copyright (c) 2026 Crabwatch contributors. MIT License.")
        .set("OriginalFilename", "crabwatch.exe")
        .set("InternalName", "crabwatch")
        .set("Comments", "https://github.com/sikalosstef/crabwatch");
    if let Err(e) = res.compile() {
        panic!("embedding Windows resources failed: {e}");
    }
}
