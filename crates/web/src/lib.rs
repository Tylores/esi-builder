pub mod routes;
pub mod views;

use std::net::SocketAddr;
use std::path::Path;

use esi_core::open_db;
pub use routes::{AppState, build_router};

/// Launch the Axum HTTP server backed by the SQLite database at `db_path`.
pub async fn serve<P: AsRef<Path>>(
    db_path: P,
    addr: SocketAddr,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let conn = open_db(db_path)?;
    let app = build_router(AppState::new(conn));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("ESI Ontology Workstation listening on http://{addr}");
    axum::serve(listener, app).await?;
    Ok(())
}
