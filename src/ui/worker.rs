use codex_sessions_view::scan::{self, Report};
use cpui::Waker;
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

enum Update {
    Progress(usize, usize),
    Done(io::Result<Report>),
}

pub struct Job {
    pub path: PathBuf,
    pub done: usize,
    pub count: usize,
    cancel: Arc<AtomicBool>,
    events: Receiver<Update>,
}

impl Job {
    pub fn start(path: PathBuf, wake: Waker) -> Self {
        let (sender, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_flag = cancel.clone();
        let source = path.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now();
            let result = scan::scan(
                &source,
                || worker_flag.load(Ordering::Relaxed),
                |n, total| {
                    if n == 0 || last.elapsed() >= Duration::from_millis(75) {
                        let _ = sender.send(Update::Progress(n, total));
                        wake.wake();
                        last = Instant::now();
                    }
                },
            );
            let _ = sender.send(Update::Done(result));
            wake.wake();
        });
        Self {
            path,
            events,
            cancel,
            done: 0,
            count: 0,
        }
    }
    pub fn poll(&mut self) -> Option<io::Result<Report>> {
        loop {
            match self.events.try_recv() {
                Ok(Update::Progress(n, total)) => {
                    self.done = n;
                    self.count = total;
                }
                Ok(Update::Done(result)) => return Some(result),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    return Some(Err(io::Error::other("扫描线程意外结束")));
                }
            }
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
