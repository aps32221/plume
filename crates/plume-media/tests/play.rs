//! Decodes real files; skipped without `tools/fetch-testdata.sh`.
#![cfg(windows)]
use plume_media::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn file(p: &str) -> Option<Vec<u8>> {
    std::fs::read(format!("{}/../../testdata/wpt/{p}", env!("CARGO_MANIFEST_DIR"))).ok()
}
fn until(p: &Player, what: &str, f: impl Fn(&Status) -> bool) -> Status {
    let t = Instant::now();
    loop {
        let s = p.status();
        if f(&s) {
            return s;
        }
        assert!(t.elapsed() < Duration::from_secs(8), "{what}: {s:?} {:?}", p.buffered(None));
        std::thread::sleep(Duration::from_millis(3));
    }
}
fn player() -> Player {
    let p = Player::new(Arc::new(|| {}));
    p.gain(0.0);
    p.target(160, 120);
    p
}

#[test]
fn streams() {
    assert_eq!(decoders(), (true, true));
    let Some(d) = file("media-source/mp4/test.mp4") else { return };
    let p = player();
    let b = p.add_source();
    for c in d.chunks(5000) {
        p.append(b, c, 0.0, (0.0, f64::INFINITY), None).unwrap();
    }
    println!("{:?} {:?}", p.status(), p.buffered(None));
    until(&p, "ready", |s| s.ready >= 3);
    let pic = p.picture().expect("a first picture");
    assert_eq!((pic.w, pic.h), (160, 120));
    p.play(true);
    let t = Instant::now();
    until(&p, "one second", |s| s.time >= 1.0);
    let real = t.elapsed().as_secs_f64();
    assert!((0.85..1.4).contains(&real), "one second took {real}");
    p.seek(4.0);
    let s = until(&p, "seek", |s| !s.seeking);
    assert!(s.time >= 3.99 && s.time < 4.3);
    p.complete(true);
    p.seek(p.status().duration - 0.5);
    let s = until(&p, "end", |s| s.ended);
    println!("{s:?}");
    assert!((s.time - s.duration).abs() < 0.01);
}

#[test]
fn files() {
    for (f, video, audio) in [("media/movie_5.mp4", true, true), ("media/sound_5.mp3", false, true), ("media/white.mp4", true, false), ("media/speech.wav", false, true)] {
        let Some(d) = file(f) else { return };
        let p = player();
        p.load(d);
        let s = until(&p, f, |s| s.ready >= 4 || s.error.is_some());
        println!("{f} {s:?}");
        assert_eq!((s.video, s.audio, s.error), (video, audio, None), "{f}");
        p.play(true);
        until(&p, f, |s| s.time > 0.3 || s.ended);
        p.seek((s.duration - 0.3).max(0.0));
        until(&p, f, |s| s.ended);
        if f.contains("white") {
            let c = p.picture().unwrap().px[0];
            assert!(c & 255 > 240 && c >> 8 & 255 > 240 && c >> 16 & 255 > 240, "{c:x}");
        }
    }
}

#[test]
fn nonsense() {
    let p = player();
    p.load(b"not a film".to_vec());
    until(&p, "error", |s| s.error.is_some());
    let p = player();
    let b = p.add_source();
    assert!(p.append(b, &[0, 0, 0, 90, 9, 9, 9, 9, 0, 0], 0.0, (0.0, f64::INFINITY), None).is_err());
}

#[test]
fn picture_only() {
    let Some(d) = file("media-source/mp4/test-v-128k-320x240-30fps-10kfr.mp4") else { return };
    let p = player();
    let b = p.add_source();
    p.append(b, &d, 0.0, (0.0, f64::INFINITY), None).unwrap();
    println!("{:?}", p.buffered(None));
    p.play(true);
    until(&p, "playing", |s| s.time > 0.3);
    let t = Instant::now();
    for x in [1.0, 0.0, 1.5, 0.2] {
        p.seek(x);
        until(&p, "seek", |s| !s.seeking);
        println!("{x}: {:?}", t.elapsed());
    }
    p.complete(true);
    until(&p, "end", |s| s.ended);
}
