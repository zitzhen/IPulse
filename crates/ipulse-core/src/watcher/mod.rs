#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

use std::time::Duration;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::debug;

use crate::error::Result;

#[derive(Debug, Clone)]
pub struct NetworkChangeEvent {
    pub reason: String,
}

/// Handle controlling the lifetime of the background OS network watcher.
pub struct NetworkWatcherHandle {
    tasks: Vec<JoinHandle<()>>,
    _guard: Option<Box<dyn Send>>,
}

impl Drop for NetworkWatcherHandle {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Spawn a cross-platform OS network interface change watcher with debounce coalescing.
pub fn spawn_network_watcher(
    debounce: Duration,
) -> Result<(NetworkWatcherHandle, mpsc::Receiver<NetworkChangeEvent>)> {
    let (raw_tx, raw_rx) = mpsc::unbounded_channel::<String>();
    let (out_tx, out_rx) = mpsc::channel::<NetworkChangeEvent>(16);

    let (platform_task, guard) = start_platform_watcher(raw_tx)?;
    let debounce_task = tokio::spawn(run_debouncer(raw_rx, out_tx, debounce));

    let mut tasks = vec![debounce_task];
    if let Some(t) = platform_task {
        tasks.push(t);
    }

    Ok((
        NetworkWatcherHandle {
            tasks,
            _guard: guard,
        },
        out_rx,
    ))
}

type PlatformWatcher = (Option<JoinHandle<()>>, Option<Box<dyn Send>>);

fn start_platform_watcher(tx: mpsc::UnboundedSender<String>) -> Result<PlatformWatcher> {
    #[cfg(target_os = "linux")]
    {
        let task = linux::spawn(tx)?;
        Ok((Some(task), None))
    }
    #[cfg(target_os = "windows")]
    {
        let guard = windows::register(tx)?;
        Ok((None, Some(Box::new(guard))))
    }
    #[cfg(target_os = "macos")]
    {
        let task = macos::spawn(tx)?;
        Ok((Some(task), None))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = tx;
        Ok((None, None))
    }
}

/// Coalesce rapid bursts of raw interface events into a single debounced notification.
async fn run_debouncer(
    mut raw_rx: mpsc::UnboundedReceiver<String>,
    out_tx: mpsc::Sender<NetworkChangeEvent>,
    debounce: Duration,
) {
    let mut pending_reason: Option<String> = None;
    let sleep = tokio::time::sleep(Duration::from_secs(3600));
    tokio::pin!(sleep);
    let mut armed = false;

    loop {
        tokio::select! {
            maybe_reason = raw_rx.recv() => {
                match maybe_reason {
                    Some(reason) => {
                        debug!(%reason, "raw network change event received; arming debounce timer");
                        pending_reason = Some(reason);
                        sleep.as_mut().reset(tokio::time::Instant::now() + debounce);
                        armed = true;
                    }
                    None => break,
                }
            }
            () = &mut sleep, if armed => {
                armed = false;
                if let Some(reason) = pending_reason.take()
                    && out_tx.send(NetworkChangeEvent { reason }).await.is_err()
                {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn debounce_coalesces_burst_events() {
        let (raw_tx, raw_rx) = mpsc::unbounded_channel();
        let (out_tx, mut out_rx) = mpsc::channel(8);

        let handle = tokio::spawn(run_debouncer(raw_rx, out_tx, Duration::from_millis(60)));

        raw_tx.send("evt-1".into()).unwrap();
        tokio::time::sleep(Duration::from_millis(15)).await;
        raw_tx.send("evt-2".into()).unwrap();
        tokio::time::sleep(Duration::from_millis(15)).await;
        raw_tx.send("evt-3".into()).unwrap();

        let evt = tokio::time::timeout(Duration::from_millis(250), out_rx.recv())
            .await
            .expect("should emit debounced event")
            .expect("channel open");
        assert_eq!(evt.reason, "evt-3");

        // Ensure no duplicate extra event was emitted
        let extra = tokio::time::timeout(Duration::from_millis(80), out_rx.recv()).await;
        assert!(extra.is_err());

        handle.abort();
    }
}
