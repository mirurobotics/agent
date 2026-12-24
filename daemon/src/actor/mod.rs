// standard crates
use std::sync::Arc;

// external crates
use tokio::task::JoinHandle;

#[derive(Debug)]
pub struct SpawnedActor<HandleT> {
    pub handle: HandleT,
    pub worker_task: JoinHandle<()>,
}

impl<HandleT> SpawnedActor<HandleT> {
    pub fn into_shared(self) -> SpawnedActor<Arc<HandleT>> {
        SpawnedActor {
            handle: Arc::new(self.handle),
            worker_task: self.worker_task,
        }
    }
}
