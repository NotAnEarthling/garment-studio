//! Videoausgabe als MP4 (H.264): Bilder werden einzeln kodiert und gleich in die Datei
//! geschrieben, auch lange 4K-Videos brauchen also wenig Speicher.

use image::RgbaImage;
use openh264::OpenH264API;
use openh264::encoder::{BitRate, Complexity, Encoder, EncoderConfig, FrameRate};
use openh264::formats::{RgbaSliceU8, YUVBuffer};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

/// Zeitbasis der MP4-Spur (Ticks je Sekunde).
const TIMESCALE: u32 = 90_000;

pub struct Mp4Video {
    encoder: Encoder,
    writer: Option<mp4::Mp4Writer<BufWriter<File>>>,
    file: Option<BufWriter<File>>,
    size: [u32; 2],
    frame_ticks: u32,
    frames: u64,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// NAL-Einheiten eines Annex-B-Datenstroms (ohne Startcodes).
fn nal_units(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            starts.push((i, i + 3));
            i += 3;
        } else if i + 4 <= data.len()
            && data[i] == 0
            && data[i + 1] == 0
            && data[i + 2] == 0
            && data[i + 3] == 1
        {
            starts.push((i, i + 4));
            i += 4;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::new();
    for (k, &(_, begin)) in starts.iter().enumerate() {
        let end = starts.get(k + 1).map_or(data.len(), |s| s.0);
        if end > begin {
            out.push(&data[begin..end]);
        }
    }
    out
}

impl Mp4Video {
    /// Neue Videodatei; Breite und Höhe werden auf gerade Zahlen abgerundet.
    pub fn create(path: &Path, size: [u32; 2], fps: u32) -> Result<Self, String> {
        let size = [size[0] & !1, size[1] & !1];
        if size[0] < 16 || size[1] < 16 {
            return Err("Video zu klein".into());
        }
        let fps = fps.clamp(1, 120);
        // etwa 0,25 Bit je Bildpunkt und Bild: Full HD mit 30 Bildern ≈ 15 MBit/s. Mit weniger
        // und der Hintergrunderkennung des Kodierers blieben beim Drehen hautfarbene Punkte
        // im glatten Hintergrund stehen.
        let bps = (size[0] as f64 * size[1] as f64 * fps as f64 * 0.25).clamp(1e6, 80e6) as u32;
        let config = EncoderConfig::new()
            .bitrate(BitRate::from_bps(bps))
            .max_frame_rate(FrameRate::from_hz(fps as f32))
            .complexity(Complexity::High)
            .background_detection(false);
        let encoder = Encoder::with_api_config(OpenH264API::from_source(), config).map_err(err)?;
        let file = BufWriter::new(File::create(path).map_err(err)?);
        Ok(Self {
            encoder,
            writer: None,
            file: Some(file),
            size,
            frame_ticks: TIMESCALE / fps,
            frames: 0,
        })
    }

    /// Ein Bild anhängen (wird bei Bedarf auf die Videogröße beschnitten).
    pub fn push(&mut self, img: &RgbaImage) -> Result<(), String> {
        let [w, h] = self.size;
        let owned;
        let img = if img.width() != w || img.height() != h {
            owned = image::imageops::crop_imm(img, 0, 0, w.min(img.width()), h.min(img.height()))
                .to_image();
            if owned.width() != w || owned.height() != h {
                return Err("Bildgröße passt nicht zum Video".into());
            }
            &owned
        } else {
            img
        };
        let yuv =
            YUVBuffer::from_rgb_source(RgbaSliceU8::new(img.as_raw(), (w as usize, h as usize)));
        let stream = self.encoder.encode(&yuv).map_err(err)?.to_vec();
        let mut sps = None;
        let mut pps = None;
        let mut sample = Vec::new();
        let mut sync = false;
        for nal in nal_units(&stream) {
            match nal[0] & 0x1f {
                7 => sps = Some(nal.to_vec()),
                8 => pps = Some(nal.to_vec()),
                t => {
                    sync |= t == 5;
                    sample.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                    sample.extend_from_slice(nal);
                }
            }
        }
        if self.writer.is_none() {
            let (Some(sps), Some(pps)) = (sps, pps) else {
                return Err("Kodierer lieferte keine Parameter (SPS/PPS)".into());
            };
            let file = self.file.take().expect("Datei offen");
            let mut writer = mp4::Mp4Writer::write_start(
                file,
                &mp4::Mp4Config {
                    major_brand: str::parse("isom").map_err(err)?,
                    minor_version: 512,
                    compatible_brands: vec![
                        str::parse("isom").map_err(err)?,
                        str::parse("iso2").map_err(err)?,
                        str::parse("avc1").map_err(err)?,
                        str::parse("mp41").map_err(err)?,
                    ],
                    timescale: TIMESCALE,
                },
            )
            .map_err(err)?;
            writer
                .add_track(&mp4::TrackConfig {
                    track_type: mp4::TrackType::Video,
                    timescale: TIMESCALE,
                    language: "und".into(),
                    media_conf: mp4::MediaConfig::AvcConfig(mp4::AvcConfig {
                        width: w as u16,
                        height: h as u16,
                        seq_param_set: sps,
                        pic_param_set: pps,
                    }),
                })
                .map_err(err)?;
            self.writer = Some(writer);
        }
        if sample.is_empty() {
            // übersprungenes Bild: nichts zu schreiben
            return Ok(());
        }
        let writer = self.writer.as_mut().expect("Spur angelegt");
        writer
            .write_sample(
                1,
                &mp4::Mp4Sample {
                    start_time: self.frames * self.frame_ticks as u64,
                    duration: self.frame_ticks,
                    rendering_offset: 0,
                    is_sync: sync,
                    bytes: bytes::Bytes::from(sample),
                },
            )
            .map_err(err)?;
        self.frames += 1;
        Ok(())
    }

    /// Video abschließen; liefert die Zahl der Bilder.
    pub fn finish(mut self) -> Result<u64, String> {
        if let Some(w) = self.writer.as_mut() {
            w.write_end().map_err(err)?;
        }
        Ok(self.frames)
    }

    /// Videogröße (gerade Zahlen).
    pub fn size(&self) -> [u32; 2] {
        self.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schreibt_abspielbares_mp4() {
        let dir = std::env::temp_dir().join(format!("gs-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.mp4");
        let mut v = Mp4Video::create(&path, [161, 120], 30).unwrap();
        assert_eq!(v.size(), [160, 120]);
        for k in 0..12u32 {
            let img = RgbaImage::from_fn(161, 120, |x, y| {
                image::Rgba([((x + k * 10) % 255) as u8, (y * 2) as u8, 128, 255])
            });
            v.push(&img).unwrap();
        }
        assert_eq!(v.finish().unwrap(), 12);
        // zurücklesen: eine Videospur mit 12 Bildern
        let f = File::open(&path).unwrap();
        let size = f.metadata().unwrap().len();
        let r = mp4::Mp4Reader::read_header(std::io::BufReader::new(f), size).unwrap();
        let track = r.tracks().values().next().unwrap();
        assert_eq!(track.sample_count(), 12);
        assert_eq!(track.width(), 160);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
