//! `cadenze-sync`: run the sync server and manage the devices allowed to use it.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "\
cadenze-sync: sync server for Cadenze (see docs/design/sync.md)

Usage: cadenze-sync [--data <dir>] <command>

Commands:
  serve [--listen <addr:port>] [--public]
        Run the server. Listens on 127.0.0.1:8787 by default; publish it on
        your tailnet with `tailscale serve --bg 8787`. Refuses an address
        reachable from the internet unless --public is given.
  add-device <name>   Print a one-time code (valid 24 hours) to enrol a device
  devices             List devices and when each last synced
  revoke <name|id>    Stop a device from syncing
  compact             Drop changes that newer ones replace (also runs daily)

Options:
  --data <dir>   Data folder (default: $CADENZE_SYNC_DATA or /var/lib/cadenze-sync)
";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let data = take_option(&mut args, "--data")
        .or_else(|| std::env::var("CADENZE_SYNC_DATA").ok())
        .unwrap_or_else(|| "/var/lib/cadenze-sync".into());
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    match rt.block_on(run(PathBuf::from(data), args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cadenze-sync: {e}");
            ExitCode::FAILURE
        }
    }
}

fn take_option(args: &mut Vec<String>, name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    args.remove(i);
    (i < args.len()).then(|| args.remove(i))
}

fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    let found = args.iter().any(|a| a == name);
    args.retain(|a| a != name);
    found
}

async fn run(data: PathBuf, mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = (!args.is_empty()).then(|| args.remove(0)) else {
        print!("{USAGE}");
        return Ok(());
    };
    match command.as_str() {
        "serve" => {
            let listen =
                take_option(&mut args, "--listen").unwrap_or_else(|| "127.0.0.1:8787".into());
            let public = take_flag(&mut args, "--public");
            if !public && !cadenze_sync::private_listen_address(&listen) {
                return Err(format!(
                    "{listen} may be reachable from the internet. Listen on 127.0.0.1 and use \
                     `tailscale serve`, or pass --public if you really mean it."
                ));
            }
            let state = cadenze_sync::open(&data).await?;
            let pool = state.pool.clone();
            tokio::spawn(async move {
                let mut every = tokio::time::interval(Duration::from_secs(24 * 3600));
                loop {
                    every.tick().await;
                    match cadenze_sync::compact(&pool).await {
                        Ok(0) => {}
                        Ok(n) => eprintln!("compacted {n} replaced changes"),
                        Err(e) => eprintln!("compaction failed: {e}"),
                    }
                }
            });
            let listener = tokio::net::TcpListener::bind(&listen)
                .await
                .map_err(|e| format!("Can't listen on {listen}: {e}"))?;
            eprintln!(
                "cadenze-sync {} listening on {listen}, data in {}",
                env!("CARGO_PKG_VERSION"),
                data.display()
            );
            axum::serve(listener, cadenze_sync::router(state))
                .with_graceful_shutdown(async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await
                .map_err(|e| e.to_string())
        }
        "add-device" => {
            let name = args.join(" ");
            let state = cadenze_sync::open(&data).await?;
            let code = cadenze_sync::add_device(&state.pool, &name).await?;
            println!("Enrolment code for \"{}\": {code}", name.trim());
            println!(
                "Enter it in Cadenze on that device (Settings → Sync) within {} hours. It works once.",
                cadenze_sync::ENROLL_HOURS
            );
            Ok(())
        }
        "devices" => {
            let state = cadenze_sync::open(&data).await?;
            let devices = cadenze_sync::list_devices(&state.pool)
                .await
                .map_err(|e| e.to_string())?;
            if devices.is_empty() {
                println!("No devices yet. Add one with: cadenze-sync add-device \"<name>\"");
            }
            for d in devices {
                let status = match &d.revoked_at {
                    Some(at) => format!("revoked {at}"),
                    None => format!("last sync {}", d.last_seen_at.as_deref().unwrap_or("never")),
                };
                println!(
                    "{:<24} {}  {}  (applied up to #{})",
                    d.name, d.id, status, d.acked_seq
                );
            }
            Ok(())
        }
        "revoke" => {
            let which = args.join(" ");
            let state = cadenze_sync::open(&data).await?;
            let name = cadenze_sync::revoke(&state.pool, which.trim()).await?;
            println!("Revoked \"{name}\". It can't sync any more; its data on the device stays.");
            Ok(())
        }
        "compact" => {
            let state = cadenze_sync::open(&data).await?;
            let n = cadenze_sync::compact(&state.pool)
                .await
                .map_err(|e| e.to_string())?;
            println!("Dropped {n} replaced changes.");
            Ok(())
        }
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command {other}. Run cadenze-sync help.")),
    }
}
