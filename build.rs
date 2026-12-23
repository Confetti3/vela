//! Puts the icon and the version into vela.exe.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/vela.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/icon/vela.ico")
        .set("ProductName", "Vela")
        .set("FileDescription", "Vela")
        .set("LegalCopyright", "Copyright (c) 2026 Confetti3")
        .compile()
        .expect("the icon goes into vela.exe with the Windows SDK's rc.exe");
}
