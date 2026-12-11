mod collisions;
mod db;
mod demo_seed;
mod github;
mod models;
mod providers;
mod routes;
mod rule_packs;
mod scanner;
mod validation_runner;
mod worktree;

use anyhow::Result;
use axum::Router;
use clap::{Parser, Subcommand};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast;
use tower_http::cors::{Any, CorsLayer};
#[cfg(not(feature = "embed-ui"))]
use tower_http::services::{ServeDir, ServeFile};
use tracing_subscriber::EnvFilter;

#[cfg(feature = "embed-ui")]
mod embedded_ui {
    use axum::{
        body::Body,
        http::{StatusCode, Uri, header},
        response::Response,
    };
    use rust_embed::Embed;

    #[derive(Embed)]
    #[folder = "../frontend/dist"]
    struct Assets;

    pub async fn serve_embedded(uri: Uri) -> Response {
        let path = uri.path().trim_start_matches('/');
        let target = if path.is_empty() { "index.html" } else { path };

        let asset = Assets::get(target).or_else(|| Assets::get("index.html"));
        match asset {
            Some(content) => {
                let mime = mime_guess::from_path(if Assets::get(target).is_some() {
                    target
                } else {
                    "index.html"
                })
                .first_or_octet_stream();
                Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, mime.as_ref())
                    .body(Body::from(content.data.into_owned()))
                    .unwrap()
            }
            None => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Body::from("UI bundle not found"))
                .unwrap(),
        }
    }
}

#[derive(Parser)]
#[command(
    name = "aprocolypse",
    version,
    about = "Local-first PR triage dashboard for scientific open-source maintainers"
)]
struct Cli {
    /// Path to the local SQLite database file
    #[arg(long, default_value = "aprocolypse.db", global = true)]
    db: String,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the interactive local web dashboard server
    Serve {
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 8787)]
        port: u16,
        /// Optional path to built frontend/dist directory
        #[arg(long)]
        static_dir: Option<PathBuf>,
    },
    /// Sync open PRs from a GitHub repository (owner/name)
    Sync {
        /// Repository in owner/name format
        repo: String,
        #[arg(long, default_value_t = 30)]
        max_prs: usize,
        /// Optional path to a local git clone for read-only worktree triage & local validation hooks
        #[arg(long)]
        local_path: Option<String>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("aprocolypse=info,tower_http=info")),
        )
        .init();

    let cli = Cli::parse();
    let pool = db::init_db(&cli.db).await?;
    demo_seed::seed_defaults_if_empty(&pool).await?;

    match cli.command.unwrap_or(Commands::Serve {
        host: "127.0.0.1".into(),
        port: 8787,
        static_dir: None,
    }) {
        Commands::Sync {
            repo,
            max_prs,
            local_path,
        } => {
            let (owner, name) = repo
                .split_once('/')
                .ok_or_else(|| anyhow::anyhow!("Repo must be in owner/name format"))?;
            let (synced_repo, count) =
                github::sync_github_repository(&pool, owner, name, max_prs, local_path).await?;
            println!(
                "Synced {} open PR(s) for {} (id={})",
                count, synced_repo.full_name, synced_repo.id
            );
        }
        Commands::Serve {
            host,
            port,
            static_dir: _static_dir,
        } => {
            let (progress_tx, _) = broadcast::channel(128);
            let state = Arc::new(routes::AppState { pool, progress_tx });

            let cors = CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any);

            let mut app: Router = routes::api_router(state).layer(cors);

            #[cfg(feature = "embed-ui")]
            {
                app = app.fallback(embedded_ui::serve_embedded);
            }

            #[cfg(not(feature = "embed-ui"))]
            {
                let candidate = _static_dir.unwrap_or_else(|| PathBuf::from("../frontend/dist"));
                if candidate.join("index.html").exists() {
                    tracing::info!("Serving static UI from {}", candidate.display());
                    let index_file = candidate.join("index.html");
                    let serve_dir = ServeDir::new(&candidate).fallback(ServeFile::new(index_file));
                    app = app.fallback_service(serve_dir);
                } else {
                    tracing::info!(
                        "API-only dev mode (no built UI at {}). Run `npm run dev` in frontend/ or build with `--features embed-ui`.",
                        candidate.display()
                    );
                }
            }

            let addr: SocketAddr = format!("{host}:{port}").parse()?;
            tracing::info!("aPRocolypse listening on http://{addr}");
            let listener = tokio::net::TcpListener::bind(addr).await?;
            axum::serve(listener, app).await?;
        }
    }

    Ok(())
}
