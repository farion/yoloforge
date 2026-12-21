#[macro_use]
mod process_logging;
use anyhow::{ensure, Context, Result};
use clap::Parser;
use std::{env, net::SocketAddr, path::PathBuf};
mod managed_opencode;
mod factory_sessions;

#[derive(Parser)]
#[command(
    version,
    about = "Factory control service with PostgreSQL project and ticket storage"
)]
struct Args {
    /// Read-only preflight of legacy storage contracts; requires DATABASE_URL.
    #[arg(long)]
    check_storage_migration: bool,
    #[arg(long, default_value = "127.0.0.1:7432")]
    listen: SocketAddr,
    /// Local state prefix, including bundled PostgreSQL when DATABASE_URL is absent.
    #[arg(long, default_value = ".factory-data/factory")]
    database: PathBuf,
    /// Persistent bare Git repository directory. Copy and verify the current directory before switching.
    #[arg(long)]
    project_sync_root: Option<PathBuf>,
    /// Permit a container interface bind. Publish its port on host loopback only.
    #[arg(long)]
    allow_container_network: bool,
    /// Optional private ntfy configuration for durable background question notifications.
    #[arg(long)]
    push_config: Option<PathBuf>,
    /// Single-user Factory only: lets the Merger use Claude Agent with the existing Claude Code login in this absolute directory.
    #[arg(long)]
    claude_agent_config_dir: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    if args.check_storage_migration {
        let url=env::var("DATABASE_URL").ok().filter(|s|!s.is_empty())
            .context("--check-storage-migration requires DATABASE_URL; no embedded database is started")?;
        let report=factoryd::store::migration_check::check_url(url)?;
        println!("{report}");
        ensure!(report.failed_records==0,
            "Storage migration blocked: add the diagnosed closed adapters and rerun the read-only preflight");
        return Ok(());
    }
    let trusted_client_proxy = match env::var("YOLOFORGE_TRUSTED_CLIENT_PROXY") {
        Ok(value) if value.is_empty() => None,
        Ok(value) => Some(factoryd::TrustedClientProxy(
            value
                .parse()
                .context("YOLOFORGE_TRUSTED_CLIENT_PROXY must be a single IP address")?,
        )),
        Err(env::VarError::NotPresent) => None,
        Err(error) => return Err(error).context("Cannot read YOLOFORGE_TRUSTED_CLIENT_PROXY"),
    };
    let push_config = args
        .push_config
        .as_deref()
        .map(factoryd::push::Config::load)
        .transpose()?;
    let token = match (env::var("FACTORY_TOKEN"), env::var_os("FACTORY_TOKEN_FILE")) {
        (Ok(_), Some(_)) => anyhow::bail!("Set only FACTORY_TOKEN or FACTORY_TOKEN_FILE"),
        (Ok(token), None) => token,
        (Err(_), Some(path)) => std::fs::read_to_string(path)
            .context("Cannot read FACTORY_TOKEN_FILE")?
            .trim_end_matches(['\n', '\r'])
            .to_string(),
        _ => String::new(),
    };
    ensure!(
        token.is_empty() || (token.len() >= 32 && token.bytes().all(|b| b.is_ascii_graphic())),
        "FACTORY_TOKEN must be at least 32 printable ASCII bytes"
    );
    ensure!(
        args.listen.ip().is_loopback() || args.allow_container_network,
        "foundation server requires loopback binding; use an SSH tunnel"
    );
    let store = factoryd::store::Store::open_with_git_root(&args.database, args.project_sync_root.as_deref())
        .context("cannot initialize Factory database")?;
    let mut mcp_key = args.database.as_os_str().to_os_string();
    mcp_key.push(".mcp-key");
    let mcp_gateway = factoryd::remote_mcp::Gateway::open(
        &PathBuf::from(mcp_key),
        store
            .has_remote_mcp_key()
            .map_err(|_| anyhow::anyhow!("Cannot check remote MCP vault"))?,
    )?;
    let mcp_gateway = match env::var("FACTORY_MCP_PUBLIC_URL") {
        Ok(origin) => mcp_gateway.with_oauth_origin(&origin)?,
        Err(env::VarError::NotPresent) => mcp_gateway,
        Err(error) => return Err(error.into()),
    };
    if token.is_empty() {
        ensure!(
            store
                .devices()
                .map_err(|_| anyhow::anyhow!("Cannot read device registry"))?
                .iter()
                .any(|d| d.role == factory_core::DeviceRole::Admin && !d.revoked),
            "An initial FACTORY_TOKEN_FILE or active admin device is required"
        );
    }
    let listener = tokio::net::TcpListener::bind(args.listen).await?;
    let (gui_closed, mut gui_shutdown) = tokio::sync::oneshot::channel();
    factory_platform::watch_gui_lifetime(move || { let _ = gui_closed.send(()); })?;
    let mut gui_shutdown = Box::pin(async move {
        if (&mut gui_shutdown).await.is_err() {
            std::future::pending::<()>().await;
        }
    });
    let binary = env::var_os("FACTORY_OPENCODE_BIN").map(PathBuf::from);
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut shutdown = Box::pin(async move {
        #[cfg(unix)]
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = terminate.recv() => {} }
        #[cfg(windows)]
        let _ = tokio::signal::ctrl_c().await;
    });
    if args.claude_agent_config_dir.is_some() { factoryd::store::enable_factory_claude_agent(); }
    let (mut opencode, gateway) = tokio::select! {
        result = managed_opencode::Runtime::start(&args.database, binary.as_deref(),
            args.claude_agent_config_dir.as_deref()) => result?,
        _ = &mut shutdown => return Ok(()),
        _ = &mut gui_shutdown => return Ok(()),
    };
    store
        .enable_model_settings()
        .map_err(|_| anyhow::anyhow!("Could not initialize Factory model settings"))?;
    println!(
        "factoryd {} listening on {}",
        env!("CARGO_PKG_VERSION"),
        listener.local_addr()?
    );
    let stopping = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut merger = tokio::spawn(factory_sessions::run(store.clone(),opencode.execution_client()?,
        format!("http://127.0.0.1:{}",listener.local_addr()?.port()),stopping.clone(),args.claude_agent_config_dir.clone(),gateway.clone(),mcp_gateway.clone(),false,opencode.configuration_directory()));
    let mut engineer = tokio::spawn(factory_sessions::run(store.clone(),opencode.execution_client()?,
        format!("http://127.0.0.1:{}",listener.local_addr()?.port()),stopping.clone(),args.claude_agent_config_dir.clone(),gateway.clone(),mcp_gateway.clone(),true,opencode.configuration_directory()));
    let push = push_config
        .map(|config| tokio::spawn(factoryd::push::run(store.clone(), config, stopping.clone())));
    let supervisor_store = store.clone();
    let token_worker = {
        let store=store.clone();
        let stopping=stopping.clone();
        tokio::spawn(async move {
            let mut interval=tokio::time::interval(std::time::Duration::from_secs(5));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                if stopping.load(std::sync::atomic::Ordering::Relaxed) {break;}
                let store=store.clone();
                match tokio::task::spawn_blocking(move ||store.refresh_token_totals()).await {
                    Ok(Ok(()))=>{},
                    result=>eprintln!("Token aggregation failed: {result:?}; automatic retry follows"),
                }
            }
        })
    };
    let purge_worker = {
        let store = store.clone();
        let stopping = stopping.clone();
        tokio::spawn(async move {
            let idle_delay = std::time::Duration::from_secs(5);
            let active_delay = std::time::Duration::from_millis(250);
            let mut delay = idle_delay;
            loop {
                tokio::time::sleep(delay).await;
                if stopping.load(std::sync::atomic::Ordering::Relaxed) { break; }
                let store = store.clone();
                match tokio::task::spawn_blocking(move || {
                    // Run both maintenance units even if one must retry.
                    let purge=store.advance_input_purges_step();
                    let normalization=store.advance_history_attachment_normalization();
                    purge.and_then(|active|normalization.map(|converted|active || converted))
                }).await {
                    Ok(Ok(active)) => delay = if active { active_delay } else { idle_delay },
                    _ => {
                        delay = idle_delay;
                        eprintln!("Attachment cleanup deferred; durable cursor retained for retry");
                    }
                }
            }
        })
    };
    let observation_worker = {
        let store = store.clone();
        let stopping = stopping.clone();
        tokio::spawn(async move {
            let initial = store.clone();
            match tokio::task::spawn_blocking(move || initial.initialize_sync_work()).await {
                Ok(Ok(())) => {},
                Ok(Err(error)) => eprintln!("Initial project synchronization scan failed: {error:?}"),
                Err(error) => eprintln!("Initial project synchronization worker failed: {error}"),
            }
            loop {
                let projects = store.next_sync_work().await;
                if stopping.load(std::sync::atomic::Ordering::Relaxed) {break;}
                let store = store.clone();
                if let Err(error) = tokio::task::spawn_blocking(move || {
                    for project in projects {
                        // Independent units; one failure must not starve others.
                        for (operation, result) in [
                            ("project synchronization", store.refresh_project_sync_step(project)),
                            ("Git observations", store.refresh_read_observations(project)),
                            ("merge preparation", store.prepare_project_merger_step(project)),
                        ] {
                            if let Err(error) = result {
                                eprintln!("{operation} for {project} failed: {error:?}; waiting for a project event or restart");
                            }
                        }
                    }
                }).await {
                    eprintln!("Project synchronization worker failed: {error}; waiting for a project event or restart");
                }
            }
        })
    };
    let scheduler_wakeup = store.scheduler_wakeup();
    let statistics_worker = {
        let store = store.clone();
        let stopping = stopping.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                if stopping.load(std::sync::atomic::Ordering::Relaxed) { break; }
                let store = store.clone();
                match tokio::task::spawn_blocking(move || {
                    (store.refresh_statistics_step(),store.publish_statistics_updates())
                }).await {
                    Ok((projection,publication)) => {
                        if let Err(error)=projection {eprintln!("Statistics projection failed: {error:?}; retrying next background tick");}
                        if let Err(error)=publication {eprintln!("Statistics event publication failed: {error:?}; retrying next background tick");}
                    },
                    Err(error) => eprintln!("Statistics worker failed: {error}"),
                }
            }
        })
    };
    let supervisor_stopping = stopping.clone();
    let supervisor = tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(5));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let periodic = tokio::select! {
                _ = interval.tick() => true,
                _ = scheduler_wakeup.notified() => false,
            };
            if supervisor_stopping.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let store = supervisor_store.clone();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            let result = tokio::task::spawn_blocking(move || {
                use factoryd::orchestration::{run, Stage};
                run(|stage| match stage {
                    Stage::Releases => store.expire_releases(),
                    Stage::Integrations => store.integration_tick(),
                    Stage::MainDelivery => store.main_delivery_tick(),
                    Stage::Merger => store.merger_tick(),
                    Stage::Supervisor if periodic => store.supervisor_tick(now),
                    Stage::Supervisor => Ok(()),
                    Stage::Scheduler => store.scheduler_tick(),
                })
            }).await;
            match result {
                Ok(failures) => for failure in failures {
                    eprintln!("Orchestration {failure}; durable state retained, other stages continue, automatic retry follows");
                },
                Err(error) => eprintln!("Orchestration worker failed: {error}; automatic retry follows"),
            }
        }
    });
    let stopping_on_signal = stopping.clone();
    let router = factoryd::router_with_model_gateway(&token, store, stopping.clone(), Some(gateway))
        .layer(axum::Extension(mcp_gateway));
    let router = match trusted_client_proxy {
        Some(proxy) => router.layer(axum::Extension(proxy)),
        None => router,
    };
    let serving = axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown.await;
        stopping_on_signal.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let result = tokio::select! {
        result = std::future::IntoFuture::into_future(serving) => result,
        _ = &mut gui_shutdown => {
            stopping.store(true, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        },
        _ = opencode.supervise() => unreachable!("OpenCode supervisor never returns"),
        result = &mut merger => {
            eprintln!("Factory Merger execution stopped: {result:?}");
            Err(std::io::Error::other("Factory Merger execution stopped"))
        },
        result = &mut engineer => {
            eprintln!("Factory Engineer execution stopped: {result:?}");
            Err(std::io::Error::other("Factory Engineer execution stopped"))
        },
    };
    stopping.store(true, std::sync::atomic::Ordering::Relaxed);
    opencode.shutdown().await;
    // Let an in-flight blocking store operation finish before dropping its pool.
    // Aborting only the async wrapper would leave a database-owning worker alive.
    let _ = supervisor.await;
    if !merger.is_finished() {let _ = merger.await;}
    if !engineer.is_finished() {let _ = engineer.await;}
    let _ = purge_worker.await;
    let _ = token_worker.await;
    let _ = observation_worker.await;
    let _ = statistics_worker.await;
    if let Some(push) = push {
        push.abort();
        let _ = push.await;
    }
    Ok(result?)
}
