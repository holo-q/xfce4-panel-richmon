//! Socket and FIFO streaming sources
//!
//! Provides readers for Unix sockets and named pipes (FIFOs).
//! Output is streamed line-by-line to the main thread via glib channel.
//!
//! Uses std::thread with blocking I/O, matching the file_watcher pattern.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// Event emitted when data arrives on a stream
#[derive(Debug, Clone)]
pub struct StreamEvent {
    /// Path to the socket/FIFO that received data
    pub path: PathBuf,
    /// Line of data received (without trailing newline)
    pub data: String,
    /// Item ID associated with this stream
    pub item_id: String,
}

/// Manages multiple socket/FIFO stream subscriptions
///
/// Each subscription runs in its own thread, reading lines and
/// forwarding them via glib channel. Subscriptions are cancelled
/// on drop via atomic flag.
pub struct StreamManager {
    /// glib channel for sending events to GTK main loop
    tx: glib::Sender<StreamEvent>,
    /// Stop flags keyed by path - set to true to stop the thread
    stop_flags: Arc<Mutex<HashMap<PathBuf, Arc<AtomicBool>>>>,
}

impl StreamManager {
    /// Create a new stream manager
    ///
    /// # Arguments
    /// * `tx` - glib channel to send StreamEvents to GTK main loop
    #[tracing::instrument(skip_all)]
    pub fn new(tx: glib::Sender<StreamEvent>) -> Self {
        Self {
            tx,
            stop_flags: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Subscribe to a Unix socket
    ///
    /// Connects to the socket and reads lines continuously.
    /// Each line triggers a StreamEvent sent via glib channel.
    ///
    /// # Arguments
    /// * `path` - Path to the Unix socket
    /// * `item_id` - ID of the config item (for routing)
    #[tracing::instrument(skip(self))]
    pub fn subscribe_socket(&self, path: &Path, item_id: String) -> anyhow::Result<()> {
        let path_buf = path.to_path_buf();
        let stop_flag = Arc::new(AtomicBool::new(false));

        // Store the stop flag
        {
            let mut flags = self.stop_flags.lock().unwrap();
            flags.insert(path_buf.clone(), stop_flag.clone());
        }

        let tx = self.tx.clone();
        let stop_flags = self.stop_flags.clone();

        thread::spawn(move || {
            Self::socket_reader_loop(&path_buf, &item_id, &tx, &stop_flag);

            // Clean up on exit
            let mut flags = stop_flags.lock().unwrap();
            flags.remove(&path_buf);
        });

        Ok(())
    }

    /// Subscribe to a FIFO (named pipe)
    ///
    /// Opens the FIFO and reads lines continuously.
    /// Each line triggers a StreamEvent sent via glib channel.
    /// The FIFO is reopened if the writer closes.
    ///
    /// # Arguments
    /// * `path` - Path to the FIFO
    /// * `item_id` - ID of the config item (for routing)
    #[tracing::instrument(skip(self))]
    pub fn subscribe_fifo(&self, path: &Path, item_id: String) -> anyhow::Result<()> {
        let path_buf = path.to_path_buf();
        let stop_flag = Arc::new(AtomicBool::new(false));

        // Store the stop flag
        {
            let mut flags = self.stop_flags.lock().unwrap();
            flags.insert(path_buf.clone(), stop_flag.clone());
        }

        let tx = self.tx.clone();
        let stop_flags = self.stop_flags.clone();

        thread::spawn(move || {
            Self::fifo_reader_loop(&path_buf, &item_id, &tx, &stop_flag);

            // Clean up on exit
            let mut flags = stop_flags.lock().unwrap();
            flags.remove(&path_buf);
        });

        Ok(())
    }

    /// Cancel a stream subscription by path
    #[tracing::instrument(skip(self))]
    pub fn unsubscribe(&self, path: &Path) {
        let flags = self.stop_flags.lock().unwrap();
        if let Some(flag) = flags.get(path) {
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// Cancel all stream subscriptions
    #[tracing::instrument(skip_all)]
    pub fn unsubscribe_all(&self) {
        let flags = self.stop_flags.lock().unwrap();
        for flag in flags.values() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// Socket reader loop - connects and reads lines until stopped
    #[tracing::instrument(skip_all, fields(path = %path.display(), item_id))]
    fn socket_reader_loop(
        path: &PathBuf,
        item_id: &str,
        tx: &glib::Sender<StreamEvent>,
        stop_flag: &AtomicBool,
    ) {
        loop {
            if stop_flag.load(Ordering::SeqCst) {
                return;
            }

            // Try to connect
            let stream = match UnixStream::connect(path) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("richmon: failed to connect to socket {:?}: {}", path, e);
                    // Wait before retry, checking stop flag periodically
                    for _ in 0..50 {
                        if stop_flag.load(Ordering::SeqCst) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                    continue;
                }
            };

            // Set a read timeout so we can check stop_flag periodically
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));

            let reader = BufReader::new(stream);

            for line_result in reader.lines() {
                if stop_flag.load(Ordering::SeqCst) {
                    return;
                }

                match line_result {
                    Ok(line) => {
                        let event = StreamEvent {
                            path: path.clone(),
                            data: line,
                            item_id: item_id.to_string(),
                        };
                        if tx.send(event).is_err() {
                            return; // Channel closed
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        // Timeout - just continue to check stop_flag
                        continue;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                        // Timeout - just continue to check stop_flag
                        continue;
                    }
                    Err(_) => {
                        // Connection closed or error - break to reconnect
                        break;
                    }
                }
            }

            // Brief pause before reconnecting
            if stop_flag.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// FIFO reader loop - opens and reads lines, reopening on EOF
    ///
    /// FIFOs block on open until a writer connects, then return EOF when
    /// all writers close. We reopen to wait for the next writer.
    #[tracing::instrument(skip_all, fields(path = %path.display(), item_id))]
    fn fifo_reader_loop(
        path: &PathBuf,
        item_id: &str,
        tx: &glib::Sender<StreamEvent>,
        stop_flag: &AtomicBool,
    ) {
        loop {
            if stop_flag.load(Ordering::SeqCst) {
                return;
            }

            // Open FIFO - this will block until a writer connects
            // We can't easily make this non-blocking, so we just accept that
            // stopping may be delayed until a writer connects.
            let file = match std::fs::File::open(path) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("richmon: failed to open FIFO {:?}: {}", path, e);
                    // Wait before retry
                    for _ in 0..50 {
                        if stop_flag.load(Ordering::SeqCst) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                    continue;
                }
            };

            let reader = BufReader::new(file);

            for line_result in reader.lines() {
                if stop_flag.load(Ordering::SeqCst) {
                    return;
                }

                match line_result {
                    Ok(line) => {
                        let event = StreamEvent {
                            path: path.clone(),
                            data: line,
                            item_id: item_id.to_string(),
                        };
                        if tx.send(event).is_err() {
                            return; // Channel closed
                        }
                    }
                    Err(_) => {
                        // Error reading - break to reopen
                        break;
                    }
                }
            }

            // EOF - writer closed, loop to reopen and wait for next writer
        }
    }
}

impl Drop for StreamManager {
    #[tracing::instrument(skip_all)]
    fn drop(&mut self) {
        self.unsubscribe_all();
    }
}
