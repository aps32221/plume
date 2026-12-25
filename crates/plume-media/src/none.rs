//! Systems without a decoder yet: nothing plays, and pages are told so.
use crate::mp4::Codec;
use crate::{Block, Sound, Yuv};
pub struct Session;
impl Session {
    pub fn new() -> Option<Session> {
        None
    }
}
pub fn has_h264() -> bool {
    false
}
pub fn has_aac() -> bool {
    false
}
#[allow(dead_code)]
pub enum Out {
    Picture(i64, Yuv),
    Sound(i64, Block),
}
pub struct Decoder;
impl Decoder {
    pub fn new(_: &Codec, _: (u32, u32), _: u32, _: u32) -> Option<Decoder> {
        None
    }
    pub fn decode(&mut self, _: &[u8], _: i64, _: i64, _: bool, _: &mut Vec<Out>) {}
    pub fn finish(&mut self, _: &mut Vec<Out>) {}
    pub fn flush(&mut self) {}
}
pub struct Reader {
    pub video: bool,
    pub audio: bool,
    pub size: (u32, u32),
    pub duration: Option<i64>,
}
impl Reader {
    pub fn new(_: &[u8]) -> Option<Reader> {
        None
    }
    pub fn next(&mut self, _: bool) -> Option<Out> {
        None
    }
    pub fn seek(&mut self, _: i64) {}
}
pub struct Speaker {
    pub sound: Sound,
}
impl Speaker {
    pub fn new(_: Sound) -> Option<Speaker> {
        None
    }
    pub fn pending(&self) -> Option<u32> {
        None
    }
    pub fn room(&self) -> usize {
        0
    }
    pub fn write(&self, _: &[f32], _: f32) {}
    pub fn run(&mut self, _: bool) {}
    pub fn clear(&mut self) {}
}
