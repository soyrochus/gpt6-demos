use std::{env, net::SocketAddr};
use tincanclub_rendezvous::{Limits, serve};
use tokio::net::TcpListener;

fn limit(name: &str, default: usize) -> anyhow::Result<usize> {
    Ok(match env::var(name) {
        Ok(value) => value.parse()?,
        Err(_) => default,
    })
}
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let address: SocketAddr = env::var("TCC_LISTEN")
        .unwrap_or_else(|_| "127.0.0.1:8787".into())
        .parse()?;
    let defaults = Limits::default();
    let limits = Limits {
        sockets: limit("TCC_SOCKETS", defaults.sockets)?,
        per_ip: limit("TCC_PER_IP", defaults.per_ip)?,
        message_bytes: limit("TCC_MESSAGE_BYTES", defaults.message_bytes)?,
        signals_per_minute: limit("TCC_SIGNALS_PER_MINUTE", defaults.signals_per_minute)?,
    };
    serve(TcpListener::bind(address).await?, limits).await
}
