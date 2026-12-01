fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("ui/app.slint does not compile");

    // The icon Explorer, the taskbar and shortcuts show, and the name in the file's properties.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "Wiki Tracker")
            .set("FileDescription", "Wiki Tracker")
            .set("LegalCopyright", "[CC]AfterMath")
            .compile()
            .expect("the icon could not be added to the program");
    }
}
