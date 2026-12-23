// standard crates
use std::future::Future;
use std::sync::Arc;

// internal crates
use crate::mocks::error::SleepController;

// external crates
use futures::future::BoxFuture;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub struct WorkerHarness {
    pub sleep: Arc<SleepController>,
    pub handle: JoinHandle<()>,
    shutdown_tx: oneshot::Sender<()>,
}

impl WorkerHarness {
    pub fn spawn<F, Fut>(worker: F) -> Self
    where
        F: FnOnce(Arc<SleepController>, BoxFuture<'static, ()>) -> Fut,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let sleep = Arc::new(SleepController::new());
        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let shutdown_signal = Box::pin(async move {
            let _ = shutdown_rx.await;
        });
        let handle = tokio::spawn(worker(sleep.clone(), shutdown_signal));
        Self {
            sleep,
            handle,
            shutdown_tx,
        }
    }

    pub async fn shutdown(self) {
        self.shutdown_tx.send(()).unwrap();
        self.handle.await.unwrap();
    }
}
