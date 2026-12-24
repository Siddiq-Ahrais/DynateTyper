fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=../../assets/icons/icon.ico");
        println!("cargo:rerun-if-changed=app.manifest");
        winresource::WindowsResource::new()
            .set_icon("../../assets/icons/icon.ico")
            .set_manifest_file("app.manifest")
            .compile()
            .expect("Windows resources");
    }
}
