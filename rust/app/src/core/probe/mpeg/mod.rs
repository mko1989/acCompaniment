//! `MpegParser` (MP3 and ADTS AAC), music-metadata 11.16.1 `lib/mpeg/MpegParser.js`.

mod header;
mod xing;

use super::tags::{self, Collector};
use super::{PErr, PResult, Tok};
use crate::js;
use header::{Header, bits, parse_header};

const MAX_PEEK: usize = 1024;

struct Parser<'c> {
    c: &'c mut Collector,
    duration_opt: bool,
    frame_count: i64,
    sync_frame_count: i64,
    total_data_length: f64,
    bitrates: Vec<f64>,
    offset: i64,
    frame_size: i64,
    calculate_eof_duration: bool,
    samples_per_frame: Option<f64>,
    frame_header: [u8; 4],
    mpeg_offset: Option<usize>,
    audio_frame_header: Option<Header>,
    peek_buf: [u8; MAX_PEEK],
}

pub fn parse(t: &mut Tok, c: &mut Collector, duration: bool, _ape: bool) -> PResult<()> {
    let mut p = Parser {
        c,
        duration_opt: duration,
        frame_count: 0,
        sync_frame_count: -1,
        total_data_length: 0.0,
        bitrates: Vec::new(),
        offset: 0,
        frame_size: 0,
        calculate_eof_duration: false,
        samples_per_frame: None,
        frame_header: [0; 4],
        mpeg_offset: None,
        audio_frame_header: None,
        peek_buf: [0; MAX_PEEK],
    };
    // AbstractID3Parser.parse: an end of stream anywhere stops quietly (no ID3v1, no finalize).
    match p.parse_id3v2(t) {
        Err(PErr::Eof) => Ok(()),
        r => r,
    }
}

impl Parser<'_> {
    fn parse_id3v2(&mut self, t: &mut Tok) -> PResult<()> {
        tags::try_read_id3v2_headers(t, self.c)?;
        self.post_id3v2_parse(t)?;
        tags::parse_id3v1(t, self.c);
        self.finalize(t);
        Ok(())
    }

    fn post_id3v2_parse(&mut self, t: &mut Tok) -> PResult<()> {
        let r = (|| -> PResult<()> {
            loop {
                self.sync(t)?;
                if self.parse_common_header(t)? {
                    return Ok(());
                }
            }
        })();
        match r {
            Err(PErr::Eof) => {
                if self.calculate_eof_duration
                    && let Some(spf) = self.samples_per_frame
                {
                    let n = self.frame_count as f64 * spf;
                    if let Some(sr) = self.c.format.get("sampleRate").filter(|s| *s != 0.0) {
                        self.c.format.set("duration", n / sr);
                    }
                }
                Ok(())
            }
            other => other,
        }
    }

    fn finalize(&mut self, t: &Tok) {
        let Some(mpeg_offset) = self.mpeg_offset else {
            return;
        };
        let size = t.size() as f64;
        let id3v1 = if self.c.id3v1_native { 128.0 } else { 0.0 };
        let mpeg_size = size - mpeg_offset as f64 - id3v1;
        let profile = self.c.format.codec_profile.clone();
        if let Some(d) = self
            .c
            .format
            .get("duration")
            .filter(|d| *d != 0.0 && !d.is_nan())
            && size != 0.0
            && profile.as_deref().is_some_and(|p| p.starts_with('V'))
        {
            self.c.format.set("bitrate", mpeg_size * 8.0 / d);
        }
        if size != 0.0
            && profile.as_deref() == Some("CBR")
            && let Some(spf) = self.samples_per_frame
        {
            let n = js::math_round(mpeg_size / self.frame_size as f64) * spf;
            let has_duration = self
                .c
                .format
                .get("duration")
                .is_some_and(|d| d != 0.0 && !d.is_nan());
            if let Some(sr) = self.c.format.get("sampleRate").filter(|s| *s != 0.0)
                && !has_duration
            {
                self.c.format.set("duration", n / sr);
            }
        }
    }

    fn sync(&mut self, t: &mut Tok) -> PResult<()> {
        let mut got_first_sync = false;
        loop {
            let mut bo: usize = 0;
            let peek = t.peek_less(MAX_PEEK);
            let len = peek.len();
            self.peek_buf[..len].copy_from_slice(peek);
            if len <= 163 {
                return Err(PErr::Eof);
            }
            loop {
                if got_first_sync && bo < MAX_PEEK && (self.peek_buf[bo] & 0xe0) == 0xe0 {
                    self.frame_header[0] = 0xff;
                    self.frame_header[1] = self.peek_buf[bo];
                    t.ignore(bo);
                    if self.sync_frame_count == self.frame_count {
                        self.frame_count = 0;
                        self.frame_size = 0;
                    }
                    self.sync_frame_count = self.frame_count;
                    return Ok(());
                }
                got_first_sync = false;
                let found = if bo < MAX_PEEK {
                    self.peek_buf[bo..]
                        .iter()
                        .position(|&b| b == 0xff)
                        .map(|i| i + bo)
                } else {
                    None
                };
                match found {
                    None => {
                        if len < MAX_PEEK {
                            return Err(PErr::Eof);
                        }
                        t.ignore(len);
                        break;
                    }
                    Some(i) => {
                        bo = i + 1;
                        got_first_sync = true;
                    }
                }
            }
        }
    }

    fn parse_common_header(&mut self, t: &mut Tok) -> PResult<bool> {
        if self.frame_count == 0 {
            self.mpeg_offset = Some(t.pos.saturating_sub(1));
        }
        let three = t.peek(3)?;
        self.frame_header[1..4].copy_from_slice(three);
        let header = match parse_header(&self.frame_header) {
            Ok(h) => h,
            Err(_) => {
                t.ignore(1);
                return Ok(false);
            }
        };
        t.ignore(3);
        match header.sampling_rate {
            Some(sr) => self.c.format.set("sampleRate", sr),
            None => self.c.format.unset("sampleRate"),
        }
        self.frame_count += 1;
        if header.adts && header.version.is_some_and(|v| v >= 2.0) && header.layer == 0 {
            self.parse_adts(t, header)
        } else {
            self.parse_audio_frame_header(t, header)
        }
    }

    fn parse_audio_frame_header(&mut self, t: &mut Tok, header: Header) -> PResult<bool> {
        self.c.format.set(
            "numberOfChannels",
            if header.channel_mode_index == 3 {
                1.0
            } else {
                2.0
            },
        );
        if let Some(b) = header.bitrate {
            self.c.format.set("bitrate", b);
        }
        let slot = [0.0, 4.0, 1.0, 1.0][header.layer as usize];
        let spf = header.samples_per_frame();
        let bps = spf / 8.0;
        if let (Some(br), Some(sr)) = (header.bitrate, header.sampling_rate) {
            let fsize = bps * br / sr + if header.padding { slot } else { 0.0 };
            self.frame_size = fsize.floor() as i64;
        }
        if let Some(b) = header.bitrate {
            self.bitrates.push(b);
        }
        let protected = header.protected_by_crc;
        self.audio_frame_header = Some(header);
        if self.frame_count == 1 {
            self.offset = 4;
            self.skip_side_information(t)?;
            return Ok(false);
        }
        if self.frame_count == 4 {
            let first = self.bitrates[0];
            if self.bitrates.iter().all(|b| *b == first) {
                self.samples_per_frame = Some(spf);
                self.c.format.codec_profile = Some("CBR".into());
                if t.size() != 0 {
                    return Ok(true);
                }
            } else if self
                .c
                .format
                .get("duration")
                .is_some_and(|d| d != 0.0 && !d.is_nan())
            {
                return Ok(true);
            }
            if !self.duration_opt {
                return Ok(true);
            }
        }
        if self.duration_opt && self.frame_count == 4 {
            self.samples_per_frame = Some(spf);
            self.calculate_eof_duration = true;
        }
        self.offset = 4;
        if protected {
            t.ignore(2);
            self.offset += 2;
        }
        self.skip_side_information(t)?;
        Ok(false)
    }

    fn parse_adts(&mut self, t: &mut Tok, mut header: Header) -> PResult<bool> {
        let b = t.read(3)?;
        header.frame_length += bits(b, 0, 0, 11) as usize;
        self.total_data_length += header.frame_length as f64;
        self.samples_per_frame = Some(1024.0);
        if let Some(sr) = header.sampling_rate {
            let frames_per_sec = sr / 1024.0;
            let bytes_per_frame = if self.frame_count == 0 {
                0.0
            } else {
                self.total_data_length / self.frame_count as f64
            };
            self.c
                .format
                .set("bitrate", 8.0 * bytes_per_frame * frames_per_sec + 0.5);
        }
        t.ignore(if header.frame_length > 7 {
            header.frame_length - 7
        } else {
            1
        });
        if self.frame_count == 3 {
            self.c.format.codec_profile = header.codec_profile.map(str::to_string);
            if let Some(ch) = header.mp4_channels {
                self.c.format.set("numberOfChannels", ch as f64);
            }
            if self.duration_opt {
                self.calculate_eof_duration = true;
            } else {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
