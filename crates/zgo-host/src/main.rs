#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! User-session daemon and UI host executable (`zgo-host.exe`) for zGo.

use zgo_translate::provider_catalog;

fn print_status() {
    let providers = provider_catalog();
    println!(
        "zGo host v{} ({} translation providers registered)",
        zgo_core::version(),
        providers.len()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--status") {
        print_status();
        return;
    }

    #[cfg(target_os = "windows")]
    {
        let start_minimized = args
            .iter()
            .any(|a| a == "--background" || a == "--minimized");
        if let Err(err) = zgo_host::win::run_windows_host(!start_minimized) {
            eprintln!("zgo-host fatal error: {err}");
            std::process::exit(1);
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        print_status();
    }
}
