//! Đọc to bằng giọng Google: tải mp3 về thư mục tạm rồi phát bằng MediaPlayer (hoặc MCI) của Windows.
//! Google lỗi/bị chặn thì chuyển sang giọng có sẵn của Windows (chạy offline).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{Interface, HSTRING};
use windows::Foundation::{IClosable, TypedEventHandler, Uri};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlayer, MediaPlayerFailedEventArgs};
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use super::{http, native};
use crate::log;
use crate::tts_text;

const ALIAS: &str = "sngtts";

static TOKEN: AtomicI32 = AtomicI32::new(0);
static PLAY: Mutex<()> = Mutex::new(());
static FAILED: OnceLock<Box<dyn Fn(String) + Send + Sync>> = OnceLock::new();

/// Đăng ký nơi nhận lý do không đọc được (để hiện cho người dùng).
pub fn on_failed(f: impl Fn(String) + Send + Sync + 'static) {
    let _ = FAILED.set(Box::new(f));
}

fn fail(msg: &str) {
    if let Some(f) = FAILED.get() {
        f(msg.to_string());
    }
}

/// Đọc câu mới thì câu cũ tự dừng.
pub fn speak(text: &str, lang: &str) {
    let text = text.trim().to_string();
    if text.is_empty() {
        return;
    }
    let lang = tts_text::normalize_lang(lang, &text);
    let token = TOKEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || work(&text, &lang, token));
}

/// Dừng mọi câu đang đọc.
pub fn stop() {
    TOKEN.fetch_add(1, Ordering::SeqCst);
}

fn current() -> i32 {
    TOKEN.load(Ordering::SeqCst)
}

fn tmp(name: &str) -> PathBuf {
    std::env::temp_dir().join(name)
}

/// Đóng đối tượng WinRT (`IClosable`) khi ra khỏi phạm vi, kể cả khi lỗi giữa chừng. Không đóng thì bộ phát nhạc, bộ tổng hợp
/// giọng và luồng âm thanh giữ pipeline Media Foundation cùng bộ đệm của chúng cho tới khi COM tự thu, thường rất lâu.
struct Closer(Option<IClosable>);

impl Closer {
    fn of<T: Interface>(o: &T) -> Closer {
        Closer(o.cast::<IClosable>().ok())
    }
}

impl Drop for Closer {
    fn drop(&mut self) {
        if let Some(c) = self.0.take() {
            let _ = c.Close();
        }
    }
}

fn trunc800(t: &str) -> String {
    t.chars().take(800).collect()
}

fn work(text: &str, lang: &str, token: i32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut files: Vec<PathBuf> = Vec::new();
    run(text, lang, token, &mut files);
    for f in files {
        let _ = std::fs::remove_file(f);
    }
    // Đọc xong: lớp Media Foundation / WinRT vừa nạp chiếm khá nhiều RAM, trả lại ngay thay vì chờ lần dọn định kỳ.
    native::trim_memory();
}

fn is_wav(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

fn run(text: &str, lang: &str, token: i32, files: &mut Vec<PathBuf>) {
    let mut why: Option<String> = None;
    for (i, c) in tts_text::chunks(text, 180).into_iter().take(12).enumerate() {
        if token != current() {
            return;
        }
        let (data, err) = download(&c, lang);
        why = err;
        let Some(data) = data else { break };
        let p = tmp(&format!("sngtrans_tts_{}_{}_{}.mp3", std::process::id(), token, i));
        if std::fs::write(&p, data).is_err() {
            why = Some("không ghi được file tạm".into());
            break;
        }
        files.push(p);
    }
    if token != current() {
        return;
    }

    if files.is_empty() || why.is_some() {
        // Google lỗi/bị chặn: chuyển sang giọng của Windows
        log::info(&format!("giọng Google lỗi ({}), thử giọng Windows", why.as_deref().unwrap_or("không có dữ liệu")));
        for f in files.drain(..) {
            let _ = std::fs::remove_file(f);
        }
        match local_synthesize(&trunc800(text), lang) {
            Some(w) => files.push(w),
            None => {
                fail(crate::i18n::tr(
                    "Không đọc to được: không kết nối được giọng Google và máy chưa có giọng Windows cho ngôn ngữ này \
                     (Cài đặt Windows > Thời gian & ngôn ngữ > Giọng nói).",
                    "Can't read aloud: couldn't reach the Google voice and this PC has no Windows voice for this language \
                     (Windows Settings > Time & language > Speech).",
                ));
                return;
            }
        }
    }
    if token != current() || files.is_empty() {
        return;
    }
    let mut ok = play_all(files, token);
    if !ok && token == current() && !is_wav(&files[0]) {
        // Có mp3 nhưng máy không phát được: thử giọng Windows (file wav)
        log::info("không phát được mp3 của Google, thử giọng Windows");
        if let Some(w) = local_synthesize(&trunc800(text), lang) {
            files.push(w.clone());
            ok = play_all(&[w], token);
        }
    }
    if !ok && token == current() {
        fail(crate::i18n::tr(
            "Không phát được âm thanh. Kiểm tra loa/thiết bị phát mặc định của Windows, \
             hoặc gửi file nhật ký %APPDATA%\\SngTrans\\sngtrans.log để xem nguyên nhân.",
            "Couldn't play the audio. Check your speakers / default playback device in Windows, \
             or send the log file %APPDATA%\\SngTrans\\sngtrans.log to find the cause.",
        ));
    }
}

/// Tải mp3 một đoạn; thử lần lượt các client của Google. Trả None và lý do nếu hỏng.
fn download(chunk: &str, lang: &str) -> (Option<Vec<u8>>, Option<String>) {
    let mut why = None;
    for client in ["tw-ob", "gtx"] {
        let url = format!(
            "https://translate.google.com/translate_tts?ie=UTF-8&client={}&tl={}&total=1&idx=0&textlen={}&q={}",
            client,
            crate::translate::escape(lang),
            chunk.chars().count(),
            crate::translate::escape(chunk)
        );
        let o = http::Opts {
            headers: "Referer: https://translate.google.com/\r\n".into(),
            resolve_ms: 8000, connect_ms: 8000, send_ms: 8000, recv_ms: 8000,
            ..Default::default()
        };
        match http::get_bytes(&url, &o) {
            Ok(d) if d.len() > 200 && tts_text::looks_like_mp3(&d) => return (Some(d), None),
            Ok(_) => why = Some(format!("phản hồi rỗng ({})", client)),
            Err(e) => why = Some(format!("{} ({})", e, client)),
        }
    }
    (None, why)
}

fn play_all(files: &[PathBuf], token: i32) -> bool {
    let _g = PLAY.lock().unwrap(); // chờ câu cũ dừng hẳn rồi mới phát
    let mut any = false;
    for f in files {
        if token != current() {
            return true; // bị câu mới thay thế: không phải lỗi
        }
        if play_file(f, token) {
            any = true;
        } else if !any {
            return false;
        }
    }
    any
}

/// Ưu tiên bộ phát của Windows (MediaPlayer), không được thì thử MCI.
fn play_file(path: &Path, token: i32) -> bool {
    play_media(path, token) || play_mci(path, token)
}

fn play_media(path: &Path, token: i32) -> bool {
    let r = (|| -> windows::core::Result<Option<String>> {
        let player = MediaPlayer::new()?;
        let _close = Closer::of(&player);
        player.SetVolume(1.0)?;
        let done = Arc::new((Mutex::new(None::<Option<String>>), Condvar::new()));
        let d1 = done.clone();
        player.MediaEnded(&TypedEventHandler::new(move |_, _| {
            *d1.0.lock().unwrap() = Some(None);
            d1.1.notify_all();
            Ok(())
        }))?;
        let d2 = done.clone();
        player.MediaFailed(&TypedEventHandler::new(
            move |_, args: windows::core::Ref<MediaPlayerFailedEventArgs>| {
                let msg = args.as_ref().and_then(|a| a.ErrorMessage().ok()).map(|h| h.to_string()).unwrap_or_default();
                *d2.0.lock().unwrap() = Some(Some(msg));
                d2.1.notify_all();
                Ok(())
            },
        ))?;
        let url = format!("file:///{}", path.to_string_lossy().replace('\\', "/"));
        let uri = Uri::CreateUri(&HSTRING::from(url))?;
        player.SetSource(&MediaSource::CreateFromUri(&uri)?)?;
        player.Play()?;
        let t = Instant::now();
        let mut g = done.0.lock().unwrap();
        while g.is_none() && token == current() && t.elapsed() < Duration::from_secs(90) {
            g = done.1.wait_timeout(g, Duration::from_millis(60)).unwrap().0;
        }
        let res = g.clone().flatten();
        drop(g);
        let _ = player.Pause();
        Ok(res)
    })();
    match r {
        Ok(None) => true,
        Ok(Some(msg)) => {
            log::info(&format!("MediaPlayer lỗi: {}", msg));
            false
        }
        Err(e) => {
            log::error(&format!("MediaPlayer không phát được: {}", e), None);
            false
        }
    }
}

fn play_mci(path: &Path, token: i32) -> bool {
    native::mci(&format!("close {}", ALIAS));
    let ty = if is_wav(path) { "waveaudio" } else { "mpegvideo" };
    let (r, _) = native::mci(&format!("open \"{}\" type {} alias {}", path.display(), ty, ALIAS));
    if r != 0 {
        log::info(&format!("MCI không mở được file âm thanh (mã {})", r));
        return false;
    }
    let (r, _) = native::mci(&format!("play {} from 0", ALIAS));
    if r != 0 {
        log::info(&format!("MCI không phát được file âm thanh (mã {})", r));
        native::mci(&format!("close {}", ALIAS));
        return false;
    }
    let t = Instant::now();
    while token == current() && t.elapsed() < Duration::from_secs(90) {
        std::thread::sleep(Duration::from_millis(60));
        let (r, mode) = native::mci(&format!("status {} mode", ALIAS));
        if r != 0 {
            break;
        }
        if mode.to_lowercase().starts_with("stopped") && t.elapsed() > Duration::from_millis(300) {
            break;
        }
    }
    native::mci(&format!("stop {}", ALIAS));
    native::mci(&format!("close {}", ALIAS));
    true
}

// ---------------------------------------------------------------- giọng có sẵn của Windows

/// Tạo file .wav cho đoạn chữ; None nếu máy chưa có giọng phù hợp.
/// Cần cài giọng của ngôn ngữ đó: Cài đặt Windows > Thời gian & ngôn ngữ > Giọng nói.
fn local_synthesize(text: &str, lang: &str) -> Option<PathBuf> {
    let r = (|| -> windows::core::Result<Option<PathBuf>> {
        let want = lang.trim().to_lowercase();
        let base = want.split('-').next().unwrap_or("").to_string();
        let voices = SpeechSynthesizer::AllVoices()?;
        let mut exact = None;
        let mut loose = None;
        for v in voices {
            let l = v.Language()?.to_string().to_lowercase();
            if l == want {
                exact = Some(v);
                break;
            }
            if loose.is_none() && (l.starts_with(&format!("{}-", base)) || l == base) {
                loose = Some(v);
            }
        }
        let Some(voice) = exact.or(loose) else {
            log::info(&format!("không có giọng Windows cho \"{}\"", lang));
            return Ok(None);
        };
        let synth = SpeechSynthesizer::new()?;
        let _close_synth = Closer::of(&synth);
        synth.SetVoice(&voice)?;
        let stream = synth.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.get()?;
        let _close_stream = Closer::of(&stream);
        let size = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        let _close_reader = Closer::of(&reader);
        reader.LoadAsync(size)?.get()?;
        let mut buf = vec![0u8; size as usize];
        reader.ReadBytes(&mut buf)?;
        let path = tmp(&format!("sngtrans_voice_{}_{}.wav", std::process::id(), native::tick_ms()));
        std::fs::write(&path, buf).map_err(|e| windows::core::Error::new(windows::core::HRESULT(-1), e.to_string()))?;
        Ok(Some(path))
    })();
    match r {
        Ok(p) => p,
        Err(e) => {
            log::error(&format!("giọng Windows lỗi: {}", e), None);
            None
        }
    }
}
