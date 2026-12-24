use crossbeam_channel::Sender;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreEvent {
    KeyPressed(String),
    KeyReleased(String),
    ComboCaptured(Vec<String>),
    CaptureCancelled,
    ShortcutRun,
    ShortcutStop,
    RunStarted,
    RunStopped,
    EntryFinished(String),
    RunFinished,
    ConfigError(String),
    KeychainError(String),
    Warning(String),
}
pub type Repaint = Arc<dyn Fn() + Send + Sync>;
/// Use an unbounded channel so a UI thread joining a worker never blocks delivery.
#[derive(Clone)]
pub(crate) struct Events(pub Sender<CoreEvent>, pub Option<Repaint>);
impl Events {
    pub fn emit(&self, e: CoreEvent) {
        if self.0.send(e).is_ok() {
            if let Some(f) = &self.1 {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f()));
            }
        }
    }
}
