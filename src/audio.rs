use rodio::{Decoder, OutputStream, Sink};
use std::{
    fs,
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    os::unix::net::UnixStream,
    process::{Child, Command},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub const MPV_SOCK_PATH: &str = "/tmp/rust-radio.sock";

/// Gestisce il motore audio ibrido (Nativo Rust + Fallback su mpv snellito)
pub enum AudioPlayer {
    Native {
        stop_flag: Arc<AtomicBool>,
        volume: Arc<AtomicU32>,
        worker: Option<JoinHandle<()>>,
    },
    Mpv(Child),
}


impl AudioPlayer {
        /// Avvia lo stream risolvendo eventuali playlist .m3u/.pls e tentando il motore nativo
    pub fn is_alive(&mut self) -> bool {
        match self {
            AudioPlayer::Native { worker, .. } => {
                worker.as_ref().map_or(false, |h| !h.is_finished())
            }
             AudioPlayer::Mpv(child) => matches!(child.try_wait(), Ok(None)),

        }
    }

    pub fn play(url: &str, current_track: Arc<Mutex<Option<String>>>, volume: u32) -> Option<Self> {
        let lower_url = url.to_lowercase();
        let path_part = lower_url.split('?').next().unwrap_or("");

        // Risolviamo subito le playlist .m3u o .pls per scoprire il vero formato audio
        let resolved_url = if path_part.ends_with(".m3u") || path_part.ends_with(".pls") {
            match Self::resolve_playlist(url) {
                Some(u) => u,
                None => {
                    Self::notify_error("Unable to read playlist or stream offline.");
                    return None;
                }
            }
        } else {
            url.to_string()
        };

        let resolved_lower = resolved_url.to_lowercase();
        let resolved_path = resolved_lower.split('?').next().unwrap_or("");

        // Gli stream HLS (.m3u8) o AAC grezzi vanno direttamente su mpv per massima compatibilità
        if resolved_path.ends_with(".m3u8")
            || resolved_path.ends_with(".aac")
            || resolved_path.ends_with(".aacp")
        {
            return Self::start_mpv(&resolved_url, volume);
        }

        // Prova prima con il motore nativo Rust (MP3, OGG, FLAC)
        if let Some(native) = Self::try_native(&resolved_url, Arc::clone(&current_track), volume) {
            return Some(native);
        }

        // Fallback su mpv snellito
        Self::start_mpv(&resolved_url, volume)
    }
    
    pub fn set_volume(&mut self, vol: u32) {
        let clamped = vol.min(100);
        match self {
            AudioPlayer::Native { volume, .. } => {
                volume.store(clamped, Ordering::Relaxed);
            }
            AudioPlayer::Mpv(_) => {
                if let Ok(mut stream) = UnixStream::connect(MPV_SOCK_PATH) {
                    let cmd = format!("{{\"command\": [\"set_property\", \"volume\", {clamped}]}}\n");
                    let _ = stream.write_all(cmd.as_bytes());
                    let _ = stream.flush();
                }
            }
        }
    }

    fn resolve_playlist(url: &str) -> Option<String> {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(5))
            .build();

        let resp = agent
            .get(url)
            .set("User-Agent", "VLC/3.0.20 LibVLC/3.0.20")
            .call()
            .ok()?;

        let body = resp.into_string().ok()?;

        for line in body.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            // Formato .m3u: URL diretto
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                return Some(trimmed.to_string());
            }
            // Formato .pls: File1=http://... (case-insensitive)
            if trimmed.to_lowercase().starts_with("file1=") {
                if let Some((_, candidate)) = trimmed.split_once('=') {
                    let url_clean = candidate.trim();
                    if url_clean.starts_with("http://") || url_clean.starts_with("https://") {
                        return Some(url_clean.to_string());
                    }
                }
            }
        }
        None
    }

    /// Arresta la riproduzione e libera immediatamente risorse e processi
    pub fn stop(&mut self) {
        match self {
            AudioPlayer::Native { stop_flag, worker, .. } => {
                stop_flag.store(true, Ordering::SeqCst);
                if let Some(handle) = worker.take() {
                    let _ = handle.join();
                }
            }
            AudioPlayer::Mpv(child) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_file(MPV_SOCK_PATH);
            }
        }
    }


    /// Tenta di aprire lo stream HTTP e riprodurlo con Rodio + Symphonia
    fn try_native(url: &str, current_track: Arc<Mutex<Option<String>>>, initial_vol: u32) -> Option<Self> {
        let volume = Arc::new(AtomicU32::new(initial_vol.min(100)));
        let vol_clone = Arc::clone(&volume);
        
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(10))
            .build();

        let resp = agent
            .get(url)
            .set("Icy-MetaData", "1")
            .set("User-Agent", "VLC/3.0.20 LibVLC/3.0.20")
            .call()
            .ok()?;

        let content_type = resp
            .header("Content-Type")
            .unwrap_or("")
            .to_lowercase();

        // Verifica se il formato è uno stream diretto gestibile da Symphonia
        let supported = content_type.contains("audio/mpeg")
            || content_type.contains("audio/mp3")
            || content_type.contains("audio/ogg")
            || content_type.contains("application/ogg")
            || content_type.contains("audio/flac");


        if !supported {
            return None;
        }

        let metaint = resp
            .header("icy-metaint")
            .and_then(|v| v.parse::<usize>().ok());

        let reader = resp.into_reader();
        let icy_stream = IcyStream::new(reader, metaint, current_track);
        let non_seekable = NonSeekableStream(BufReader::with_capacity(32 * 1024, icy_stream));

        // Canale per verificare che Rodio inizializzi davvero il decoder prima di confermare
        let (init_tx, init_rx) = std::sync::mpsc::channel::<bool>();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);

        let worker = thread::spawn(move || {
            let Ok((_stream, stream_handle)) = OutputStream::try_default() else {
                let _ = init_tx.send(false);
                return;
            };

            let Ok(sink) = Sink::try_new(&stream_handle) else {
                let _ = init_tx.send(false);
                return;
            };

            let Ok(decoder) = Decoder::new(non_seekable) else {
                let _ = init_tx.send(false);
                return;
            };

            // Decoder pronto e valido!
            let _ = init_tx.send(true);
            sink.set_volume(vol_clone.load(Ordering::Relaxed) as f32 / 100.0);
            sink.append(decoder);

            while !stop_clone.load(Ordering::SeqCst) && !sink.empty() {
                let target = vol_clone.load(Ordering::Relaxed) as f32 / 100.0;
                if (sink.volume() - target).abs() > 0.005 {
                    sink.set_volume(target);
                }
                thread::sleep(Duration::from_millis(100));
            }
            sink.stop();
        });

        // Attende l'esito dell'inizializzazione del decoder (max 5 secondi)
        match init_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(true) => Some(AudioPlayer::Native {
                stop_flag, volume,
                worker: Some(worker),
            }),
            _ => {
                stop_flag.store(true, Ordering::SeqCst);
                let _ = worker.join();
                None
            }
        }
    }

    /// Avvia mpv con configurazione minimale a basso consumo di RAM
    fn start_mpv(url: &str, initial_vol: u32) -> Option<Self> {
        let clamped_vol = initial_vol.min(100);
        let _ = fs::remove_file(MPV_SOCK_PATH);
        match Command::new("mpv")
            .args([
                "--no-video",
                "--no-config",
                "--load-scripts=no",
                "--audio-display=no",
                "--user-agent=VLC/3.0.20 LibVLC/3.0.20",
                "--demuxer-max-bytes=512KiB",
                "--demuxer-max-back-bytes=128KiB",
                "--quiet",
                &format!("--volume={clamped_vol}"),
                &format!("--input-ipc-server={MPV_SOCK_PATH}"),
                url,
            ])
            .spawn()
        {
            Ok(child) => Some(AudioPlayer::Mpv(child)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                Self::notify_error("This stream format requires 'mpv' installed on your system.");
                None
            }
            Err(_) => {
                Self::notify_error("Playback failed: unable to start stream.");
                None
            }
        }
    }

    pub fn notify_error(msg: &str) {
        let _ = notify_rust::Notification::new()
            .appname("RustRadio")
            .summary("RustRadio")
            .body(msg)
            .icon("rust-radio")
            .show();
    }

}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Filtra i metadati ICY dallo stream audio e aggiorna il titolo del brano
struct IcyStream<R: Read> {
    inner: R,
    metaint: Option<usize>,
    bytes_until_meta: usize,
    current_track: Arc<Mutex<Option<String>>>,
}

impl<R: Read> IcyStream<R> {
    fn new(inner: R, metaint: Option<usize>, current_track: Arc<Mutex<Option<String>>>) -> Self {
        Self {
            inner,
            metaint,
            bytes_until_meta: metaint.unwrap_or(0),
            current_track,
        }
    }

    fn read_metadata_block(&mut self) -> io::Result<()> {
        let mut len_byte = [0u8; 1];
        self.inner.read_exact(&mut len_byte)?;
        let meta_len = (len_byte[0] as usize) * 16;

        if meta_len > 0 {
            let mut meta_buf = vec![0u8; meta_len];
            self.inner.read_exact(&mut meta_buf)?;
            let meta_str = String::from_utf8_lossy(&meta_buf);

            if let Some(title) = parse_stream_title(&meta_str) {
                if !title.is_empty() && !title.starts_with("http") {
                    if let Ok(mut track) = self.current_track.lock() {
                        *track = Some(title);
                    }
                }
            }
        }
        Ok(())
    }
}

impl<R: Read> Read for IcyStream<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(metaint) = self.metaint else {
            return self.inner.read(buf);
        };

        if self.bytes_until_meta == 0 {
            self.read_metadata_block()?;
            self.bytes_until_meta = metaint;
        }

        let max_read = buf.len().min(self.bytes_until_meta);
        let n = self.inner.read(&mut buf[..max_read])?;
        self.bytes_until_meta -= n;
        Ok(n)
    }
}

/// Estrae il valore di StreamTitle='...'; dal blocco metadati ICY
fn parse_stream_title(raw: &str) -> Option<String> {
    let start_key = "StreamTitle='";
    let start = raw.find(start_key)? + start_key.len();
    let rest = &raw[start..];
    let end = rest.find("';")?;
    Some(rest[..end].trim().to_string())
}

/// Wrapper per soddisfare il trait Read + Seek richiesto da rodio::Decoder su stream live
struct NonSeekableStream<R: Read>(R);

impl<R: Read> Read for NonSeekableStream<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl<R: Read> Seek for NonSeekableStream<R> {
    fn seek(&mut self, _pos: SeekFrom) -> io::Result<u64> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Live radio streams do not support seeking",
        ))
    }
}

