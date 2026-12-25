//! `nexonic-relay`: see lib.rs. Settings come from the environment:
//! `PORT` (8080), `NEXO_RELAY_KEY` (password computers need; empty lets anyone use this relay).

use std::net::TcpListener;

fn main() -> std::io::Result<()> {
    let port = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080u16);
    let key = std::env::var("NEXO_RELAY_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty());
    let listener = TcpListener::bind(("0.0.0.0", port))?;
    println!(
        "Nexo relay on port {port}, {}.",
        if key.is_some() {
            "with a password"
        } else {
            "open to every computer (set NEXO_RELAY_KEY to change that)"
        }
    );
    nexonic_relay::serve(listener, key, nexonic_relay::Waits::default())
}
