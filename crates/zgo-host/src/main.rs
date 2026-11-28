//! User-session daemon and UI host for zGo.

fn main() {
    let providers = zgo_translate::provider_catalog();
    println!(
        "zGo host scaffold v{} ({} translation providers registered)",
        zgo_core::version(),
        providers.len()
    );
}
