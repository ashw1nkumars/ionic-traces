fn main() {
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        Some("--version") | Some("-V") => println!("ionic {}", env!("CARGO_PKG_VERSION")),
        _ => {
            eprintln!("usage: ionic --version");
            std::process::exit(2);
        }
    }
}
