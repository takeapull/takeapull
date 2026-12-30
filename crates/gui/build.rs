use std::{env, io};

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_edition((1, 19))
        .with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("ui/app.slint compiles");

    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|own| own == "windows") {
        println!("cargo::rerun-if-changed=windows");
        match describe() {
            // whoever only checks the code on another system may have nothing to make them with
            Err(error) if !cfg!(windows) => println!("cargo::warning=no icon: {error}"),
            made => made.expect("the Windows SDK has a resource compiler"),
        }
    }
}

/// Puts the icon, the version and the manifest into the program for Windows. The version is that of the package.
fn describe() -> io::Result<()> {
    winresource::WindowsResource::new()
        .set_icon("windows/icon.ico")
        .set_manifest_file("windows/app.manifest")
        .set("FileDescription", "Take a Pull")
        .set("ProductName", "Take a Pull")
        .set(
            "LegalCopyright",
            "Nikita Chuguevskiy and Take a Pull contributors, GPL-3.0",
        )
        .compile_for("takeapull-gui")
}
