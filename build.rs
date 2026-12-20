fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon.ico");
        if let Err(error) = resource.compile() {
            // Sin el SDK de Windows el icono no se incrusta, pero el programa
            // sigue compilando.
            println!("cargo:warning=No se pudo incrustar el icono: {error}");
        }
    }
}
