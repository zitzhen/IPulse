use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use ipulse_core::config::Config;
use ipulse_core::engine::{EngineHealth, RecordSyncState, SyncEngine};
use ipulse_core::history::HistoryStore;
use ipulse_core::ip::{IpDetector, IpSourceKind, is_public_ip};
use ipulse_core::paths::AppPaths;
use ipulse_core::provider::cloudflare::CloudflareProvider;
use ipulse_core::webhook::WebhookDispatcher;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "ipulse",
    version,
    about = "IPulse — Cross-platform Cloudflare DDNS client (IPv4 & IPv6)"
)]
struct Cli {
    /// Custom path to config.toml (defaults to OS standard config directory)
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,

    /// Enable verbose debug logging
    #[arg(short, long, global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run continuously in the foreground (network watcher + fallback polling)
    Run,

    /// Detect IPv4/IPv6 and synchronize Cloudflare DNS records once, then exit
    Once,

    /// Check IP detection, Cloudflare token/zones connectivity, and optionally test webhooks
    Check {
        /// Also send a test payload to all enabled webhooks
        #[arg(long)]
        test_webhook: bool,
    },

    /// Generate a commented starter config.toml
    Init {
        /// Overwrite existing config.toml if present
        #[arg(short, long)]
        force: bool,
    },

    /// List local network interfaces and IPv4/IPv6 flags (helpful for NIC-first mode)
    Interfaces,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    init_logging(cli.verbose);

    match run(cli).await {
        Ok(code) => code,
        Err(err) => {
            error!("{err:#}");
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn init_logging(verbose: bool) {
    let default_filter = if verbose {
        "ipulse_core=debug,ipulse=debug"
    } else {
        "ipulse_core=info,ipulse=info"
    };
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_filter));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

async fn run(cli: Cli) -> Result<ExitCode> {
    let paths = AppPaths::resolve(cli.config.as_deref())?;

    match cli.command {
        Commands::Init { force } => {
            if paths.config_file.exists() && !force {
                anyhow::bail!(
                    "config already exists at {} (pass --force to overwrite)",
                    paths.config_file.display()
                );
            }
            if let Some(parent) = paths
                .config_file
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
            {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&paths.config_file, Config::sample_toml())
                .with_context(|| format!("failed to write {}", paths.config_file.display()))?;
            println!("Created starter configuration at {}", paths.config_file.display());
            Ok(ExitCode::SUCCESS)
        }

        Commands::Interfaces => {
            let detector = IpDetector::new()?;
            let ifaces = detector.list_interfaces().await?;
            if ifaces.is_empty() {
                println!("No network interfaces detected.");
                return Ok(ExitCode::SUCCESS);
            }
            for iface in ifaces {
                let state = match (iface.is_up, iface.is_loopback) {
                    (_, true) => "LOOPBACK",
                    (true, false) => "UP",
                    (false, false) => "DOWN",
                };
                println!("{} [{}]", iface.name, state);
                for addr in iface.addresses {
                    let scope = if is_public_ip(addr.addr) {
                        "PUBLIC"
                    } else {
                        "LOCAL/PRIVATE"
                    };
                    let mut flags = Vec::new();
                    if addr.is_temporary {
                        flags.push("TEMP");
                    }
                    if addr.is_deprecated {
                        flags.push("DEPRECATED");
                    }
                    if addr.is_tentative {
                        flags.push("TENTATIVE");
                    }
                    let flag_str = if flags.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", flags.join(", "))
                    };
                    println!("  {}/{}  [{}]{}", addr.addr, addr.prefix_len, scope, flag_str);
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Check { test_webhook } => {
            let cfg = Config::load_or_default(&paths.config_file)
                .with_context(|| format!("failed to load {}", paths.config_file.display()))?;
            println!("Config: {}", paths.config_file.display());

            let detector = IpDetector::new()?;
            if cfg.ip.v4.enabled {
                match detector.detect_v4(&cfg.ip.v4).await {
                    Ok(ip) => println!("IPv4  : {}  ({})", ip.addr, format_source(&ip.source)),
                    Err(err) => println!("IPv4  : FAILED ({err})"),
                }
            } else {
                println!("IPv4  : disabled");
            }

            if cfg.ip.v6.enabled {
                match detector.detect_v6(&cfg.ip.v6).await {
                    Ok(ip) => println!("IPv6  : {}  ({})", ip.addr, format_source(&ip.source)),
                    Err(err) => println!("IPv6  : FAILED ({err})"),
                }
            } else {
                println!("IPv6  : disabled");
            }

            let mut all_ok = true;
            for (name, acc) in &cfg.accounts {
                match acc.resolve_token(name) {
                    Ok(token) => {
                        let cf = CloudflareProvider::new(token, &cfg.api_proxy)?;
                        match cf.verify_token().await {
                            Ok(info) => {
                                let zone_names: Vec<&str> =
                                    info.zones.iter().map(|z| z.name.as_str()).collect();
                                println!(
                                    "Account '{name}': OK (status={}, zones=[{}])",
                                    info.status,
                                    zone_names.join(", ")
                                );
                            }
                            Err(err) => {
                                all_ok = false;
                                println!("Account '{name}': FAILED ({err})");
                            }
                        }
                    }
                    Err(err) => {
                        all_ok = false;
                        println!("Account '{name}': TOKEN UNRESOLVED ({err})");
                    }
                }
            }

            if test_webhook {
                let dispatcher = WebhookDispatcher::new(&cfg.api_proxy)?;
                let enabled_hooks: Vec<_> = cfg.webhooks.iter().filter(|w| w.enabled).collect();
                if enabled_hooks.is_empty() {
                    println!("Webhooks: no enabled webhooks configured");
                }
                for wh in enabled_hooks {
                    match dispatcher.send_test(wh).await {
                        Ok(code) => println!("Webhook '{}': HTTP {code} OK", wh.name),
                        Err(err) => {
                            all_ok = false;
                            println!("Webhook '{}': FAILED ({err})", wh.name);
                        }
                    }
                }
            }

            Ok(if all_ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }

        Commands::Once => {
            let cfg = Config::load(&paths.config_file).with_context(|| {
                format!(
                    "failed to load {} (run `ipulse init` to create a starter config)",
                    paths.config_file.display()
                )
            })?;
            paths.ensure_dirs()?;
            let history = HistoryStore::new(&paths.history_file);
            let snap = SyncEngine::run_once(&cfg, Some(history)).await?;

            if let Some(ip) = &snap.ipv4 {
                println!("IPv4: {} ({})", ip.addr, format_source(&ip.source));
            }
            if let Some(ip) = &snap.ipv6 {
                println!("IPv6: {} ({})", ip.addr, format_source(&ip.source));
            }
            for rec in &snap.records {
                let status = match &rec.state {
                    RecordSyncState::Synced => "SYNCED".to_string(),
                    RecordSyncState::Updated => "UPDATED".to_string(),
                    RecordSyncState::Pending => "PENDING".to_string(),
                    RecordSyncState::Skipped(r) => format!("SKIPPED ({r})"),
                    RecordSyncState::Error(e) => format!("ERROR ({e})"),
                };
                let ip_str = rec
                    .current_ip
                    .map(|ip| ip.to_string())
                    .unwrap_or_else(|| "-".to_string());
                println!("{:<32} {:<5} {:<39} {}", rec.name, rec.record_type, ip_str, status);
            }

            Ok(if snap.health == EngineHealth::Error {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            })
        }

        Commands::Run => {
            let cfg = Config::load(&paths.config_file).with_context(|| {
                format!(
                    "failed to load {} (run `ipulse init` to create a starter config)",
                    paths.config_file.display()
                )
            })?;
            paths.ensure_dirs()?;
            let history = HistoryStore::new(&paths.history_file);

            info!(config = %paths.config_file.display(), "starting IPulse daemon");
            let handle = SyncEngine::spawn(cfg, history)?;

            wait_for_shutdown_signal().await;
            info!("shutdown signal received");
            handle.shutdown().await;
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn format_source(source: &IpSourceKind) -> String {
    match source {
        IpSourceKind::Interface { name, flags } => {
            format!("NIC {name} [{}]", flags.join(","))
        }
        IpSourceKind::Public {
            endpoint,
            fallback_from_interface,
        } => {
            if *fallback_from_interface {
                format!("public fallback via {endpoint}")
            } else {
                format!("public via {endpoint}")
            }
        }
    }
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }

    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
