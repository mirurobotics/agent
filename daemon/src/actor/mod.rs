// external crates
use tokio::task::JoinHandle;

#[derive(Debug)]
pub struct SpawnedActor<HandleT> {
    pub handle: HandleT,
    pub worker_task: JoinHandle<()>,
}
