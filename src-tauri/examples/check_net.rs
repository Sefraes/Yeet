use iroh::{Endpoint, endpoint::presets};
use tokio::time::{Duration, timeout};
#[tokio::main]
async fn main() {
    let a = Endpoint::builder(presets::N0)
        .clear_ip_transports()
        .alpns(vec![b"test".to_vec()])
        .bind()
        .await
        .unwrap();
    let b = Endpoint::builder(presets::N0)
        .clear_ip_transports()
        .bind()
        .await
        .unwrap();
    let _ = timeout(Duration::from_secs(12), a.online()).await;
    let addr = a.addr();
    println!(
        "relay {:?}, addresses {}",
        addr.relay_urls().collect::<Vec<_>>(),
        addr.ip_addrs().count()
    );
    tokio::spawn(async move {
        while let Some(i) = a.accept().await {
            if let Ok(c) = i.await {
                c.closed().await;
            }
        }
    });
    for target in [
        iroh::EndpointAddr::new(addr.id),
        iroh::EndpointAddr::from_parts(
            addr.id,
            addr.relay_urls().cloned().map(iroh::TransportAddr::Relay),
        ),
    ] {
        println!(
            "{:?}",
            timeout(Duration::from_secs(12), b.connect(target, b"test"))
                .await
                .map(|x| x.map(|_| ()).map_err(|e| e.to_string()))
        );
    }
}
