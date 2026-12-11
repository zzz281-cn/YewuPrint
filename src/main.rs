#[cfg(windows)]
mod printer;
#[cfg(windows)]
mod probe;
#[cfg(windows)]
mod service;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => println!("Usage: print-hub-q5 status | label <width-mm> <length-mm> <gap-mm>"),
        [command] if command == "status" => {
            println!("{}", printer::Printer::open()?.binding()?);
        }
        [command, width, length, gap] if command == "label" => {
            let label = probe::Label::parse(width, length, gap)?;
            print!("{}", label.render("PREVIEW"));
        }
        [command] if command == "service" => service::dispatch()?,
        _ => {
            return Err(
                "Usage: print-hub-q5 status | label <width-mm> <length-mm> <gap-mm>".into(),
            );
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The Q5 probe service requires Windows.");
    std::process::exit(1);
}
