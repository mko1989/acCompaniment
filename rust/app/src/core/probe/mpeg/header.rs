//! The MPEG audio and ADTS frame header.

/// `common.getBitAllignedNumber(source, byteOffset, bitOffset, len)`.
pub(super) fn bits(src: &[u8], byte_offset: usize, bit_offset: usize, len: usize) -> u32 {
    let byte_off = byte_offset + bit_offset / 8;
    let bit_off = bit_offset % 8;
    let mut value = u32::from(*src.get(byte_off).unwrap_or(&0)) & (0xff >> bit_off);
    let bits_read = 8 - bit_off;
    if len < bits_read {
        value >>= 8 - bit_off - len;
    } else if len > bits_read {
        let left = len - bits_read;
        value <<= left;
        value |= bits(src, byte_offset, bit_offset + bits_read, left);
    }
    value
}

fn bit_set(src: &[u8], byte_offset: usize, bit_offset: usize) -> bool {
    bits(src, byte_offset, bit_offset, 1) == 1
}

#[derive(Clone)]
pub(super) struct Header {
    pub(super) version: Option<f64>,
    pub(super) layer: u32,
    pub(super) adts: bool,
    pub(super) bitrate: Option<f64>,
    pub(super) sampling_rate: Option<f64>,
    pub(super) padding: bool,
    pub(super) channel_mode_index: u32,
    pub(super) frame_length: usize,
    pub(super) codec_profile: Option<&'static str>,
    pub(super) mp4_channels: Option<usize>,
    pub(super) protected_by_crc: bool,
}

const LAYERS: [u32; 4] = [0, 3, 2, 1];
const MPEG4_RATES: [Option<f64>; 16] = [
    Some(96000.0),
    Some(88200.0),
    Some(64000.0),
    Some(48000.0),
    Some(44100.0),
    Some(32000.0),
    Some(24000.0),
    Some(22050.0),
    Some(16000.0),
    Some(12000.0),
    Some(11025.0),
    Some(8000.0),
    Some(7350.0),
    None,
    None,
    None,
];
const MPEG4_CHANNELS: [Option<usize>; 8] = [
    None,
    Some(1),
    Some(2),
    Some(3),
    Some(4),
    Some(5),
    Some(6),
    Some(8),
];
const AOT: [&str; 4] = ["AAC Main", "AAC LC", "AAC SSR", "AAC LTP"];

fn bitrate_kbps(index: u32, codec_index: u32) -> Option<f64> {
    // Rows 1..14 of `bitrate_index`, columns 11, 12, 13, 21, 22, 23.
    const T: [[u32; 6]; 14] = [
        [32, 32, 32, 32, 8, 8],
        [64, 48, 40, 48, 16, 16],
        [96, 56, 48, 56, 24, 24],
        [128, 64, 56, 64, 32, 32],
        [160, 80, 64, 80, 40, 40],
        [192, 96, 80, 96, 48, 48],
        [224, 112, 96, 112, 56, 56],
        [256, 128, 112, 128, 64, 64],
        [288, 160, 128, 144, 80, 80],
        [320, 192, 160, 160, 96, 96],
        [352, 224, 192, 176, 112, 112],
        [384, 256, 224, 192, 128, 128],
        [416, 320, 256, 224, 144, 144],
        [448, 384, 320, 256, 160, 160],
    ];
    let col = match codec_index {
        11 => 0,
        12 => 1,
        13 => 2,
        21 => 3,
        22 => 4,
        23 => 5,
        _ => return None,
    };
    T.get(index as usize - 1).map(|r| f64::from(r[col]))
}

pub(super) fn parse_header(b: &[u8; 4]) -> Result<Header, String> {
    let version_index = bits(b, 1, 3, 2);
    let layer = LAYERS[bits(b, 1, 5, 2) as usize];
    let protected_by_crc = !bit_set(b, 1, 7);
    if version_index > 1 && layer == 0 {
        let version = if version_index == 2 { 4.0 } else { 2.0 };
        let profile = AOT[bits(b, 2, 0, 2) as usize];
        return Ok(Header {
            version: Some(version),
            layer,
            adts: true,
            bitrate: None,
            sampling_rate: MPEG4_RATES[bits(b, 2, 2, 4) as usize],
            padding: false,
            channel_mode_index: 0,
            frame_length: (bits(b, 3, 6, 2) as usize) << 11,
            codec_profile: Some(profile),
            mp4_channels: MPEG4_CHANNELS[bits(b, 2, 7, 3) as usize],
            protected_by_crc,
        });
    }
    let bitrate_index = bits(b, 2, 0, 4);
    let samp_index = bits(b, 2, 4, 2);
    let version: Option<f64> = [Some(2.5), None, Some(2.0), Some(1.0)][version_index as usize];
    let kbps = if bitrate_index == 0 || bitrate_index == 15 {
        None
    } else {
        version.and_then(|v| bitrate_kbps(bitrate_index, 10 * (v.floor() as u32) + layer))
    };
    let Some(kbps) = kbps else {
        return Err("Cannot determine bit-rate".into());
    };
    let sampling_rate = match (version, samp_index) {
        (_, 3) | (None, _) => None,
        (Some(v), i) => {
            let row: [f64; 3] = if v == 1.0 {
                [44100.0, 48000.0, 32000.0]
            } else if v == 2.0 {
                [22050.0, 24000.0, 16000.0]
            } else {
                [11025.0, 12000.0, 8000.0]
            };
            Some(row[i as usize])
        }
    };
    if sampling_rate.is_none() {
        return Err("Cannot determine sampling-rate".into());
    }
    Ok(Header {
        version,
        layer,
        adts: false,
        bitrate: Some(kbps * 1000.0),
        sampling_rate,
        padding: bit_set(b, 2, 6),
        channel_mode_index: bits(b, 3, 0, 2),
        frame_length: 0,
        codec_profile: None,
        mp4_channels: None,
        protected_by_crc,
    })
}

impl Header {
    pub(super) fn samples_per_frame(&self) -> f64 {
        let row = if self.version == Some(1.0) {
            [0.0, 384.0, 1152.0, 1152.0]
        } else {
            [0.0, 384.0, 1152.0, 576.0]
        };
        row[self.layer as usize]
    }
    pub(super) fn side_info_length(&self) -> Option<usize> {
        if self.layer != 3 {
            return Some(2);
        }
        let v = self.version?;
        let mono = self.channel_mode_index == 3;
        match (mono, v == 1.0, v == 2.0 || v == 2.5) {
            (true, true, _) => Some(17),
            (true, false, true) => Some(9),
            (false, true, _) => Some(32),
            (false, false, true) => Some(17),
            _ => None,
        }
    }
}
