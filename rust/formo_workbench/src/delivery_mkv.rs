// SPDX-License-Identifier: GPL-3.0-or-later
//! Finite, silent Motion JPEG track. One keyframe per cluster. Reserve
//! fixed-width cue positions before the first cluster, fill them at finish.
//! RFC 9559 sections 5, 10 and 12. No general purpose EBML reader.
use crate::viewport::CaptureFrame;
use image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
use std::io::{self, Seek, SeekFrom, Write};
use tempfile::NamedTempFile;

fn header(out: &mut Vec<u8>, id: u32, len: usize) {
    let skip = (id.leading_zeros() / 8) as usize;
    out.extend_from_slice(&id.to_be_bytes()[skip..]);
    // EBML sizes reserve the all-ones value for unknown length.
    let n = (1..=8)
        .find(|n| (len as u64) < (1u64 << (7 * n)) - 1)
        .unwrap();
    let size = (1u64 << (7 * n)) | len as u64;
    out.extend_from_slice(&size.to_be_bytes()[8 - n..]);
}

fn field(out: &mut Vec<u8>, id: u32, data: &[u8]) {
    header(out, id, data.len());
    out.extend_from_slice(data);
}

fn uint(out: &mut Vec<u8>, id: u32, value: u64) {
    let skip = (value.leading_zeros() / 8).min(7) as usize;
    field(out, id, &value.to_be_bytes()[skip..]);
}

fn timestamp(index: usize, fps: u32) -> u64 {
    (index as u64 * 1000 + u64::from(fps) / 2) / u64::from(fps)
}

fn cues(offsets: &[u64], fps: u32) -> Vec<u8> {
    let mut cues = Vec::new();
    for (i, offset) in offsets.iter().enumerate() {
        let mut pos = Vec::new();
        uint(&mut pos, 0xF7, 1);
        field(&mut pos, 0xF1, &offset.to_be_bytes());
        let mut point = Vec::new();
        uint(&mut point, 0xB3, timestamp(i, fps));
        field(&mut point, 0xB7, &pos);
        field(&mut cues, 0xBB, &point);
    }
    cues
}

pub(super) struct Movie {
    file: NamedTempFile,
    start: u64,
    index: u64,
    fps: u32,
    size: [u32; 2],
    count: usize,
    offsets: Vec<u64>,
}

impl Movie {
    pub(super) fn new(
        mut file: NamedTempFile,
        size: [u32; 2],
        fps: u32,
        count: usize,
    ) -> io::Result<Self> {
        if !matches!(fps, 24 | 25 | 30 | 60)
            || !(1..=36000).contains(&count)
            || size.iter().any(|&n| !(16..=4096).contains(&n))
            || size[0] * size[1] > 3840 * 2160
        {
            return Err(io::Error::other(
                "Invalid animation dimensions, duration or frame rate.",
            ));
        }
        let mut ebml = Vec::new();
        for (id, n) in [(0x4286, 1), (0x42F7, 1), (0x42F2, 4), (0x42F3, 8)] {
            uint(&mut ebml, id, n);
        }
        field(&mut ebml, 0x4282, b"matroska");
        uint(&mut ebml, 0x4287, 4);
        uint(&mut ebml, 0x4285, 2);
        let mut out = Vec::new();
        field(&mut out, 0x1A45DFA3, &ebml);
        out.extend_from_slice(&0x18538067u32.to_be_bytes());
        out.extend_from_slice(&[0; 8]);
        let start = out.len() as u64;
        let mut info = Vec::new();
        uint(&mut info, 0x2AD7B1, 1_000_000);
        field(
            &mut info,
            0x4489,
            &(count as f64 * 1000. / fps as f64).to_be_bytes(),
        );
        field(&mut info, 0x4D80, b"FORMO");
        field(&mut info, 0x5741, b"FORMO");
        field(&mut out, 0x1549A966, &info);
        let mut video = Vec::new();
        uint(&mut video, 0xB0, size[0].into());
        uint(&mut video, 0xBA, size[1].into());
        let mut track = Vec::new();
        uint(&mut track, 0xD7, 1);
        uint(&mut track, 0x73C5, 1);
        uint(&mut track, 0x83, 1);
        uint(&mut track, 0x9C, 0);
        uint(
            &mut track,
            0x23E383,
            (1_000_000_000 + fps as u64 / 2) / fps as u64,
        );
        field(&mut track, 0x86, b"V_MJPEG");
        field(&mut track, 0xE0, &video);
        let mut tracks = Vec::new();
        field(&mut tracks, 0xAE, &track);
        field(&mut out, 0x1654AE6B, &tracks);
        let table = cues(&vec![0; count], fps);
        header(&mut out, 0x1C53BB6B, table.len());
        let index = out.len() as u64;
        file.write_all(&out)?;
        file.seek(SeekFrom::Start(index + table.len() as u64))?;
        Ok(Self {
            file,
            start,
            index,
            fps,
            size,
            count,
            offsets: Vec::with_capacity(count),
        })
    }

    pub(super) fn push(&mut self, frame: CaptureFrame) -> io::Result<()> {
        let i = self.offsets.len();
        let [w, h] = self.size;
        if frame.size != self.size || frame.rgba.len() != (w * h * 4) as usize || i >= self.count {
            return Err(io::Error::other("Unexpected frame."));
        }
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for px in frame.rgba.chunks_exact(4) {
            rgb.extend_from_slice(&px[..3]);
        }
        // Track one, relative time zero, independently decodable, no lacing.
        let mut block = vec![0x81, 0, 0, 0x80];
        JpegEncoder::new_with_quality(&mut block, 94)
            .encode(&rgb, w, h, ExtendedColorType::Rgb8)
            .map_err(io::Error::other)?;
        let mut prefix = Vec::new();
        uint(&mut prefix, 0xE7, timestamp(i, self.fps));
        header(&mut prefix, 0xA3, block.len());
        let mut cluster = Vec::new();
        header(&mut cluster, 0x1F43B675, prefix.len() + block.len());
        self.offsets.push(self.file.stream_position()? - self.start);
        self.file.write_all(&cluster)?;
        self.file.write_all(&prefix)?;
        self.file.write_all(&block)
    }

    pub(super) fn finish(mut self) -> io::Result<NamedTempFile> {
        if self.offsets.len() != self.count {
            return Err(io::Error::other("Incomplete scene video."));
        }
        let length = self.file.stream_position()? - self.start;
        self.file.seek(SeekFrom::Start(self.start - 8))?;
        self.file
            .write_all(&((1u64 << 56) | length).to_be_bytes())?;
        self.file.seek(SeekFrom::Start(self.index))?;
        self.file.write_all(&cues(&self.offsets, self.fps))?;
        self.file.flush()?;
        Ok(self.file)
    }
}

#[test]
fn scene_sequence_mkv_checks_input_timing_and_incomplete_output() {
    let frame = |c| CaptureFrame {
        size: [64, 32],
        rgba: [c, 32, 120, 255].repeat(64 * 32),
    };
    for fps in [24, 25, 30, 60] {
        let dir = tempfile::tempdir_in(
            std::env::var_os("FORMO_QA_MOVIES")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(std::env::temp_dir),
        )
        .unwrap();
        let file = || NamedTempFile::new_in(dir.path()).unwrap();
        assert!(
            Movie::new(file(), [64, 32], fps, 2)
                .unwrap()
                .finish()
                .is_err()
        );
        assert!(Movie::new(file(), [64, 32], fps, 36001).is_err());
        let mut movie = Movie::new(file(), [64, 32], fps, 61).unwrap();
        for i in 0..=60 {
            movie.push(frame(i * 4)).unwrap();
        }
        assert!(movie.push(frame(5)).is_err());
        let result = movie.finish().unwrap();
        let bytes = std::fs::read(result.path()).unwrap();
        assert_eq!(
            bytes
                .windows(4)
                .filter(|w| *w == [0x1f, 0x43, 0xb6, 0x75])
                .count(),
            61
        );
        #[cfg(feature = "qa-benchmark")]
        if let Some(path) = std::env::var_os("FORMO_QA_MOVIES") {
            result
                .persist_noclobber(std::path::PathBuf::from(path).join(format!("motion-{fps}.mkv")))
                .unwrap();
        }
    }
}
