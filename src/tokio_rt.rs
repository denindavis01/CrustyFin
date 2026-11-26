use std::future::Future;
use std::sync::OnceLock;
use tokio::runtime::{Builder, Runtime};

static TOKIO_RT: OnceLock<Runtime> = OnceLock::new();

pub fn runtime() -> &'static Runtime {
    TOKIO_RT.get_or_init(|| {
        Builder::new_multi_thread()
            .enable_all()
            .thread_name("crustyfin-tokio")
            .build()
            .expect("Failed to initialize Tokio runtime")
    })
}

pub async fn run_tokio<F, T>(future: F) -> T
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let handle = runtime().handle().clone();
    let (tx, rx) = futures::channel::oneshot::channel();
    handle.spawn(async move {
        let out = future.await;
        let _ = tx.send(out);
    });
    rx.await.expect("Tokio worker task panicked or dropped")
}
