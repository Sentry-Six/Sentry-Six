//! The player, preview and export all use the same decoder selection.
//! Keep OS acceleration when possible. If the platform cannot open a
//! converted clip, the bundled decoder also works offline and in a sandbox.
use super::{native, software, Plane};
use crate::mp4::{Codec, VideoTrack};
use anyhow::{Context, Result};

enum Backend {
    Native(native::Decoder),
    BuiltIn(Box<software::Decoder>),
}

pub struct Decoder {
    backend: Backend,
    // Some native plugins negotiate the media type on the first sample.
    // Never switch decoders in the middle of a group of pictures.
    first: Option<software::Config>,
    #[cfg(windows)]
    extension: Option<crate::codec_setup::Extension>,
}

impl Decoder {
    pub fn new(track: &VideoTrack) -> Result<Self> {
        Self::with_native(track, native::Decoder::new(track))
    }

    pub(super) fn with_native(track: &VideoTrack, result: Result<native::Decoder>) -> Result<Self> {
        let fallback = match track.codec {
            Codec::H264 => None,
            _ if cfg!(target_os = "linux") && std::env::var_os("SENTRY_STUDIO_GST_DECODER").is_some() => None,
            _ => Some(software::Config::new(track)),
        };
        #[cfg(windows)]
        let mut extension = None;
        let (backend, first) = match result {
            Ok(native) => (Backend::Native(native), fallback),
            Err(error) => {
                let Some(config) = fallback else { return Err(error) };
                #[cfg(windows)]
                {
                    extension = error.downcast_ref().copied();
                }
                let decoder = software::Decoder::new(config).with_context(|| error)?;
                (Backend::BuiltIn(Box::new(decoder)), None)
            }
        };
        Ok(Self {
            backend,
            first,
            #[cfg(windows)]
            extension,
        })
    }

    #[cfg(windows)]
    pub fn missing_extension(&self) -> Option<crate::codec_setup::Extension> {
        self.extension
    }

    pub fn decode(&mut self, data: &[u8]) -> Result<Option<Frame>> {
        self.submit(data, None)
    }

    pub fn decode_at(&mut self, data: &[u8], pts: f64) -> Result<Option<Frame>> {
        self.submit(data, Some(pts))
    }

    fn submit(&mut self, data: &[u8], pts: Option<f64>) -> Result<Option<Frame>> {
        let result = match &mut self.backend {
            Backend::BuiltIn(decoder) => return decoder.decode(data, pts).map(|picture| picture.map(Frame::BuiltIn)),
            Backend::Native(decoder) => match pts {
                Some(t) => decoder.decode_at(data, t),
                None => decoder.decode(data),
            },
        };
        match (result, self.first.take()) {
            (Ok(frame), _) => Ok(frame.map(Frame::Native)),
            (Err(e), None) => Err(e),
            (Err(e), Some(config)) => {
                let mut software = software::Decoder::new(config)?;
                let picture = software.decode(data, pts).with_context(|| e)?;
                self.backend = Backend::BuiltIn(Box::new(software));
                Ok(picture.map(Frame::BuiltIn))
            }
        }
    }

    pub fn reset(&mut self) {
        match &mut self.backend {
            Backend::Native(decoder) => decoder.reset(),
            Backend::BuiltIn(decoder) => decoder.reset(),
        }
    }

    pub fn drain(&mut self) -> Vec<Frame> {
        match &mut self.backend {
            Backend::Native(decoder) => decoder.drain().into_iter().map(Frame::Native).collect(),
            Backend::BuiltIn(decoder) => decoder.drain().into_iter().map(Frame::BuiltIn).collect(),
        }
    }
}

pub enum Frame {
    Native(native::Frame),
    BuiltIn(software::Picture),
}

#[cfg(all(test, windows))]
impl Default for Frame {
    fn default() -> Self {
        Self::Native(native::Frame::default())
    }
}

impl Frame {
    pub fn width(&self) -> u32 {
        match self {
            Self::Native(frame) => frame.width(),
            Self::BuiltIn(frame) => frame.width,
        }
    }

    pub fn height(&self) -> u32 {
        match self {
            Self::Native(frame) => frame.height(),
            Self::BuiltIn(frame) => frame.height,
        }
    }

    pub fn pts(&self) -> Option<f64> {
        match self {
            Self::Native(frame) => frame.pts(),
            Self::BuiltIn(frame) => frame.pts,
        }
    }

    pub fn with_planes<R>(&self, f: impl FnOnce(Plane<'_>, Plane<'_>) -> R) -> Option<R> {
        match self {
            Self::Native(frame) => frame.with_planes(f),
            Self::BuiltIn(frame) => Some(frame.with_planes(f)),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn pixel_buffer(&self) -> Option<&objc2_core_video::CVPixelBuffer> {
        match self {
            Self::Native(frame) => Some(frame.pixel_buffer()),
            Self::BuiltIn(_) => None, // Metal's normal NV12 upload path.
        }
    }
}
