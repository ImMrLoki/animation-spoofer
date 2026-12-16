//! Animation Spoofer: free, open-source (GPL-3.0) Roblox animation reuploader.
//!
//! Based on kartFr/Asset-Reuploader (GPL-3.0), https://github.com/kartFr/Asset-Reuploader
//!
//! What this program does on the network, all of it:
//! * listens on 127.0.0.1 only (for the Studio plugin and the settings page);
//! * talks to *.roblox.com (with your key/cookie) and downloads animation files
//!   from Roblox's CDN *.rbxcdn.com (without them).
//! There is no telemetry, no update check and no other host.

mod config;
mod jobs;
mod roblox;
mod secrets;
mod server;
mod urlguard;

#[cfg(test)]
mod tests;

use std::sync::Arc;

fn log(line: &str) {
    println!("{line}");
}

fn open_in_browser(url: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (op, target) = (wide("open"), wide(url));
        // SAFETY: both strings are NUL-terminated and outlive the call.
        unsafe {
            ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
        }
    }
    #[cfg(not(windows))]
    let _ = url;
}

fn main() {
    let cfg_path = config::Config::default_path();
    let cfg = config::Config::load(&cfg_path);
    let port = cfg.port;

    #[cfg(windows)]
    let store: Box<dyn secrets::SecretStore> = Box::new(secrets::CredentialManager::new("AnimationSpoofer"));
    #[cfg(not(windows))]
    let store: Box<dyn secrets::SecretStore> = Box::new(secrets::MemoryStore::default());

    println!("Animation Spoofer {} - free and open source (GPL-3.0)", env!("CARGO_PKG_VERSION"));
    println!("Based on Asset-Reuploader by kartFr: https://github.com/kartFr/Asset-Reuploader");
    println!("Only reupload animations you have the right to use.");
    println!();

    let server = match tiny_http::Server::http(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Could not listen on 127.0.0.1:{port}: {e}");
            eprintln!("Is Animation Spoofer already running? Close the other window and try again.");
            eprintln!("Press Enter to close.");
            let _ = std::io::stdin().read_line(&mut String::new());
            std::process::exit(1);
        }
    };

    let app = Arc::new(server::App::new(cfg, Some(cfg_path.clone()), store, roblox::Endpoints::roblox(), log));
    let url = format!("http://127.0.0.1:{port}/?t={}", app.token);
    println!("Settings page: {url}");
    println!("Studio plugin port: {port}");
    println!("Settings file: {} (no secrets in it)", cfg_path.display());
    println!("Keep this window open while you spoof. Close it to quit.");
    println!();
    if !std::env::args().any(|a| a == "--no-browser") {
        open_in_browser(&url);
    }
    server::serve(app, server);
}
