//! "Now playing" from any app that talks to the system media controls
//! (Spotify, browsers, media players...): Windows media controls, or MPRIS
//! on Linux. Runs in a background thread that is
//! only started when a widget uses a `media_*` variable.

use std::sync::{Arc, Mutex};
use std::time::Instant;
use tiny_skia::Pixmap;

#[derive(Clone, Default)]
pub struct MediaInfo {
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Seconds.
    pub position: f64,
    pub duration: f64,
    pub cover: Option<Arc<Pixmap>>,
    /// Changes every time the cover changes (used as a cache key).
    pub cover_id: u64,
}

#[derive(Default)]
struct Shared {
    info: MediaInfo,
    sampled: Option<Instant>,
}

#[derive(Default)]
pub struct Media {
    shared: Arc<Mutex<Shared>>,
    started: bool,
}

impl Media {
    pub fn ensure_started(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        #[cfg(any(windows, target_os = "linux"))]
        {
            let shared = self.shared.clone();
            std::thread::spawn(move || imp::run(shared));
        }
    }

    /// Snapshot, with the position extrapolated while playing.
    pub fn info(&self) -> MediaInfo {
        let s = self.shared.lock().unwrap();
        let mut info = s.info.clone();
        if info.playing {
            if let Some(t) = s.sampled {
                info.position += t.elapsed().as_secs_f64();
            }
        }
        if info.duration > 0.0 {
            info.position = info.position.min(info.duration);
        }
        info
    }
}

pub fn decode_image(bytes: &[u8]) -> Option<Pixmap> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let mut pm = Pixmap::new(w, h)?;
    for (dst, src) in pm.pixels_mut().iter_mut().zip(img.pixels()) {
        let [r, g, b, a] = src.0;
        *dst = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Some(pm)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Storage::Streams::DataReader;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    pub fn run(shared: Arc<Mutex<Shared>>) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut last_track = String::new();
        let mut cover_id = 0u64;
        loop {
            let manager = Manager::RequestAsync().and_then(|op| op.get());
            let Ok(manager) = manager else {
                crate::log::log("media: Windows media controls are not available");
                std::thread::sleep(Duration::from_secs(30));
                continue;
            };
            loop {
                match manager.GetCurrentSession() {
                    Ok(session) => {
                        if let Err(e) = poll(&session, &shared, &mut last_track, &mut cover_id) {
                            crate::log::log(format!("media: {e}"));
                        }
                    }
                    Err(_) => {
                        let mut s = shared.lock().unwrap();
                        s.info = MediaInfo::default();
                        last_track.clear();
                    }
                }
                std::thread::sleep(Duration::from_millis(1000));
            }
        }
    }

    fn poll(
        session: &Session,
        shared: &Arc<Mutex<Shared>>,
        last_track: &mut String,
        cover_id: &mut u64,
    ) -> windows::core::Result<()> {
        let props = session.TryGetMediaPropertiesAsync()?.get()?;
        let title = props.Title()?.to_string_lossy();
        let artist = props.Artist()?.to_string_lossy();
        let album = props.AlbumTitle()?.to_string_lossy();
        let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;

        let tl = session.GetTimelineProperties()?;
        let ticks = |t: i64| t as f64 / 10_000_000.0;
        let start = ticks(tl.StartTime()?.Duration);
        let end = ticks(tl.EndTime()?.Duration);
        let mut position = ticks(tl.Position()?.Duration) - start;
        if playing {
            // Apps update the position only now and then: extrapolate from that moment.
            let updated = tl.LastUpdatedTime()?.UniversalTime;
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as i64 / 100
                + 116_444_736_000_000_000;
            if updated > 0 && now > updated {
                position += ticks(now - updated);
            }
        }

        let track = format!("{title}\u{1}{artist}\u{1}{album}");
        let mut cover = None;
        let changed = track != *last_track;
        if changed {
            *last_track = track;
            *cover_id += 1;
            cover = read_cover(&props).ok().flatten().map(Arc::new);
        }

        let mut s = shared.lock().unwrap();
        s.info.active = true;
        s.info.playing = playing;
        s.info.title = title;
        s.info.artist = artist;
        s.info.album = album;
        s.info.position = position.max(0.0);
        s.info.duration = (end - start).max(0.0);
        if changed {
            s.info.cover = cover;
            s.info.cover_id = *cover_id;
        }
        s.sampled = Some(Instant::now());
        Ok(())
    }

    fn read_cover(
        props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> windows::core::Result<Option<Pixmap>> {
        let Ok(thumb) = props.Thumbnail() else { return Ok(None) };
        let stream = thumb.OpenReadAsync()?.get()?;
        let size = stream.Size()? as u32;
        if size == 0 {
            return Ok(None);
        }
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.get()?;
        let mut buf = vec![0u8; size as usize];
        reader.ReadBytes(&mut buf)?;
        Ok(decode_image(&buf))
    }
}

/// Linux: MPRIS players on the session bus (org.mpris.MediaPlayer2.*).
#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use std::collections::HashMap;
    use std::time::Duration;
    use zbus::blocking::{fdo::DBusProxy, Connection, Proxy};
    use zbus::zvariant::OwnedValue;

    const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

    pub fn run(shared: Arc<Mutex<Shared>>) {
        loop {
            match Connection::session() {
                Ok(conn) => {
                    let mut last_track = String::new();
                    let mut cover_id = 0u64;
                    loop {
                        if let Err(e) = poll(&conn, &shared, &mut last_track, &mut cover_id) {
                            crate::log::log(format!("media: {e}"));
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(1000));
                    }
                }
                Err(e) => crate::log::log(format!("media: no D-Bus session ({e})")),
            }
            std::thread::sleep(Duration::from_secs(10));
        }
    }

    fn player<'a>(conn: &Connection, name: &'a str) -> zbus::Result<Proxy<'a>> {
        Proxy::new(conn, name, "/org/mpris/MediaPlayer2", PLAYER)
    }

    /// The player to show: the one playing, else a paused one, else any.
    pub fn active_player(conn: &Connection) -> zbus::Result<Option<String>> {
        let names = DBusProxy::new(conn)?.list_names()?;
        let mut best: Option<(u8, String)> = None;
        for n in names.iter().map(|n| n.to_string()).filter(|n| n.starts_with("org.mpris.MediaPlayer2.")) {
            let status: String = player(conn, &n).and_then(|p| p.get_property("PlaybackStatus")).unwrap_or_default();
            let rank = match status.as_str() {
                "Playing" => 3,
                "Paused" => 2,
                _ => 1,
            };
            if best.as_ref().is_none_or(|(r, _)| rank > *r) {
                best = Some((rank, n));
            }
        }
        Ok(best.map(|(_, n)| n))
    }

    fn text(m: &HashMap<String, OwnedValue>, key: &str) -> String {
        let Some(v) = m.get(key) else { return String::new() };
        if let Ok(s) = String::try_from(v.try_clone().ok().unwrap_or_else(|| OwnedValue::from(0u8))) {
            return s;
        }
        if let Ok(list) = Vec::<String>::try_from(v.try_clone().ok().unwrap_or_else(|| OwnedValue::from(0u8))) {
            return list.join(", ");
        }
        String::new()
    }

    fn micros(m: &HashMap<String, OwnedValue>, key: &str) -> Option<f64> {
        let v = m.get(key)?;
        let n = i64::try_from(v)
            .ok()
            .or_else(|| u64::try_from(v).ok().map(|u| u as i64))
            .or_else(|| f64::try_from(v).ok().map(|f| f as i64))?;
        Some(n as f64 / 1e6)
    }

    fn poll(conn: &Connection, shared: &Arc<Mutex<Shared>>, last_track: &mut String, cover_id: &mut u64) -> zbus::Result<()> {
        let Some(name) = active_player(conn)? else {
            shared.lock().unwrap().info = MediaInfo::default();
            last_track.clear();
            return Ok(());
        };
        let p = player(conn, &name)?;
        let meta: HashMap<String, OwnedValue> = p.get_property("Metadata").unwrap_or_default();
        let status: String = p.get_property("PlaybackStatus").unwrap_or_default();
        let position = p.get_property::<i64>("Position").map(|us| us as f64 / 1e6).unwrap_or(0.0);
        let (title, artist, album) = (text(&meta, "xesam:title"), text(&meta, "xesam:artist"), text(&meta, "xesam:album"));
        let art = text(&meta, "mpris:artUrl");

        let track = format!("{title}\u{1}{artist}\u{1}{album}\u{1}{art}");
        let changed = track != *last_track;
        let mut cover = None;
        if changed {
            *last_track = track;
            *cover_id += 1;
            cover = read_cover(&art).map(Arc::new);
        }
        let mut s = shared.lock().unwrap();
        s.info.active = true;
        s.info.playing = status == "Playing";
        s.info.title = title;
        s.info.artist = artist;
        s.info.album = album;
        s.info.position = position.max(0.0);
        s.info.duration = micros(&meta, "mpris:length").unwrap_or(0.0).max(0.0);
        if changed {
            s.info.cover = cover;
            s.info.cover_id = *cover_id;
        }
        s.sampled = Some(Instant::now());
        Ok(())
    }

    fn read_cover(url: &str) -> Option<Pixmap> {
        let bytes = if let Some(path) = url.strip_prefix("file://") {
            std::fs::read(percent_decode(path)).ok()?
        } else if url.starts_with("http://") || url.starts_with("https://") {
            crate::web::get_bytes(url).ok()?
        } else {
            return None;
        };
        decode_image(&bytes)
    }

    fn percent_decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                // `get`: the two bytes may be half of a character.
                if let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
            out.push(b[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// Sends a command (PlayPause, Next, Previous, Stop) to the active player.
    pub fn command(method: &str) -> zbus::Result<()> {
        let conn = Connection::session()?;
        if let Some(name) = active_player(&conn)? {
            player(&conn, &name)?.call_method(method, &())?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use zbus::zvariant::Value;

        #[test]
        fn cover_paths() {
            assert_eq!(percent_decode("/a%20b/%C3%A9.png"), "/a b/é.png");
            assert_eq!(percent_decode("/plain"), "/plain");
            // A player that does not escape its paths must not break anything.
            assert_eq!(percent_decode("/100%"), "/100%");
            assert_eq!(percent_decode("/100%2"), "/100%2");
            assert_eq!(percent_decode("/50%zz"), "/50%zz");
            assert_eq!(percent_decode("/1%aé/%é"), "/1%aé/%é");
            assert!(read_cover("ftp://x/y.png").is_none());
            assert!(read_cover("file:///does/not/exist.png").is_none());
        }

        #[test]
        fn metadata() {
            let v = |v: Value| OwnedValue::try_from(v).unwrap();
            let m = HashMap::from([
                ("title".to_string(), v("Song".into())),
                ("artist".to_string(), v(vec!["A", "B"].into())),
                ("i".to_string(), v(2_500_000i64.into())),
                ("u".to_string(), v(1_000_000u64.into())),
                ("f".to_string(), v(500_000f64.into())),
            ]);
            assert_eq!((text(&m, "title"), text(&m, "artist"), text(&m, "none"), text(&m, "i")), ("Song".into(), "A, B".into(), "".into(), "".into()));
            assert_eq!((micros(&m, "i"), micros(&m, "u"), micros(&m, "f")), (Some(2.5), Some(1.0), Some(0.5)));
            assert_eq!((micros(&m, "title"), micros(&m, "none")), (None, None));
        }
    }
}

/// Media keys on Linux: the command goes straight to the player.
#[cfg(target_os = "linux")]
pub fn player_command(method: &str) {
    if let Err(e) = imp::command(method) {
        crate::log::log(format!("media: {method}: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(position: f64, duration: f64, playing: bool, ago: u64) -> MediaInfo {
        let m = Media::default();
        let mut s = m.shared.lock().unwrap();
        s.info = MediaInfo { active: true, playing, position, duration, ..Default::default() };
        s.sampled = Instant::now().checked_sub(std::time::Duration::from_secs(ago));
        drop(s);
        m.info()
    }

    #[test]
    fn position_moves_only_while_playing() {
        let p = playing(10.0, 100.0, true, 5).position;
        assert!((15.0..16.0).contains(&p), "{p}");
        assert_eq!(playing(10.0, 100.0, false, 5).position, 10.0);
        assert_eq!(playing(98.0, 100.0, true, 5).position, 100.0); // never past the end
        assert!(playing(98.0, 0.0, true, 5).position >= 103.0); // a stream has no end
    }

    #[test]
    fn images() {
        let mut png = Vec::new();
        let img = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 200, 100, 0, 128]).unwrap();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let pm = decode_image(&png).unwrap();
        assert_eq!((pm.width(), pm.height()), (2, 1));
        assert_eq!(pm.data(), [255, 0, 0, 255, 100, 50, 0, 128]); // premultiplied
        assert!(decode_image(b"not an image").is_none());
        assert!(decode_image(&[]).is_none());
    }
}
