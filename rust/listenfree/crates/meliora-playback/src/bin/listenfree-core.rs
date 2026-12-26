//! Formal local headless playback executable. The profile is explicit;
//! development tests use an isolated directory, not the existing GUI data.
use anyhow::{Context, Result, ensure};
use meliora_playback::core_ipc::{
    CoreClient, CoreLaunchMode, Request, ensure_core_running, serve, serve_authorized,
    serve_library,
};
use std::{
    io::{Read, Write},
    path::PathBuf,
};
// The existing Windows core diagnostics link mimalloc statistics; use the
// same allocator as the GUI rather than linking an unused allocator.
#[cfg(windows)]
#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let verb = args.next().context(
        "usage: listenfree-core serve|serve-library|serve-authorized|ensure|ensure-library|request <absolute-profile>",
    )?;
    let profile = PathBuf::from(args.next().context("explicit core profile required")?);
    ensure!(
        profile.is_absolute() && args.next().is_none(),
        "use an explicit absolute core profile"
    );
    if verb == "serve" {
        serve(&profile)
    } else if verb == "serve-library" {
        serve_library(&profile)
    } else if verb == "serve-authorized" {
        serve_authorized(&profile)
    } else if verb == "ensure" {
        // Same launch path as the GUI; useful for lifecycle acceptance without
        // requiring a window or an audio device. No arbitrary executable path.
        ensure_core_running(&profile, CoreLaunchMode::Local)
    } else if verb == "ensure-library" {
        // Same catalog-bound launcher as the real GUI, in an explicitly
        // selected diagnostic portable profile.
        meliora_core::paths::initialize_preview_paths(&std::env::current_exe()?)?;
        ensure_core_running(&profile, CoreLaunchMode::Library)
    } else if verb == "request" {
        // Request bodies arrive over stdin, not argv. The endpoint key never
        // leaves its protected profile except in the process that owns it.
        let mut b = Vec::new();
        std::io::stdin()
            .take(64 * 1024 * 1024 + 1)
            .read_to_end(&mut b)?;
        ensure!(b.len() <= 64 * 1024 * 1024, "request exceeds frame limit");
        let request: Request = serde_json::from_slice(&b)?;
        let mut client = CoreClient::connect(&profile)?;
        let reply = client.request(&request)?;
        let mut out = std::io::stdout().lock();
        serde_json::to_writer(&mut out, &reply)?;
        out.write_all(b"\n")?;
        Ok(())
    } else {
        anyhow::bail!(
            "usage: listenfree-core serve|serve-library|serve-authorized|ensure|ensure-library|request <absolute-profile>"
        )
    }
}
