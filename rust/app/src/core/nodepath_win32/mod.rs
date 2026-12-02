//! Node's `path.win32` (lib/path.js): what the original used on Windows (WO-038). `nodefs.rs`
//! uses it on Windows and the POSIX port elsewhere; it is compiled everywhere so its recorded
//! cases (`tests/unit-cases/path-win32.jsonl`, recorded from Node's `path.win32`) run on every
//! platform.
//!
//! Like Node, it works on UTF-16 code units; `resolve` takes the working directory as an
//! argument (`cwd`) so the cases can pin it.

mod parts;
mod resolve;
#[cfg(test)]
mod tests;

pub use parts::{basename, dirname, extname};
pub use resolve::{is_absolute, join, normalize, relative, relative_with, resolve, resolve_with};

const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const COLON: u16 = b':' as u16;
const DOT: u16 = b'.' as u16;

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn text(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

fn is_sep(c: u16) -> bool {
    c == SLASH || c == BACKSLASH
}

fn is_device_root(c: u16) -> bool {
    (u16::from(b'A')..=u16::from(b'Z')).contains(&c)
        || (u16::from(b'a')..=u16::from(b'z')).contains(&c)
}

fn at(p: &[u16], i: usize) -> u16 {
    p.get(i).copied().unwrap_or(0)
}

/// Node's `normalizeString` with `\` as the separator.
fn normalize_string(path: &[u16], allow_above_root: bool) -> Vec<u16> {
    let mut res: Vec<u16> = Vec::new();
    let mut last_segment_length: usize = 0;
    let mut last_slash: isize = -1;
    let mut dots: i32 = 0;
    let mut code: u16 = 0;
    let n = path.len();
    let last_index_of_sep = |r: &[u16]| r.iter().rposition(|&c| c == BACKSLASH);
    for i in 0..=n {
        if i < n {
            code = path[i];
        } else if is_sep(code) {
            break;
        } else {
            code = SLASH;
        }
        if is_sep(code) {
            let ii = i as isize;
            if last_slash == ii - 1 || dots == 1 {
                // nothing
            } else if dots == 2 {
                if res.len() < 2
                    || last_segment_length != 2
                    || res[res.len() - 1] != DOT
                    || res[res.len() - 2] != DOT
                {
                    if res.len() > 2 {
                        match last_index_of_sep(&res) {
                            None => {
                                res.clear();
                                last_segment_length = 0;
                            }
                            Some(idx) => {
                                res.truncate(idx);
                                last_segment_length = match last_index_of_sep(&res) {
                                    Some(j) => res.len() - 1 - j,
                                    None => res.len(),
                                };
                            }
                        }
                        last_slash = ii;
                        dots = 0;
                        continue;
                    } else if !res.is_empty() {
                        res.clear();
                        last_segment_length = 0;
                        last_slash = ii;
                        dots = 0;
                        continue;
                    }
                }
                if allow_above_root {
                    if !res.is_empty() {
                        res.push(BACKSLASH);
                    }
                    res.extend_from_slice(&[DOT, DOT]);
                    last_segment_length = 2;
                }
            } else {
                if !res.is_empty() {
                    res.push(BACKSLASH);
                }
                res.extend_from_slice(&path[(last_slash + 1) as usize..i]);
                last_segment_length = (ii - last_slash - 1) as usize;
            }
            last_slash = ii;
            dots = 0;
        } else if code == DOT && dots != -1 {
            dots += 1;
        } else {
            dots = -1;
        }
    }
    res
}

/// The UNC root `\\server\share` of `p` (which starts with two separators): where it ends, and
/// whether nothing follows it.
fn unc_root(p: &[u16]) -> Option<(Vec<u16>, usize)> {
    let len = p.len();
    let mut j = 2;
    let mut last = j;
    while j < len && !is_sep(p[j]) {
        j += 1;
    }
    if j < len && j != last {
        let first = &p[last..j];
        last = j;
        while j < len && is_sep(p[j]) {
            j += 1;
        }
        if j < len && j != last {
            last = j;
            while j < len && !is_sep(p[j]) {
                j += 1;
            }
            if j == len || j != last {
                let mut device = vec![BACKSLASH, BACKSLASH];
                device.extend_from_slice(first);
                device.push(BACKSLASH);
                device.extend_from_slice(&p[last..j]);
                return Some((device, j));
            }
        }
    }
    None
}

/// The root of `p`: (device, where the root ends, absolute).
fn root(p: &[u16]) -> (Vec<u16>, usize, bool) {
    let len = p.len();
    let code = at(p, 0);
    if len == 1 {
        return if is_sep(code) {
            (Vec::new(), 1, true)
        } else {
            (Vec::new(), 0, false)
        };
    }
    if is_sep(code) {
        if is_sep(at(p, 1)) {
            if let Some((device, end)) = unc_root(p) {
                return (device, end, true);
            }
            return (Vec::new(), 0, true);
        }
        return (Vec::new(), 1, true);
    }
    if is_device_root(code) && at(p, 1) == COLON {
        if len > 2 && is_sep(p[2]) {
            return (p[..2].to_vec(), 3, true);
        }
        return (p[..2].to_vec(), 2, false);
    }
    (Vec::new(), 0, false)
}

fn eq_ignore_case(a: &[u16], b: &[u16]) -> bool {
    text(a).to_lowercase() == text(b).to_lowercase()
}
