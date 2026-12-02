//! The side information after the first frame header: the Xing/Info, LAME and Xtra tags.

use super::Parser;
use super::header::Header;
use crate::core::probe::{PErr, PResult, Tok, latin1, u32be};

impl Parser<'_> {
    pub(super) fn skip_side_information(&mut self, t: &mut Tok) -> PResult<()> {
        let Some(len) = self
            .audio_frame_header
            .as_ref()
            .and_then(Header::side_info_length)
        else {
            return Ok(());
        };
        t.read(len)?;
        self.offset += len as i64;
        self.read_xtra_info_header(t)
    }

    fn read_xtra_info_header(&mut self, t: &mut Tok) -> PResult<()> {
        let tag = latin1(t.read(4)?);
        self.offset += 4;
        match tag.as_str() {
            "Info" => {
                self.c.format.codec_profile = Some("CBR".into());
                return self.read_xing_info_header(t).map(|_| ());
            }
            "Xing" => {
                if let Some(scale) = self.read_xing_info_header(t)? {
                    self.c.format.codec_profile =
                        Some(format!("V{}", ((100.0 - scale) / 10.0).floor()));
                }
                return Ok(());
            }
            "Xtra" => {}
            "LAME" => {
                t.read(6)?;
                if self.frame_size >= self.offset + 6 {
                    self.offset += 6;
                    return self.skip_frame_data(t, self.frame_size - self.offset);
                }
            }
            _ => {}
        }
        let left = self.frame_size - self.offset;
        if left >= 0 {
            self.skip_frame_data(t, left)?;
        }
        Ok(())
    }

    /// `readXingInfoHeader`: the VBR scale, if the tag has one.
    fn read_xing_info_header(&mut self, t: &mut Tok) -> PResult<Option<f64>> {
        let start = t.pos;
        let flags = u32be(t.read(4)?, 0);
        let num_frames = if flags & 1 != 0 {
            Some(f64::from(u32be(t.read(4)?, 0)))
        } else {
            None
        };
        let stream_size = if flags & 2 != 0 {
            Some(u32be(t.read(4)?, 0))
        } else {
            None
        };
        if flags & 4 != 0 {
            t.read(100)?;
        }
        let vbr_scale = if flags & 8 != 0 {
            Some(f64::from(u32be(t.read(4)?, 0)))
        } else {
            None
        };
        if t.peek(4)? == b"LAME" {
            t.ignore(4);
            let version = latin1(t.read(5)?);
            if lame_extended(&version) {
                let ext = t.read(27)?;
                self.c
                    .format
                    .set("duration", f64::from(u32be(ext, 20)) / 1000.0);
            }
        }
        self.offset += (t.pos - start) as i64;
        if stream_size.is_some_and(|s| s != 0)
            && let (Some(h), Some(n)) = (&self.audio_frame_header, num_frames)
        {
            match h.sampling_rate {
                Some(sr) => self
                    .c
                    .format
                    .set("duration", n * h.samples_per_frame() / sr),
                None => self.c.format.unset("duration"),
            }
            return Ok(vbr_scale);
        }
        self.skip_frame_data(t, self.frame_size - self.offset)?;
        Ok(vbr_scale)
    }

    fn skip_frame_data(&mut self, t: &mut Tok, left: i64) -> PResult<()> {
        if left < 0 {
            return Err(PErr::Msg("frame-data-left cannot be negative".into()));
        }
        t.ignore(left as usize);
        Ok(())
    }
}

/// `version.match(/\d+.\d+/g)` then major >= 3 && minor >= 90.
fn lame_extended(version: &str) -> bool {
    let b = version.as_bytes();
    for start in 0..b.len() {
        let mut i = start;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start || i + 1 >= b.len() {
            continue;
        }
        let dot = i;
        let mut j = dot + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j == dot + 1 {
            continue;
        }
        let major: u32 = version[start..dot].parse().unwrap_or(0);
        let minor: u32 = version[dot + 1..j].parse().unwrap_or(0);
        return major >= 3 && minor >= 90;
    }
    false
}
