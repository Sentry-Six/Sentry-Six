//! In-process HEVC and AV1 playback when the OS decoder isn't available.
//! No external executables or plugins, including for the Mac App Store build.

use super::{half_nv12, Plane, MAX_OUTPUT_WIDTH};
use crate::mp4::{Codec, VideoTrack};
use anyhow::{bail, ensure, Context, Result};
use rust_h265::{self as hevc, PixelData};
use rusty_av1d::{
    self as av1,
    PlanarImageComponent::{U, V, Y},
    Rav1dError::TryAgain,
};
use std::collections::VecDeque;

const MAX_PIXELS: u32 = 35_651_584; // HEVC level 6, including 8K
const MAX_PENDING: usize = 32;

pub struct Config {
    codec: Codec,
    length: usize,
    sets: Vec<u8>,
}

impl Config {
    pub fn new(track: &VideoTrack) -> Self {
        Self { codec: track.codec, length: track.nal_length_size as usize, sets: super::parameter_sets(track) }
    }
}

enum Engine {
    Hevc(Box<hevc::Decoder>),
    Av1(Option<av1::Decoder>),
}

fn hevc_decoder() -> Box<hevc::Decoder> {
    // Each camera already has its own worker. Decode in input order so
    // each picture keeps its MP4 presentation time, even with B-frames.
    Box::new(hevc::Decoder::new())
}

fn av1_decoder() -> Result<av1::Decoder> {
    let mut settings = av1::Settings::new();
    settings.set_n_threads(1);
    settings.set_max_frame_delay(1);
    settings.set_frame_size_limit(MAX_PIXELS);
    settings.set_all_layers(false);
    Ok(av1::Decoder::with_settings(&settings)?)
}

pub struct Decoder {
    config: Config,
    engine: Engine,
    timestamps: VecDeque<Option<f64>>,
    ready: VecDeque<Picture>,
}

impl Decoder {
    pub fn new(config: Config) -> Result<Self> {
        let engine = match config.codec {
            Codec::H264 => bail!("no built-in H.264 decoder"),
            Codec::H265 => Engine::Hevc(hevc_decoder()),
            Codec::Av1 => Engine::Av1(Some(av1_decoder()?)),
        };
        log::info!("video decoding: built-in {:?} (CPU)", config.codec);
        crate::applog::set_decoder(format!("CPU (built-in {:?})", config.codec));
        Ok(Self { config, engine, timestamps: VecDeque::new(), ready: VecDeque::new() })
    }

    pub fn reset(&mut self) {
        self.timestamps.clear();
        self.ready.clear();
        match &mut self.engine {
            Engine::Hevc(decoder) => *decoder = hevc_decoder(),
            Engine::Av1(decoder) => *decoder = None,
        }
    }

    pub fn decode(&mut self, data: &[u8], pts: Option<f64>) -> Result<Option<Picture>> {
        ensure!(!data.is_empty(), "empty video sample");
        match &mut self.engine {
            Engine::Hevc(decoder) => {
                let bytes = super::annex_b(data, self.config.length, Codec::H265, &self.config.sets)?;
                ensure!(self.timestamps.len() < MAX_PENDING, "HEVC decoder is not producing pictures");
                self.timestamps.push_back(pts);
                for nal in hevc::parse_annex_b(&bytes) {
                    if let Some(frame) = decoder.decode_nal(&nal)? {
                        let time = self.timestamps.pop_front().context("unexpected extra HEVC picture")?;
                        self.ready.push_back(Picture::hevc(frame, time)?);
                    }
                }
            }
            Engine::Av1(slot) => {
                // Keep the decoder only after consuming all input. If a
                // damaged packet fails while partially consumed, send_data
                // must never see a second packet on that same instance.
                let mut decoder = match slot.take() {
                    Some(decoder) => decoder,
                    None => av1_decoder()?,
                };
                // A temporal unit can include invisible reference frames.
                // Pass the MP4 timestamp through the decoder itself.
                let timestamp = pts.map(|v| (v * 1e9).round() as i64);
                let mut sent = decoder.send_data(data.into(), None, timestamp, None);
                while matches!(sent, Err(TryAgain)) {
                    ensure!(self.ready.len() < MAX_PENDING, "too many AV1 pictures in a sample");
                    self.ready.push_back(Picture::av1(decoder.get_picture()?)?);
                    sent = decoder.send_pending_data();
                }
                sent?;
                match decoder.get_picture() {
                    Ok(frame) => self.ready.push_back(Picture::av1(frame)?),
                    Err(TryAgain) => {}
                    Err(e) => return Err(e.into()),
                }
                *slot = Some(decoder);
            }
        }
        Ok(self.ready.pop_front())
    }

    pub fn drain(&mut self) -> Vec<Picture> {
        let mut frames: Vec<_> = self.ready.drain(..).collect();
        loop {
            let result = match &mut self.engine {
                Engine::Hevc(decoder) => {
                    let Some(frame) = decoder.flush() else { break };
                    Picture::hevc(frame, self.timestamps.pop_front().flatten())
                }
                Engine::Av1(None) => break,
                Engine::Av1(Some(decoder)) => match decoder.get_picture() {
                    Ok(frame) => Picture::av1(frame),
                    Err(TryAgain) => break,
                    Err(e) => Err(e.into()),
                },
            };
            match result {
                Ok(frame) => frames.push(frame),
                Err(e) => {
                    log::warn!("built-in video decoder drain: {e:#}");
                    break;
                }
            }
        }
        frames
    }
}

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pts: Option<f64>,
    data: Vec<u8>,
}

impl Picture {
    fn hevc(frame: hevc::Frame, pts: Option<f64>) -> Result<Self> {
        ensure!(frame.chroma_format_idc == 1, "built-in HEVC playback requires 4:2:0 video");
        fn plane(plane: &PixelData, width: u32) -> (&[u8], usize) {
            match plane {
                PixelData::U8(data) => (data, width as usize),
                PixelData::U16(data) => (bytemuck::cast_slice(data), 2 * width as usize),
            }
        }
        let w = frame.width;
        let planes = [plane(&frame.y, w), plane(&frame.u, w.div_ceil(2)), plane(&frame.v, w.div_ceil(2))];
        Self::pack(w, frame.height, frame.bit_depth, planes, pts)
    }

    fn av1(frame: av1::Picture) -> Result<Self> {
        ensure!(frame.pixel_layout() == av1::PixelLayout::I420, "built-in AV1 playback requires 4:2:0 video");
        let depth = frame.bits_per_component().context("invalid AV1 bit depth")?.0;
        let planes = [Y, U, V].map(|c| (frame.plane(c), frame.stride(c) as usize));
        let pts = frame.timestamp().map(|ts| ts as f64 / 1e9);
        Self::pack(frame.width(), frame.height(), depth, planes, pts)
    }

    /// Planar Y/U/V to the NV12 expected by playback and export. Preserve
    /// per-plane byte strides and scale high bit depth samples to eight bits.
    fn pack(width: u32, height: u32, depth: u8, planes: [(&[u8], usize); 3], pts: Option<f64>) -> Result<Self> {
        let (w, h) = ((width & !1) as usize, (height & !1) as usize);
        ensure!(w >= 2 && h >= 2 && w * h <= MAX_PIXELS as usize, "invalid video dimensions");
        ensure!(matches!(depth, 8 | 10 | 12), "unsupported video bit depth");
        let bytes = if depth == 8 { 1 } else { 2 };
        let mut data = vec![0; w * h * 3 / 2];
        for (i, (src, stride)) in planes.into_iter().enumerate() {
            let (cols, rows, offset, step) = if i == 0 { (w, h, 0, 1) } else { (w / 2, h / 2, w * h + i - 1, 2) };
            ensure!(stride >= cols * bytes && src.len() >= stride * (rows - 1) + cols * bytes, "truncated video plane");
            for y in 0..rows {
                let row = &src[y * stride..][..cols * bytes];
                let dst = &mut data[offset + y * w..];
                if depth == 8 && step == 1 {
                    dst[..w].copy_from_slice(row);
                } else if depth == 8 {
                    for x in 0..cols {
                        dst[2 * x] = row[x];
                    }
                } else {
                    for (x, pixel) in row.chunks_exact(2).enumerate() {
                        dst[x * step] = (u16::from_ne_bytes([pixel[0], pixel[1]]) >> (depth - 8)) as u8;
                    }
                }
            }
        }
        let (mut width, mut height) = (w as u32, h as u32);
        while width > MAX_OUTPUT_WIDTH {
            ensure!(height >= 4, "video height too small to downscale");
            (data, width, height) = half_nv12(&data, width as usize, height as usize);
        }
        Ok(Self { width, height, data, pts })
    }

    pub fn with_planes<R>(&self, f: impl FnOnce(Plane<'_>, Plane<'_>) -> R) -> R {
        let stride = self.width as usize;
        let (y, uv) = self.data.split_at(stride * self.height as usize);
        f(
            Plane { data: y, stride, width: self.width, height: self.height },
            Plane { data: uv, stride, width: self.width / 2, height: self.height / 2 },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planar_samples_become_nv12_without_row_padding() -> Result<()> {
        let y = [0, 1, 2, 3, 255, 4, 5, 6, 7, 255];
        let picture = Picture::pack(4, 2, 8, [(&y, 5), (&[8, 10, 255], 3), (&[9, 11], 2)], Some(1.5))?;
        assert_eq!(picture.data, (0..12).collect::<Vec<_>>());
        assert_eq!(picture.pts, Some(1.5));
        let wide = [0u16, 64, 940, 1023];
        let row = bytemuck::cast_slice(&wide);
        let picture = Picture::pack(2, 2, 10, [(row, 4), (&row[2..], 2), (&row[4..], 2)], None)?;
        assert_eq!(picture.data, [0, 16, 235, 255, 16, 235]);
        assert!(Picture::pack(4, 2, 8, [(&y, 5), (&[8], 2), (&[9, 11], 2)], None).is_err());
        Ok(())
    }

    /// Compare presentation timestamps before and after a seek. When an
    /// independent NV12 reference is supplied, compare every displayed pixel.
    #[test]
    #[ignore = "set SENTRY_DECODE_CLIP to an HEVC or AV1 MP4"]
    fn builtin_playback() -> Result<()> {
        use std::fs::File;
        use std::io::{Read, Seek, SeekFrom};
        let file = File::open(std::env::var_os("SENTRY_DECODE_CLIP").unwrap())?;
        let track = crate::mp4::read_video_track(&file)?;
        let mut reader = crate::reader::WindowReader::new(file)?;
        #[cfg(windows)]
        let missing = match track.codec {
            Codec::H265 => crate::codec_setup::Extension::Hevc,
            Codec::Av1 => crate::codec_setup::Extension::Av1,
            Codec::H264 => bail!("expected HEVC or AV1"),
        };
        #[cfg(windows)]
        let error = missing.into();
        #[cfg(not(windows))]
        let error = anyhow::anyhow!("no native decoder");
        let mut decoder = crate::decode::Decoder::with_native(&track, Err(error))?;
        #[cfg(windows)]
        assert_eq!(decoder.missing_extension(), Some(missing));
        let mut reference = std::env::var_os("SENTRY_DECODE_REFERENCE").map(File::open).transpose()?;
        let mut times: Vec<_> = track.samples.iter().map(|s| s.pts).collect();
        times.sort_unstable();
        let mut expected = Vec::new();
        for start in [0, track.sync_at_or_before(track.samples.len() / 2)] {
            decoder.reset();
            let mut actual = Vec::new();
            let mut max_difference = 0;
            let mut record = |picture: crate::decode::Frame| -> Result<()> {
                let crate::decode::Frame::BuiltIn(picture) = picture else { bail!("expected built-in decoder") };
                let pts = (picture.pts.unwrap() * track.timescale as f64).round() as i64;
                actual.push(pts);
                assert_eq!((picture.width, picture.height), (track.width, track.height));
                if let Some(file) = reference.as_mut() {
                    let index = times.binary_search(&pts).unwrap();
                    expected.resize(picture.data.len(), 0);
                    file.seek(SeekFrom::Start((index * expected.len()) as u64))?;
                    file.read_exact(&mut expected)?;
                    for (x, y) in picture.data.iter().zip(&expected) {
                        max_difference = max_difference.max(x.abs_diff(*y));
                    }
                }
                Ok(())
            };
            for (i, s) in track.samples.iter().enumerate().skip(start) {
                let bytes = reader.read(s.offset, s.size as usize)?;
                if let Some(picture) = decoder.decode_at(bytes, track.pts_secs(i))? {
                    record(picture)?;
                }
            }
            for frame in decoder.drain() {
                record(frame)?;
            }
            let mut wanted: Vec<_> = track.samples[start..].iter().map(|s| s.pts).collect();
            actual.sort_unstable();
            wanted.sort_unstable();
            eprintln!("{:?} built-in start={start} decoded={}/{} max_delta={max_difference}", track.codec, actual.len(), wanted.len());
            assert_eq!(actual, wanted);
            assert!(max_difference <= 1, "more than one level of rounding difference");
        }
        Ok(())
    }
}
