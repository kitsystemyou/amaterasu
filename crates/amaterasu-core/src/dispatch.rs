use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

type WakeupFn = Arc<dyn Fn() + Send + Sync>;

struct DispatcherInner<M> {
    queue: VecDeque<M>,
    wakeup: Option<WakeupFn>,
}

/// Thread-safe channel for posting messages from worker threads to the UI thread.
///
/// When a wakeup hook is installed (for example `PostMessageW` on Windows),
/// sending a message immediately wakes the UI message loop.
pub struct Dispatcher<M: Send + 'static> {
    inner: Arc<Mutex<DispatcherInner<M>>>,
}

impl<M: Send + 'static> Clone for Dispatcher<M> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<M: Send + 'static> Default for Dispatcher<M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<M: Send + 'static> Dispatcher<M> {
    /// Creates a new empty dispatcher.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(DispatcherInner {
                queue: VecDeque::new(),
                wakeup: None,
            })),
        }
    }

    /// Registers or replaces the wakeup callback triggered on [`Dispatcher::send`].
    pub fn set_wakeup_hook(&self, wakeup: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.wakeup = Some(Arc::new(wakeup));
        }
    }

    /// Enqueues a message for processing on the UI thread and invokes the wakeup hook if set.
    pub fn send(&self, message: M) {
        let wakeup = {
            let mut guard = self
                .inner
                .lock()
                .expect("dispatcher mutex should not be poisoned");
            guard.queue.push_back(message);
            guard.wakeup.clone()
        };
        if let Some(hook) = wakeup {
            hook();
        }
    }

    /// Drains all currently queued messages in FIFO order.
    pub fn drain(&self) -> Vec<M> {
        let mut guard = self
            .inner
            .lock()
            .expect("dispatcher mutex should not be poisoned");
        guard.queue.drain(..).collect()
    }

    /// Returns the number of pending messages in the queue.
    pub fn len(&self) -> usize {
        self.inner
            .lock()
            .expect("dispatcher mutex should not be poisoned")
            .queue
            .len()
    }

    /// Returns `true` when there are no queued messages.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    #[test]
    fn dispatcher_delivers_from_worker_threads() {
        let dispatcher = Dispatcher::new();
        let wakeups = Arc::new(AtomicUsize::new(0));
        let wakeups_clone = Arc::clone(&wakeups);
        dispatcher.set_wakeup_hook(move || {
            wakeups_clone.fetch_add(1, Ordering::SeqCst);
        });

        let mut handles = Vec::new();
        for worker in 0..4 {
            let tx = dispatcher.clone();
            handles.push(thread::spawn(move || {
                for step in 0..5 {
                    tx.send(worker * 10 + step);
                }
            }));
        }

        for h in handles {
            h.join().expect("worker thread should succeed");
        }

        assert_eq!(wakeups.load(Ordering::SeqCst), 20);
        let items = dispatcher.drain();
        assert_eq!(items.len(), 20);
        assert!(dispatcher.is_empty());
    }
}
