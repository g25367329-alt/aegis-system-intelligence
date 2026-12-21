fn main() {
    println!("cargo:rerun-if-changed=assets/aegis.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/aegis.ico")
            .set("ProductName", "AEGIS System Intelligence")
            .set("FileDescription", "AEGIS System Intelligence")
            .compile().expect("embed Windows application icon");
    }
}
