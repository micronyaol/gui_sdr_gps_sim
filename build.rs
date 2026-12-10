fn main() {
    println!("cargo:rerun-if-changed=assets/img/icon.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winres::WindowsResource::new();
        resource.set_icon("assets/img/icon.ico");
        resource
            .compile()
            .expect("Failed to embed the Windows application icon");
    }
}
