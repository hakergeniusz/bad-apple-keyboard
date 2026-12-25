//! GK630K RGB Control: native GTK4/libadwaita RGB controller for the
//! SPC Gear GK630K (Evision 3299:4E5A).

mod app;
mod device;
mod effects;
mod layout;
mod palette;
mod protocol;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("GK630K RGB Control (GTK4 / libadwaita)");
        println!("Usage: gk630k-rgb [--mock]");
        println!("  --mock   Use the simulated keyboard instead of hidraw hardware");
        println!("  -h, --help  Show this help");
        return;
    }
    let force_mock = args.iter().any(|a| a == "--mock");
    app::run(force_mock);
}
