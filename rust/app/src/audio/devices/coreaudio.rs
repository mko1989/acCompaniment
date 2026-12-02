//! `RtApiCore::probeDevices` / `probeDeviceInfo`, on the CoreAudio HAL.

use std::ffi::c_void;

use core_foundation::base::TCFType;
use core_foundation::string::{CFString, CFStringRef};

use super::{DeviceInfo, SAMPLE_RATES, prefer};

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ValueRange {
    minimum: f64,
    maximum: f64,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(
        object: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        out_size: *mut u32,
    ) -> i32;
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        io_size: *mut u32,
        out_data: *mut c_void,
    ) -> i32;
}

const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}
const SYSTEM_OBJECT: u32 = 1;
const GLOBAL: u32 = fourcc(b"glob");
const OUTPUT: u32 = fourcc(b"outp");
const INPUT: u32 = fourcc(b"inpt");
const MAIN: u32 = 0;
const DEVICES: u32 = fourcc(b"dev#");
const DEFAULT_OUTPUT: u32 = fourcc(b"dOut");
const MANUFACTURER: u32 = fourcc(b"lmak");
const NAME: u32 = fourcc(b"lnam");
const UID: u32 = fourcc(b"uid ");
const STREAM_CONFIGURATION: u32 = fourcc(b"slay");
const NOMINAL_RATES: u32 = fourcc(b"nsr#");

fn size_of(object: u32, selector: u32, scope: u32) -> Option<u32> {
    let address = Address {
        selector,
        scope,
        element: MAIN,
    };
    let mut size = 0u32;
    // SAFETY: the address is a valid property address and `size` a valid out pointer; the
    // HAL only writes the size.
    let status =
        unsafe { AudioObjectGetPropertyDataSize(object, &address, 0, std::ptr::null(), &mut size) };
    (status == 0).then_some(size)
}

/// The property's bytes (`size` from `size_of`), read into a u64-aligned buffer.
fn data(object: u32, selector: u32, scope: u32, size: u32) -> Option<Vec<u64>> {
    let address = Address {
        selector,
        scope,
        element: MAIN,
    };
    let mut buf = vec![0u64; (size as usize).div_ceil(8)];
    let mut io = size;
    // SAFETY: `buf` holds at least `size` bytes, 8-aligned (enough for every struct read
    // here); the HAL writes at most `io` bytes.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &address,
            0,
            std::ptr::null(),
            &mut io,
            buf.as_mut_ptr().cast(),
        )
    };
    (status == 0).then_some(buf)
}

fn u32s(object: u32, selector: u32) -> Option<Vec<u32>> {
    let size = size_of(object, selector, GLOBAL)?;
    let buf = data(object, selector, GLOBAL, size)?;
    let bytes: Vec<u8> = buf.iter().flat_map(|w| w.to_ne_bytes()).collect();
    Some(
        bytes[..size as usize]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_ne_bytes(*c))
            .collect(),
    )
}

fn string(object: u32, selector: u32) -> Option<String> {
    let address = Address {
        selector,
        scope: GLOBAL,
        element: MAIN,
    };
    let mut s: CFStringRef = std::ptr::null();
    let mut io = std::mem::size_of::<CFStringRef>() as u32;
    // SAFETY: the HAL writes one CFStringRef (create rule) into `s`; checked before use.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &address,
            0,
            std::ptr::null(),
            &mut io,
            (&mut s as *mut CFStringRef).cast(),
        )
    };
    if status != 0 || s.is_null() {
        return None;
    }
    // SAFETY: non-null CFString returned under the create rule: we own one reference.
    Some(unsafe { CFString::wrap_under_create_rule(s) }.to_string())
}

/// Total channels of an `AudioBufferList` (stream configuration) in a scope; `None` when
/// RtAudio's probe would fail (error or empty property).
fn channels(object: u32, scope: u32) -> Option<u32> {
    let size = size_of(object, STREAM_CONFIGURATION, scope).filter(|s| *s > 0)?;
    let buf = data(object, STREAM_CONFIGURATION, scope, size)?;
    let bytes: Vec<u8> = buf.iter().flat_map(|w| w.to_ne_bytes()).collect();
    let n = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    // AudioBufferList: mNumberBuffers (u32, padded to 8), then AudioBuffer {u32 channels,
    // u32 byte size, pointer} = 16 bytes each.
    let mut total = 0;
    for i in 0..n {
        let o = 8 + i * 16;
        if o + 4 > bytes.len() {
            break;
        }
        total += u32::from_ne_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    }
    Some(total)
}

fn rates(object: u32, scope: u32) -> Option<(Vec<u32>, u32)> {
    let size = size_of(object, NOMINAL_RATES, scope).filter(|s| *s > 0)?;
    let buf = data(object, NOMINAL_RATES, scope, size)?;
    let count = size as usize / std::mem::size_of::<ValueRange>();
    // SAFETY: `buf` holds `size` bytes of `AudioValueRange`s (two f64 each), 8-aligned.
    let ranges = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<ValueRange>(), count) };
    let mut list = Vec::new();
    let mut preferred = 0;
    let (mut min, mut max) = (1.0f64, 10_000_000_000.0f64);
    let mut have_range = false;
    for r in ranges {
        if r.minimum == r.maximum {
            let sr = r.minimum as u32;
            list.push(sr);
            prefer(&mut preferred, sr);
        } else {
            have_range = true;
            min = min.max(r.minimum);
            max = max.min(r.maximum);
        }
    }
    if have_range {
        for sr in SAMPLE_RATES {
            if sr >= min as u32 && sr <= max as u32 {
                list.push(sr);
                prefer(&mut preferred, sr);
            }
        }
    }
    list.sort_unstable();
    list.dedup();
    (!list.is_empty()).then_some((list, preferred))
}

fn probe_one(id: u32, default_output: u32) -> Option<DeviceInfo> {
    let manufacturer = string(id, MANUFACTURER)?;
    let name = string(id, NAME)?;
    let output_channels = channels(id, OUTPUT)?;
    let input_channels = channels(id, INPUT)?;
    let scope = if output_channels == 0 { INPUT } else { OUTPUT };
    let (sample_rates, preferred_sample_rate) = rates(id, scope)?;
    let uid = string(id, UID).unwrap_or_default();
    Some(DeviceInfo {
        id: 0,
        name: format!("{manufacturer}: {name}"),
        output_channels,
        input_channels,
        is_default_output: id == default_output,
        preferred_sample_rate,
        sample_rates,
        cpal_id: uid,
        key: id.to_string(),
    })
}

pub fn probe() -> Vec<DeviceInfo> {
    let Some(ids) = u32s(SYSTEM_OBJECT, DEVICES) else {
        return Vec::new();
    };
    let default_output = u32s(SYSTEM_OBJECT, DEFAULT_OUTPUT)
        .and_then(|v| v.first().copied())
        .unwrap_or(0);
    ids.into_iter()
        .filter_map(|id| probe_one(id, default_output))
        .collect()
}
