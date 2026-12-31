use helm::cli;

#[cfg(target_os = "macos")]
fn main() -> Result<(), helm_window::Error> {
    match cli::parse(std::env::args_os().skip(1)) {
        cli::Args::Gui { open_url } => helm::app::run(open_url),
        other => std::process::exit(cli::execute(other)),
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    std::process::exit(cli::execute(cli::parse(std::env::args_os().skip(1))))
}
