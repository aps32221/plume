//! Windows: Media Foundation decoders and WASAPI output, all inside this process.
use crate::mp4::Codec;
use crate::picture::Yuv;
use crate::{Block, Sound};
use std::mem::ManuallyDrop;
use windows::core::{Result, GUID};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;

const H264: GUID = GUID::from_u128(0x62CE7E72_4C71_4D20_B15D_452831A87D9D);
const AAC: GUID = GUID::from_u128(0x32D186A7_218F_4C75_8876_DD77273A8999);

/// COM and Media Foundation for the lifetime of a thread's work.
pub struct Session;
impl Session {
    pub fn new() -> Option<Session> {
        // SAFETY: plain initialisation calls, balanced in `drop`.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).ok()?;
        }
        Some(Session)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: balances `new`.
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

pub fn has_h264() -> bool {
    has(&H264)
}
pub fn has_aac() -> bool {
    has(&AAC)
}
fn has(id: &GUID) -> bool {
    // SAFETY: creates and drops a decoder.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance::<_, IMFTransform>(id, None, CLSCTX_INPROC_SERVER).is_ok()
    }
}

/// The visible part, stride and colours of a decoder's or reader's output.
#[derive(Clone, Copy, Default, Debug)]
struct Shape {
    w: usize,
    h: usize,
    stride: usize,
    rows: usize,
    crop: (usize, usize),
    bt709: bool,
    full: bool,
}
unsafe fn shape(t: &IMFMediaType) -> Result<Shape> {
    let size = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
    let (cw, ch) = ((size >> 32) as usize, size as u32 as usize);
    let mut s = Shape { w: cw, h: ch, stride: t.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(cw as u32) as usize, rows: ch, ..Default::default() };
    let mut a = MFVideoArea::default();
    let raw = std::slice::from_raw_parts_mut(&mut a as *mut _ as *mut u8, std::mem::size_of::<MFVideoArea>());
    if t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, raw, None).is_ok() && a.Area.cx > 0 && a.Area.cy > 0 {
        s.crop = (a.OffsetX.value.max(0) as usize, a.OffsetY.value.max(0) as usize);
        (s.w, s.h) = ((a.Area.cx as usize).min(cw - s.crop.0), (a.Area.cy as usize).min(ch - s.crop.1));
    }
    s.bt709 = match t.GetUINT32(&MF_MT_YUV_MATRIX) {
        Ok(m) if m == MFVideoTransferMatrix_BT601.0 as u32 => false,
        Ok(m) if m == MFVideoTransferMatrix_BT709.0 as u32 => true,
        _ => s.h > 576,
    };
    s.full = t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|r| r == MFNominalRange_0_255.0 as u32);
    Ok(s)
}
unsafe fn copy(s: &IMFSample) -> Result<Vec<u8>> {
    let b = s.ConvertToContiguousBuffer()?;
    let (mut p, mut n) = (std::ptr::null_mut(), 0);
    b.Lock(&mut p, None, Some(&mut n))?;
    let v = std::slice::from_raw_parts(p, n as usize).to_vec();
    b.Unlock()?;
    Ok(v)
}
fn yuv(s: &Shape, data: Vec<u8>) -> Option<Yuv> {
    // Some decoders pad the rows; the size of the buffer tells.
    let rows = if s.stride > 0 { (data.len() / s.stride * 2 / 3).max(s.rows) } else { return None };
    let rows = if data.len() >= s.stride * rows * 3 / 2 { rows } else { s.rows };
    (data.len() >= s.stride * rows * 3 / 2 && s.w > 0 && s.h > 0).then_some(Yuv { w: s.w, h: s.h, stride: s.stride, crop: s.crop, rows, data, bt709: s.bt709, full: s.full })
}

pub enum Out {
    Picture(i64, Yuv),
    Sound(i64, Block),
}

pub struct Decoder {
    t: IMFTransform,
    video: bool,
    /// Bytes of a NAL unit's length, and the parameter sets with start codes.
    nal: usize,
    sets: Vec<u8>,
    shape: Shape,
    sound: Sound,
    out: u32,
    own: bool,
}
impl Decoder {
    pub fn new(c: &Codec, size: (u32, u32), rate: u32, channels: u32) -> Option<Decoder> {
        // SAFETY: COM calls on objects created here.
        unsafe { Self::make(c, size, rate, channels).ok() }
    }
    unsafe fn make(c: &Codec, size: (u32, u32), rate: u32, channels: u32) -> Result<Decoder> {
        let video = matches!(c, Codec::H264(_));
        let t: IMFTransform = CoCreateInstance(if video { &H264 } else { &AAC }, None, CLSCTX_INPROC_SERVER)?;
        let ty = MFCreateMediaType()?;
        let (mut nal, mut sets) = (4, vec![]);
        match c {
            Codec::H264(a) => {
                ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
                ty.SetUINT64(&MF_MT_FRAME_SIZE, (size.0 as u64) << 32 | size.1 as u64)?;
                ty.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_MixedInterlaceOrProgressive.0 as u32)?;
                nal = (a.get(4).copied().unwrap_or(3) & 3) as usize + 1;
                sets = parameter_sets(a).unwrap_or_default();
            }
            Codec::Aac(a) => {
                ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                ty.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
                ty.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
                ty.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
                ty.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                ty.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
                ty.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0xfe)?;
                // HEAACWAVEINFO after its WAVEFORMATEX, then the AudioSpecificConfig.
                ty.SetBlob(&MF_MT_USER_DATA, &[&[0, 0, 0xfe, 0, 0, 0, 0, 0, 0, 0, 0, 0], &a[..]].concat())?;
            }
        }
        if video {
            // Frames come out as soon as their order is known, not when the decoder's store is full.
            let _ = t.GetAttributes().and_then(|a| a.SetUINT32(&CODECAPI_AVLowLatencyMode, 1));
        }
        t.SetInputType(0, &ty, 0)?;
        let mut d = Decoder { t, video, nal, sets, shape: Shape::default(), sound: Sound { rate, channels: channels as usize }, out: 0, own: true };
        d.output()?;
        d.t.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        d.t.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        Ok(d)
    }
    unsafe fn output(&mut self) -> Result<()> {
        let want = if self.video { MFVideoFormat_NV12 } else { MFAudioFormat_Float };
        for i in 0.. {
            let ty = self.t.GetOutputAvailableType(0, i)?;
            if ty.GetGUID(&MF_MT_SUBTYPE)? == want {
                self.t.SetOutputType(0, &ty, 0)?;
                if self.video {
                    self.shape = shape(&ty)?;
                } else {
                    self.sound = Sound { rate: ty.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?, channels: ty.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize };
                }
                break;
            }
        }
        let i = self.t.GetOutputStreamInfo(0)?;
        self.out = i.cbSize.max(4096);
        self.own = i.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 == 0;
        Ok(())
    }

    /// Decode one frame or packet; what comes out belongs to this or earlier ones.
    pub fn decode(&mut self, d: &[u8], pts: i64, dur: i64, key: bool, out: &mut Vec<Out>) {
        let data = if self.video { self.annex_b(d, key) } else { d.to_vec() };
        if data.is_empty() {
            return;
        }
        // SAFETY: as in `new`.
        let _ = unsafe {
            (|| -> Result<()> {
                let s = sample(&data)?;
                s.SetSampleTime(pts * 10)?;
                s.SetSampleDuration(dur * 10)?;
                for _ in 0..4 {
                    match self.t.ProcessInput(0, &s, 0) {
                        Err(e) if e.code() == MF_E_NOTACCEPTING => self.pull(out),
                        r => {
                            r?;
                            break;
                        }
                    }
                }
                self.pull(out);
                Ok(())
            })()
        };
    }
    /// Get the frames the decoder still holds back.
    pub fn finish(&mut self, out: &mut Vec<Out>) {
        // SAFETY: as in `new`.
        unsafe {
            let _ = self.t.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.t.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
            self.pull(out);
            let _ = self.t.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
        }
    }
    pub fn flush(&mut self) {
        // SAFETY: as in `new`.
        let _ = unsafe { self.t.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0) };
    }
    unsafe fn pull(&mut self, out: &mut Vec<Out>) {
        loop {
            let give = if self.own { (|| { let s = MFCreateSample()?; s.AddBuffer(&MFCreateMemoryBuffer(self.out)?)?; Result::Ok(s) })().ok() } else { None };
            let mut b = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(give), ..Default::default() }];
            let mut st = 0;
            let r = self.t.ProcessOutput(0, &mut b, &mut st);
            let [b] = b;
            drop(ManuallyDrop::into_inner(b.pEvents));
            let s = ManuallyDrop::into_inner(b.pSample);
            match r {
                Ok(()) => {}
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    if self.output().is_err() {
                        return;
                    }
                    continue;
                }
                Err(_) => return,
            }
            let Some(s) = s else { return };
            let at = s.GetSampleTime().unwrap_or(0) / 10;
            let Ok(d) = copy(&s) else { return };
            if self.video {
                if let Some(y) = yuv(&self.shape, d) {
                    out.push(Out::Picture(at, y));
                }
            } else {
                out.push(Out::Sound(at, Block { sound: self.sound, data: floats(&d) }));
            }
        }
    }
    /// Length-prefixed NAL units to start codes, with the parameter sets before key frames.
    fn annex_b(&self, d: &[u8], key: bool) -> Vec<u8> {
        let mut v = Vec::with_capacity(d.len() + self.sets.len() + 16);
        if key {
            v.extend_from_slice(&self.sets);
        }
        let mut i = 0;
        while i + self.nal <= d.len() {
            let n = d[i..i + self.nal].iter().fold(0usize, |a, b| a << 8 | *b as usize);
            i += self.nal;
            let Some(u) = d.get(i..i + n) else { break };
            v.extend_from_slice(&[0, 0, 0, 1]);
            v.extend_from_slice(u);
            i += n;
        }
        v
    }
}
fn floats(d: &[u8]) -> Vec<f32> {
    d.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}
unsafe fn sample(d: &[u8]) -> Result<IMFSample> {
    let s = MFCreateSample()?;
    let b = MFCreateMemoryBuffer(d.len() as u32)?;
    let mut p = std::ptr::null_mut();
    b.Lock(&mut p, None, None)?;
    std::ptr::copy_nonoverlapping(d.as_ptr(), p, d.len());
    b.Unlock()?;
    b.SetCurrentLength(d.len() as u32)?;
    s.AddBuffer(&b)?;
    Ok(s)
}
fn parameter_sets(a: &[u8]) -> Option<Vec<u8>> {
    let mut v = vec![];
    let mut i = 5;
    for mask in [31, 255] {
        let n = *a.get(i)? & mask;
        i += 1;
        for _ in 0..n {
            let l = u16::from_be_bytes([*a.get(i)?, *a.get(i + 1)?]) as usize;
            v.extend_from_slice(&[0, 0, 0, 1]);
            v.extend_from_slice(a.get(i + 2..i + 2 + l)?);
            i += 2 + l;
        }
    }
    Some(v)
}

/// A complete file of any kind the system can read.
pub struct Reader {
    r: IMFSourceReader,
    pub video: bool,
    pub audio: bool,
    pub size: (u32, u32),
    pub duration: Option<i64>,
    shape: Shape,
    sound: Sound,
}
const V: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const A: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
impl Reader {
    pub fn new(d: &[u8]) -> Option<Reader> {
        // SAFETY: COM calls on objects created here; the stream keeps its own copy of `d`.
        unsafe {
            let st = windows::Win32::UI::Shell::SHCreateMemStream(Some(d))?;
            let bs = MFCreateMFByteStreamOnStream(&st).ok()?;
            let r = MFCreateSourceReaderFromByteStream(&bs, None).ok()?;
            let _ = r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
            let ask = |i: u32, major: &GUID, sub: &GUID| -> Result<()> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                r.SetCurrentMediaType(i, None, &t)?;
                r.SetStreamSelection(i, true)
            };
            let video = ask(V, &MFMediaType_Video, &MFVideoFormat_NV12).is_ok();
            let audio = ask(A, &MFMediaType_Audio, &MFAudioFormat_Float).is_ok();
            if !video && !audio {
                return None;
            }
            let duration = r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).ok().and_then(|v| u64::try_from(&v).ok()).map(|v| v as i64 / 10);
            let mut x = Reader { r, video, audio, size: (0, 0), duration, shape: Shape::default(), sound: Sound { rate: 0, channels: 0 } };
            x.types();
            x.size = (x.shape.w as u32, x.shape.h as u32);
            Some(x)
        }
    }
    unsafe fn types(&mut self) {
        if let Some(s) = self.r.GetCurrentMediaType(V).ok().filter(|_| self.video).and_then(|t| shape(&t).ok()) {
            self.shape = s;
        }
        if let Some(t) = self.r.GetCurrentMediaType(A).ok().filter(|_| self.audio) {
            self.sound = Sound { rate: t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(48000), channels: t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2) as usize };
        }
    }
    /// The next frame or block of one stream; `None` at its end.
    pub fn next(&mut self, video: bool) -> Option<Out> {
        // SAFETY: as in `new`.
        unsafe {
            for _ in 0..64 {
                let (mut fl, mut at, mut s) = (0, 0, None);
                self.r.ReadSample(if video { V } else { A }, 0, None, Some(&mut fl), Some(&mut at), Some(&mut s)).ok()?;
                if fl & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    self.types();
                }
                if let Some(s) = s {
                    let d = copy(&s).ok()?;
                    return if video { yuv(&self.shape, d).map(|y| Out::Picture(at / 10, y)) } else { Some(Out::Sound(at / 10, Block { sound: self.sound, data: floats(&d) })) };
                }
                if fl & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
                    return None;
                }
            }
            None
        }
    }
    pub fn seek(&mut self, t: i64) {
        // SAFETY: as in `new`.
        let _ = unsafe { self.r.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(t * 10)) };
    }
}

/// The speaker: a shared-mode stream the system mixes and resamples.
pub struct Speaker {
    c: IAudioClient,
    r: IAudioRenderClient,
    pub sound: Sound,
    size: u32,
    running: bool,
}
impl Speaker {
    pub fn new(s: Sound) -> Option<Speaker> {
        // SAFETY: COM calls on objects created here.
        unsafe { Self::make(s).ok() }
    }
    unsafe fn make(s: Sound) -> Result<Speaker> {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let c: IAudioClient = e.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let ch = s.channels as u16;
        let f = WAVEFORMATEX { wFormatTag: 3, nChannels: ch, nSamplesPerSec: s.rate, nAvgBytesPerSec: s.rate * ch as u32 * 4, nBlockAlign: ch * 4, wBitsPerSample: 32, cbSize: 0 };
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, &f, None)?;
        let size = c.GetBufferSize()?;
        let r = c.GetService()?;
        Ok(Speaker { c, r, sound: s, size, running: false })
    }
    /// Frames written but not heard yet; `None` when the device is gone.
    pub fn pending(&self) -> Option<u32> {
        // SAFETY: as in `new`.
        unsafe { self.c.GetCurrentPadding().ok() }
    }
    pub fn room(&self) -> usize {
        self.pending().map_or(0, |p| self.size.saturating_sub(p) as usize)
    }
    /// Write whole frames; no more than `room`.
    pub fn write(&self, d: &[f32], gain: f32) {
        let n = d.len() / self.sound.channels;
        // SAFETY: the buffer has room for `n` frames of `channels` floats.
        unsafe {
            if n == 0 {
                return;
            }
            let Ok(p) = self.r.GetBuffer(n as u32) else { return };
            let out = std::slice::from_raw_parts_mut(p as *mut f32, n * self.sound.channels);
            for (o, i) in out.iter_mut().zip(d) {
                *o = i * gain;
            }
            let _ = self.r.ReleaseBuffer(n as u32, 0);
        }
    }
    pub fn run(&mut self, on: bool) {
        if self.running != on {
            self.running = on;
            // SAFETY: as in `new`.
            let _ = unsafe { if on { self.c.Start() } else { self.c.Stop() } };
        }
    }
    /// Drop what has not been heard.
    pub fn clear(&mut self) {
        self.run(false);
        // SAFETY: as in `new`.
        let _ = unsafe { self.c.Reset() };
    }
}
