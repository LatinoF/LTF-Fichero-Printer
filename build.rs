//! Embeds the app icon and the names Windows shows for the program.

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=build.rs");
    winresource::WindowsResource::new()
        .set_icon_with_id(
            &format!("{}/assets/app.ico", env!("CARGO_MANIFEST_DIR")).replace('\\', "/"),
            "1",
        )
        .set("ProductName", "LTF Fichero Printer")
        .set("FileDescription", "LTF Fichero Printer")
        .compile()
        .expect("embed the application icon");
}
