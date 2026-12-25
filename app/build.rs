fn main() {
    println!("cargo:rerun-if-changed=assets/laserdesk.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/laserdesk.ico").set("ProductName", "LaserDesk").set("FileDescription", "LaserDesk");
        r.compile().expect("the program icon could not be added");
    }
}
