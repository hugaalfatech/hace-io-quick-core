use infra_core_quick::{FnListener, FnStream};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let listener = FnListener::bind("mock://0.0.0.0".to_string()).await;

    // Simulate client
    let mut client = listener.inject_stream().await?;

    // Server side
    let mut server = listener.accept().await?;

    // Client send
    client.write(b"hello".to_vec()).await?;

    // Server recv
    let msg = server.read().await?;
    assert_eq!(msg, b"hello");

    println!("Message received: {:?}", msg);
    Ok(())
}