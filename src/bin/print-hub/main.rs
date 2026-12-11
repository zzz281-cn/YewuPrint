#[cfg(windows)]
mod app;
#[cfg(windows)]
mod discovery;
#[cfg(windows)]
mod document;
#[cfg(windows)]
mod enrollment;
#[cfg(windows)]
mod enrollment_client;
#[cfg(windows)]
mod ipp;
#[cfg(windows)]
mod printing;
#[cfg(windows)]
#[path = "../../printer.rs"]
mod q5_usb;
#[cfg(windows)]
mod raster;
#[cfg(windows)]
mod store;
#[cfg(windows)]
mod web;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    app::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Print Hub requires Windows.");
    std::process::exit(1);
}
