//! Files made to break the MP4 reader. In a release build a panic ends the whole browser, so each
//! of these has to be refused, not merely survived.
use plume_media::mp4::Parser;

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes(), &kind[..], body].concat()
}
fn cat(v: &[Vec<u8>]) -> Vec<u8> {
    v.concat()
}
fn words(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
/// An initialization segment with one H.264 track, id 1; `tkhd`, `mdhd` and `elst` as given.
fn init(tkhd: &[u8], mdhd: &[u8], elst: Option<&[u8]>) -> Vec<u8> {
    let avc1 = bx(b"avc1", &cat(&[vec![0; 78], bx(b"avcC", &[1, 66, 0, 30])]));
    let stsd = bx(b"stsd", &cat(&[vec![0; 8], avc1]));
    let mdia = bx(b"mdia", &cat(&[bx(b"mdhd", mdhd), bx(b"minf", &bx(b"stbl", &stsd))]));
    let edts = elst.map_or(vec![], |e| bx(b"edts", &bx(b"elst", e)));
    let trak = bx(b"trak", &cat(&[bx(b"tkhd", tkhd), edts, mdia]));
    bx(b"moov", &cat(&[bx(b"mvhd", &words(&[0, 0, 0, 1000, 0])), trak]))
}
fn good() -> Vec<u8> {
    init(&words(&[0, 0, 0, 1]), &words(&[0, 0, 0, 1000]), None)
}

#[test]
fn a_sound_file_opens() {
    let mut out = vec![];
    assert_eq!(Parser::default().push(&good(), &mut out), Ok(()));
    assert_eq!(out.len(), 1);
}

#[test]
fn empty_headers() {
    let (t, m) = (words(&[0, 0, 0, 1]), words(&[0, 0, 0, 1000]));
    for f in [init(&[], &m, None), init(&t, &[], None), init(&t, &m, Some(&[]))] {
        assert!(Parser::default().push(&f, &mut vec![]).is_err());
    }
}

/// A sample said to lie at the very end of the address space.
#[test]
fn far_away_sample() {
    let tfhd = cat(&[words(&[1, 1]), u64::MAX.to_be_bytes().to_vec()]);
    let trun = words(&[0x200, 1, 2]);
    let moof = bx(b"moof", &bx(b"traf", &cat(&[bx(b"tfhd", &tfhd), bx(b"trun", &trun)])));
    let mut out = vec![];
    let _ = Parser::default().push(&cat(&[good(), moof, bx(b"free", &[0; 64])]), &mut out);
    assert_eq!(out.len(), 1, "no such sample");
}

/// Samples without a single byte to back them: the count alone may ask for four billion.
#[test]
fn samples_from_nothing() {
    let moof = bx(b"moof", &bx(b"traf", &cat(&[bx(b"tfhd", &words(&[0, 1])), bx(b"trun", &words(&[0, 5_000_000]))])));
    let t = std::time::Instant::now();
    assert!(Parser::default().push(&cat(&[good(), moof]), &mut vec![]).is_err(), "made in {:?}", t.elapsed());
}

/// Real and made-up files with a few bytes changed, cut into pieces of any size.
#[test]
fn damaged() {
    let mut files = vec![];
    for (f, s) in [(0, 0), (1, 0), (4, 4), (0xf01, 4)] {
        let run = cat(&[words(&[f, 2]), vec![0; 40]]);
        let traf = bx(b"traf", &cat(&[bx(b"tfhd", &words(&[8, 1, 40])), bx(b"tfdt", &words(&[0, s])), bx(b"trun", &run)]));
        files.push(cat(&[good(), bx(b"moof", &traf), bx(b"mdat", &[7; 90])]));
    }
    for f in ["movie_300.mp4", "test-1s.mp4"] {
        files.extend(std::fs::read(format!("{}/../../testdata/wpt/media/{f}", env!("CARGO_MANIFEST_DIR"))).ok());
    }
    let mut x = 0x9e3779b97f4a7c15u64;
    let mut below = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < end {
        for f in &files {
            // Boxes that say how things are laid out come first or last, so aim there.
            let mut d = f.clone();
            for _ in 0..1 + below(6) {
                let (near, n) = (below(d.len().min(4000)), d.len());
                let i = if below(2) == 0 { near } else { n - 1 - near };
                d[i] = [0, 1, 0x7f, 0x80, 0xff, below(256) as u8][below(6)];
            }
            let (mut p, mut out, mut rest) = (Parser::default(), vec![], &d[..]);
            while !rest.is_empty() {
                let k = (1 + below(d.len() / 3)).min(rest.len());
                if p.push(&rest[..k], &mut out).is_err() {
                    break;
                }
                rest = &rest[k..];
            }
        }
    }
}
