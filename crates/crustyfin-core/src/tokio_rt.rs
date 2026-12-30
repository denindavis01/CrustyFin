use std::future::Future;
use std::sync::OnceLock;
use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;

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

/// Stops the work when whoever waits for it is gone, as when its screen is closed.
pub struct AbortOnDrop<T>(pub JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Run `future` on the shared Tokio runtime and await its output from any executor.
///
/// Returns `Err` if the task panicked (the panic itself is reported by the panic hook).
pub async fn try_run_tokio<F, T>(future: F) -> anyhow::Result<T>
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
    rx.await
        .map_err(|_| anyhow::anyhow!("background task panicked or was cancelled"))
}

/// Like [`try_run_tokio`], for callers that have no error path.
///
/// A panic in a backend task must not take the UI down with it: instead of re-panicking on the UI
/// thread (which aborts the whole app on Windows), the awaiting task is parked forever and dropped
/// with its owner. The operation simply never completes; the panic is logged and written to
/// `crash.log` by the panic hook installed in `main`.
pub async fn run_tokio<F, T>(future: F) -> T
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    match try_run_tokio(future).await {
        Ok(out) => out,
        Err(err) => {
            log::error!("{err}; abandoning the dependent UI task");
            std::future::pending::<T>().await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panicking_task_surfaces_as_error_instead_of_panicking_the_caller() {
        let res = futures::executor::block_on(try_run_tokio(async {
            if std::hint::black_box(true) {
                panic!("boom from a backend task");
            }
            1u8
        }));
        assert!(res.is_err());
        let ok = futures::executor::block_on(try_run_tokio(async { 7u8 }));
        assert_eq!(ok.unwrap(), 7);
    }
}
