use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, OnceLock,
    },
    thread,
    time::Duration,
};

#[cfg(debug_assertions)]
macro_rules! dl_log {
    ($($arg:tt)*) => { eprintln!("[obsidian-dev][audio] {}", format_args!($($arg)*)); };
}
#[cfg(not(debug_assertions))]
macro_rules! dl_log {
    ($($arg:tt)*) => {{
        if false {
            let _ = format_args!($($arg)*);
        }
    }};
}

pub const DOWNLOAD_CHUNK_WINDOWS: &[u64] = &[
    2 * 1024 * 1024,
    1024 * 1024,
    512 * 1024,
    256 * 1024,
    128 * 1024,
    64 * 1024,
    16 * 1024,
    4 * 1024,
    1024,
];

/// Fast first-chunk burst size (512 KiB) so cold-start playback gets headers + initial
/// audio frames on the very first HTTP range response before ramping up to 2 MiB chunks.
pub const INITIAL_CHUNK_BYTES: u64 = 512 * 1024;

/// Minimum buffered bytes before progressive playback starts decoding.
/// 384 KiB holds MP4 moov / FLAC STREAMINFO + ~4s of 16-bit FLAC (~24s of 128 kbps AAC),
/// cutting cold-start buffering latency dramatically compared to multi-megabyte thresholds.
pub const PROGRESSIVE_INITIAL_BYTES: u64 = 384 * 1024;

const RETRY_BACKOFF_MS: u64 = 150;
const CHUNK_RETRY_ATTEMPTS: usize = 3;
const COPY_BUF_BYTES: usize = 64 * 1024;

/// Deletes a temporary file only once the last reader/writer drops its handle.
pub struct TempFileCleanup(PathBuf);

impl TempFileCleanup {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }
}

impl Drop for TempFileCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[derive(Default)]
struct ProgressiveInner {
    written: u64,
    total_len: Option<u64>,
    done: bool,
    error: Option<String>,
}

/// Shared state synchronizing a progressive background download with a Symphonia reader.
pub struct ProgressiveState {
    inner: Mutex<ProgressiveInner>,
    condvar: Condvar,
    cancelled: AtomicBool,
    cleanup: Arc<TempFileCleanup>,
}

impl ProgressiveState {
    pub fn new(path: PathBuf) -> Self {
        Self {
            inner: Mutex::new(ProgressiveInner::default()),
            condvar: Condvar::new(),
            cancelled: AtomicBool::new(false),
            cleanup: Arc::new(TempFileCleanup::new(path)),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.condvar.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn cancel_flag(&self) -> &AtomicBool {
        &self.cancelled
    }

    pub fn cleanup(&self) -> Arc<TempFileCleanup> {
        Arc::clone(&self.cleanup)
    }

    pub fn update_progress(&self, written: u64, total_len: Option<u64>) {
        if let Ok(mut guard) = self.inner.lock() {
            if written > guard.written {
                guard.written = written;
            }
            if guard.total_len.is_none() && total_len.is_some() {
                guard.total_len = total_len;
            }
            self.condvar.notify_all();
        }
    }

    pub fn finish(&self, result: Result<u64, String>) {
        if let Ok(mut guard) = self.inner.lock() {
            match result {
                Ok(bytes) => {
                    guard.written = bytes.max(guard.written);
                    if guard.total_len.is_none() {
                        guard.total_len = Some(guard.written);
                    }
                }
                Err(error) => {
                    guard.error = Some(error);
                }
            }
            guard.done = true;
            self.condvar.notify_all();
        }
    }

    pub fn byte_len(&self) -> Option<u64> {
        self.inner.lock().ok().and_then(|g| g.total_len)
    }

    pub fn is_done(&self) -> bool {
        self.inner.lock().map(|g| g.done).unwrap_or(false)
    }

    /// Blocks until at least 1 byte past `position` is available, or EOF/error/cancel occurs.
    pub fn wait_for_read(&self, position: u64) -> Result<u64, String> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| "Progressive stream state unavailable".to_owned())?;
        loop {
            if position < guard.written {
                return Ok(guard.written);
            }
            if let Some(error) = &guard.error {
                return Err(error.clone());
            }
            if guard.done {
                return Ok(guard.written);
            }
            if self.cancelled.load(Ordering::Relaxed) {
                return Err("Stream cancelled".to_owned());
            }
            guard = self
                .condvar
                .wait(guard)
                .map_err(|_| "Progressive stream wait failed".to_owned())?;
        }
    }
}

/// Shared pooled blocking HTTP client used by audio prefetch and offline downloads.
pub fn shared_blocking_client() -> reqwest::blocking::Client {
    static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(120))
                .connect_timeout(Duration::from_secs(10))
                .pool_max_idle_per_host(8)
                .pool_idle_timeout(Duration::from_secs(120))
                .build()
                .expect("valid shared blocking HTTP client")
        })
        .clone()
}

pub fn parse_query_clen(url: &str) -> Option<u64> {
    url::Url::parse(url)
        .ok()?
        .query_pairs()
        .find(|(key, _)| key == "clen")
        .and_then(|(_, value)| value.parse::<u64>().ok())
}

pub fn parse_query_client(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|parsed| {
            parsed
                .query_pairs()
                .find(|(key, _)| key.eq_ignore_ascii_case("c"))
                .map(|(_, value)| value.to_ascii_uppercase())
        })
        .unwrap_or_else(|| "unknown".into())
}

pub fn parse_content_range(header: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = header.trim().strip_prefix("bytes ")?;
    let (range_part, total_part) = rest.split_once('/')?;
    let (start_str, end_str) = range_part.split_once('-')?;
    let start = start_str.parse::<u64>().ok()?;
    let end = end_str.parse::<u64>().ok()?;
    let total = if total_part == "*" {
        None
    } else {
        Some(total_part.parse::<u64>().ok()?)
    };
    Some((start, end, total))
}

fn map_prefetch_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "Remote download timed out".to_owned()
    } else if error.is_connect() {
        "Could not connect to the remote media server".to_owned()
    } else {
        "Remote download request failed".to_owned()
    }
}

fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

fn is_rejected_content_type(response: &reqwest::blocking::Response) -> Option<String> {
    let ct = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_ascii_lowercase())?;
    if ct.contains("text/html") || ct.contains("application/json") || ct.contains("text/plain") {
        Some(ct)
    } else {
        None
    }
}

fn copy_with_progress(
    response: &mut reqwest::blocking::Response,
    file: &mut File,
    base_offset: u64,
    total_len: Option<u64>,
    cancel: Option<&AtomicBool>,
    on_progress: &mut impl FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    let mut buf = [0u8; COPY_BUF_BYTES];
    let mut written = 0u64;
    let mut checked_head = base_offset > 0;
    loop {
        if is_cancelled(cancel) {
            return Err("Download cancelled".to_owned());
        }
        let read = response
            .read(&mut buf)
            .map_err(|error| format!("Unable to buffer remote track: {error}"))?;
        if read == 0 {
            break;
        }
        if !checked_head {
            checked_head = true;
            if let Some(first) = buf[..read]
                .iter()
                .position(|b| !b.is_ascii_whitespace())
                .map(|i| buf[i])
            {
                if first == b'<' || first == b'{' {
                    return Err(
                        "Remote download returned non-audio payload (HTML/JSON)".to_owned(),
                    );
                }
            }
        }
        file.write_all(&buf[..read])
            .map_err(|error| format!("Unable to write remote cache file: {error}"))?;
        written = written.saturating_add(read as u64);
        on_progress(base_offset.saturating_add(written), total_len);
    }
    Ok(written)
}

/// Downloads a remote media URL to `path` using bounded HTTP `Range` chunks,
/// retrying smaller windows with 150 ms backoff on `403`, and falling back once
/// to a plain `GET` without `Range` if bounded ranges are refused.
pub fn download_remote_bounded(
    url: &str,
    headers: &HashMap<String, String>,
    path: &Path,
) -> Result<u64, String> {
    download_remote_bounded_with(url, headers, path, None, |_, _| {})
}

pub fn download_remote_bounded_with(
    url: &str,
    headers: &HashMap<String, String>,
    path: &Path,
    cancel: Option<&AtomicBool>,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    download_remote_inner(url, headers, path, cancel, true, on_progress)
}

/// Streams a remote track into `path` while updating `state` after every write
/// so playback can start immediately after the initial buffer fills.
pub fn download_remote_progressive(
    url: &str,
    headers: &HashMap<String, String>,
    path: &Path,
    state: Arc<ProgressiveState>,
    mut on_ready: impl FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    let mut notified = false;
    let state_for_progress = Arc::clone(&state);
    let result = download_remote_inner(
        url,
        headers,
        path,
        Some(state.cancel_flag()),
        false,
        |written, total| {
            state_for_progress.update_progress(written, total);
            if !notified && written >= PROGRESSIVE_INITIAL_BYTES {
                notified = true;
                on_ready(written, total);
            }
        },
    );
    let total_known = state.byte_len();
    state.finish(result.clone());
    if let Ok(bytes) = &result {
        if !notified {
            on_ready(*bytes, total_known.or(Some(*bytes)));
        }
    }
    result
}

fn download_remote_inner(
    url: &str,
    headers: &HashMap<String, String>,
    path: &Path,
    cancel: Option<&AtomicBool>,
    remove_on_error: bool,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("Unable to create download directory: {error}"))?;
    }
    let client = shared_blocking_client();
    let mut file = File::create(path)
        .map_err(|error| format!("Unable to create remote cache file: {error}"))?;

    let client_tag = parse_query_client(url);
    let mut total_len = parse_query_clen(url);
    let mut offset = 0u64;
    let mut window_idx = 0usize;

    let result: Result<u64, String> = (|| {
        let mut transient_retries = 0usize;
        loop {
            if is_cancelled(cancel) {
                return Err("Download cancelled".to_owned());
            }
            if total_len.is_some_and(|total| offset >= total) {
                break;
            }
            let mut last_forbidden = None;
            let mut fetched_chunk = false;

            while window_idx < DOWNLOAD_CHUNK_WINDOWS.len() {
                if is_cancelled(cancel) {
                    return Err("Download cancelled".to_owned());
                }
                let mut window = DOWNLOAD_CHUNK_WINDOWS[window_idx];
                if offset == 0 && window_idx == 0 {
                    window = window.min(INITIAL_CHUNK_BYTES);
                }
                let mut end = offset.saturating_add(window - 1);
                if let Some(total) = total_len {
                    end = end.min(total.saturating_sub(1));
                }
                let mut request = client
                    .get(url)
                    .header(reqwest::header::RANGE, format!("bytes={offset}-{end}"));
                for (key, value) in headers {
                    request = request.header(key, value);
                }
                let mut response = match request.send() {
                    Ok(resp) => resp,
                    Err(err) if transient_retries < CHUNK_RETRY_ATTEMPTS => {
                        transient_retries += 1;
                        let backoff = 250u64 << (transient_retries - 1);
                        dl_log!(
                            "remote chunk send error at offset={offset}; retrying in {backoff}ms ({transient_retries}/{CHUNK_RETRY_ATTEMPTS}): {err}"
                        );
                        thread::sleep(Duration::from_millis(backoff));
                        continue;
                    }
                    Err(err) => return Err(map_prefetch_error(err)),
                };
                let status = response.status();

                if status == reqwest::StatusCode::FORBIDDEN {
                    dl_log!(
                        "remote prefetch range refused: client={client_tag} bytes={offset}-{end} total={total_len:?} status={status}"
                    );
                    last_forbidden = Some(status);
                    window_idx += 1;
                    while window_idx < DOWNLOAD_CHUNK_WINDOWS.len()
                        && DOWNLOAD_CHUNK_WINDOWS[window_idx] >= window
                    {
                        window_idx += 1;
                    }
                    thread::sleep(Duration::from_millis(RETRY_BACKOFF_MS));
                    continue;
                }
                if matches!(
                    status,
                    reqwest::StatusCode::BAD_GATEWAY
                        | reqwest::StatusCode::SERVICE_UNAVAILABLE
                        | reqwest::StatusCode::GATEWAY_TIMEOUT
                ) && transient_retries < CHUNK_RETRY_ATTEMPTS
                {
                    transient_retries += 1;
                    let backoff = 400u64 << (transient_retries - 1);
                    dl_log!(
                        "remote chunk HTTP {status} at offset={offset}; retrying in {backoff}ms ({transient_retries}/{CHUNK_RETRY_ATTEMPTS})"
                    );
                    thread::sleep(Duration::from_millis(backoff));
                    continue;
                }
                if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE
                    && offset > 0
                    && total_len.is_none()
                {
                    fetched_chunk = true;
                    total_len = Some(offset);
                    break;
                }
                if status == reqwest::StatusCode::OK {
                    if offset > 0 {
                        return Err(format!(
                            "Remote server ignored range at offset {offset} (HTTP 200)"
                        ));
                    }
                    if let Some(ct) = is_rejected_content_type(&response) {
                        return Err(format!(
                            "Remote download returned non-audio content-type: {ct}"
                        ));
                    }
                    if total_len.is_none() {
                        total_len = response.content_length();
                    }
                    let mut written_in_call = 0u64;
                    let copy_res = copy_with_progress(
                        &mut response,
                        &mut file,
                        0,
                        total_len,
                        cancel,
                        &mut |pos, tot| {
                            written_in_call = pos;
                            on_progress(pos, tot);
                        },
                    );
                    match copy_res {
                        Ok(bytes) => {
                            file.flush().map_err(|error| {
                                format!("Unable to flush remote cache file: {error}")
                            })?;
                            if bytes == 0 {
                                return Err("Remote track download returned no audio data".into());
                            }
                            return Ok(bytes);
                        }
                        Err(err)
                            if !is_cancelled(cancel)
                                && written_in_call > 0
                                && transient_retries < CHUNK_RETRY_ATTEMPTS
                                && err.contains("Unable to buffer remote track") =>
                        {
                            transient_retries += 1;
                            offset = written_in_call;
                            let backoff = 250u64 << (transient_retries - 1);
                            dl_log!(
                                "remote stream reset at offset={offset}; resuming via range in {backoff}ms ({transient_retries}/{CHUNK_RETRY_ATTEMPTS}): {err}"
                            );
                            thread::sleep(Duration::from_millis(backoff));
                            fetched_chunk = true;
                            break;
                        }
                        Err(err) => return Err(err),
                    }
                }
                if status != reqwest::StatusCode::PARTIAL_CONTENT {
                    return Err(format!("Remote download returned HTTP {status}"));
                }
                if offset == 0 {
                    if let Some(ct) = is_rejected_content_type(&response) {
                        return Err(format!(
                            "Remote download returned non-audio content-type: {ct}"
                        ));
                    }
                }
                if let Some(range_header) = response
                    .headers()
                    .get(reqwest::header::CONTENT_RANGE)
                    .and_then(|value| value.to_str().ok())
                {
                    if let Some((start, _end, total)) = parse_content_range(range_header) {
                        if start != offset {
                            return Err(format!(
                                "Remote download returned unexpected range start {start} (expected {offset})"
                            ));
                        }
                        if total_len.is_none() {
                            total_len = total;
                        }
                    }
                }
                let mut written_in_chunk = 0u64;
                let copy_res = copy_with_progress(
                    &mut response,
                    &mut file,
                    offset,
                    total_len,
                    cancel,
                    &mut |pos, tot| {
                        written_in_chunk = pos.saturating_sub(offset);
                        on_progress(pos, tot);
                    },
                );
                let bytes = match copy_res {
                    Ok(b) => {
                        transient_retries = 0;
                        b
                    }
                    Err(err)
                        if !is_cancelled(cancel)
                            && transient_retries < CHUNK_RETRY_ATTEMPTS
                            && err.contains("Unable to buffer remote track") =>
                    {
                        transient_retries += 1;
                        offset = offset.saturating_add(written_in_chunk);
                        let backoff = 250u64 << (transient_retries - 1);
                        dl_log!(
                            "remote chunk body error at offset={offset}; retrying in {backoff}ms ({transient_retries}/{CHUNK_RETRY_ATTEMPTS}): {err}"
                        );
                        thread::sleep(Duration::from_millis(backoff));
                        fetched_chunk = true;
                        break;
                    }
                    Err(err) => return Err(err),
                };
                if bytes == 0 {
                    if total_len.is_none() {
                        total_len = Some(offset);
                        fetched_chunk = true;
                        break;
                    }
                    return Err(format!(
                        "Remote download returned empty chunk at bytes={offset}-{end}"
                    ));
                }
                offset = offset.saturating_add(bytes);
                fetched_chunk = true;
                break;
            }

            if !fetched_chunk {
                if last_forbidden.is_some() {
                    if is_cancelled(cancel) {
                        return Err("Download cancelled".to_owned());
                    }
                    dl_log!(
                        "remote prefetch retrying plain GET after range 403: client={client_tag} offset={offset} total={total_len:?}"
                    );
                    file.set_len(0)
                        .and_then(|_| file.seek(SeekFrom::Start(0)))
                        .map_err(|error| format!("Unable to reset remote cache file: {error}"))?;
                    let mut request = client.get(url);
                    for (key, value) in headers {
                        request = request.header(key, value);
                    }
                    let mut response = request.send().map_err(map_prefetch_error)?;
                    let status = response.status();
                    if status.is_success() {
                        if let Some(ct) = is_rejected_content_type(&response) {
                            return Err(format!(
                                "Remote download returned non-audio content-type: {ct}"
                            ));
                        }
                        let total = total_len.or_else(|| response.content_length());
                        let bytes = copy_with_progress(
                            &mut response,
                            &mut file,
                            0,
                            total,
                            cancel,
                            &mut on_progress,
                        )?;
                        file.flush().map_err(|error| {
                            format!("Unable to flush remote cache file: {error}")
                        })?;
                        if bytes == 0 {
                            return Err("Remote track download returned no audio data".into());
                        }
                        return Ok(bytes);
                    }
                    return Err(format!("Remote download returned HTTP {status}"));
                }
                return Err(format!(
                    "Remote download returned HTTP {}",
                    last_forbidden.unwrap_or(reqwest::StatusCode::FORBIDDEN)
                ));
            }
        }

        file.flush()
            .map_err(|error| format!("Unable to flush remote cache file: {error}"))?;
        if offset == 0 {
            return Err("Remote track download returned no audio data".into());
        }
        Ok(offset)
    })();

    if result.is_err() && remove_on_error {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    #[test]
    fn bounded_prefetch_shrinks_range_on_403_and_completes() {
        let payload: Vec<u8> = (0..(150 * 1024)).map(|i| (i % 251) as u8).collect();
        let server_payload = payload.clone();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("local addr");
        let server = thread::spawn(move || {
            for stream in listener.incoming().take(20) {
                let mut stream = stream.expect("accept");
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                    continue;
                }
                let mut range = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("range") {
                            range = Some(v.trim().to_owned());
                        }
                    }
                }
                let Some(range_val) =
                    range.and_then(|r| r.strip_prefix("bytes=").map(str::to_owned))
                else {
                    let _ =
                        stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
                    continue;
                };
                let Some((s, e)) = range_val.split_once('-') else {
                    let _ = stream
                        .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
                    continue;
                };
                if e.is_empty() {
                    let _ =
                        stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let start: usize = s.parse().unwrap();
                let end: usize = e.parse::<usize>().unwrap().min(server_payload.len() - 1);
                let len = end - start + 1;
                if len > 64 * 1024 {
                    let _ =
                        stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let header = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
                    server_payload.len()
                );
                stream.write_all(header.as_bytes()).unwrap();
                stream.write_all(&server_payload[start..=end]).unwrap();
                if end + 1 >= server_payload.len() {
                    break;
                }
            }
        });

        let temp_path =
            std::env::temp_dir().join(format!("obsidian-bounded-test-{}.bin", std::process::id()));
        let url = format!("http://{addr}/videoplayback?clen={}", payload.len());
        let mut last_seen = 0u64;
        let written = download_remote_bounded_with(
            &url,
            &HashMap::new(),
            &temp_path,
            None,
            |cur, _total| last_seen = cur,
        )
        .expect("download");
        let got = std::fs::read(&temp_path).expect("read downloaded file");
        let _ = std::fs::remove_file(&temp_path);
        server.join().expect("server thread");

        assert_eq!(written as usize, payload.len());
        assert_eq!(last_seen as usize, payload.len());
        assert_eq!(got, payload);
    }

    #[test]
    fn cancelled_download_returns_error_and_cleans_file() {
        let cancel = AtomicBool::new(true);
        let temp_path =
            std::env::temp_dir().join(format!("obsidian-cancel-test-{}.bin", std::process::id()));
        let err = download_remote_bounded_with(
            "http://127.0.0.1:1/never",
            &HashMap::new(),
            &temp_path,
            Some(&cancel),
            |_, _| {},
        )
        .unwrap_err();
        assert!(err.to_lowercase().contains("cancel"));
        assert!(!temp_path.exists());
    }

    #[test]
    fn progressive_state_unblocks_readers_and_propagates_cancel_and_error() {
        let temp_path = std::env::temp_dir().join(format!(
            "obsidian-prog-state-{}.bin",
            std::process::id()
        ));
        let state = Arc::new(ProgressiveState::new(temp_path));
        state.update_progress(1024, Some(4096));
        assert_eq!(state.byte_len(), Some(4096));
        assert_eq!(state.wait_for_read(512).unwrap(), 1024);

        let reader_state = Arc::clone(&state);
        let handle = thread::spawn(move || reader_state.wait_for_read(1024));
        thread::sleep(Duration::from_millis(20));
        state.update_progress(2048, Some(4096));
        assert_eq!(handle.join().unwrap().unwrap(), 2048);

        state.finish(Ok(2048));
        assert_eq!(state.wait_for_read(2048).unwrap(), 2048);

        let err_state = ProgressiveState::new(std::env::temp_dir().join("obsidian-prog-err.bin"));
        err_state.finish(Err("upstream 403".into()));
        assert_eq!(err_state.wait_for_read(0).unwrap_err(), "upstream 403");

        let cancel_state = ProgressiveState::new(std::env::temp_dir().join("obsidian-prog-cancel.bin"));
        cancel_state.cancel();
        assert!(cancel_state.is_cancelled());
        assert!(cancel_state.wait_for_read(0).is_err());
    }
}
