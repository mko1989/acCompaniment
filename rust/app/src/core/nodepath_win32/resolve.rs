//! `resolve`, `normalize`, `isAbsolute`, `join` and `relative`.

use super::{
    BACKSLASH, COLON, DOT, SLASH, at, eq_ignore_case, is_device_root, is_sep, normalize_string,
    root, text, unc_root, units,
};

/// `path.win32.resolve(...paths)`, with `cwd` as `process.cwd()` and `drive_cwd("C:")` as
/// `process.env["=C:"]`.
pub fn resolve_with(
    paths: &[&str],
    cwd: &str,
    drive_cwd: &dyn Fn(&str) -> Option<String>,
) -> String {
    let mut resolved_device: Vec<u16> = Vec::new();
    let mut resolved_tail: Vec<u16> = Vec::new();
    let mut resolved_absolute = false;
    let mut i = paths.len() as isize - 1;
    while i >= -1 {
        let path: Vec<u16> = if i >= 0 {
            let p = paths[i as usize];
            if p.is_empty() {
                i -= 1;
                continue;
            }
            units(p)
        } else if resolved_device.is_empty() {
            units(cwd)
        } else {
            let device = text(&resolved_device);
            let p = units(&drive_cwd(&device).unwrap_or_else(|| cwd.to_string()));
            if !eq_ignore_case(&p[..p.len().min(2)], &resolved_device) && at(&p, 2) == BACKSLASH {
                let mut root = resolved_device.clone();
                root.push(BACKSLASH);
                root
            } else {
                p
            }
        };
        i -= 1;

        let (device, root_end, absolute) = root(&path);

        if !device.is_empty() {
            if !resolved_device.is_empty() {
                if !eq_ignore_case(&device, &resolved_device) {
                    continue;
                }
            } else {
                resolved_device = device;
            }
        }
        if resolved_absolute {
            if !resolved_device.is_empty() {
                break;
            }
        } else {
            let mut tail = path[root_end..].to_vec();
            tail.push(BACKSLASH);
            tail.extend_from_slice(&resolved_tail);
            resolved_tail = tail;
            resolved_absolute = absolute;
            if absolute && !resolved_device.is_empty() {
                break;
            }
        }
    }
    let tail = normalize_string(&resolved_tail, !resolved_absolute);
    let mut out = resolved_device;
    if resolved_absolute {
        out.push(BACKSLASH);
        out.extend_from_slice(&tail);
        text(&out)
    } else {
        out.extend_from_slice(&tail);
        if out.is_empty() {
            ".".into()
        } else {
            text(&out)
        }
    }
}

/// `path.win32.resolve(...paths)` with this process's working directories.
pub fn resolve(paths: &[&str]) -> String {
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "C:\\".into());
    resolve_with(paths, &cwd, &|device| {
        std::env::var(format!("={device}")).ok()
    })
}

/// `path.win32.normalize(path)`.
pub fn normalize(path: &str) -> String {
    let p = units(path);
    let len = p.len();
    if len == 0 {
        return ".".into();
    }
    if len == 1 {
        return if p[0] == SLASH {
            "\\".into()
        } else {
            path.into()
        };
    }
    let mut device: Option<Vec<u16>> = None;
    let mut root_end = 0;
    let mut absolute = false;
    let code = p[0];
    if is_sep(code) {
        absolute = true;
        if is_sep(p[1]) {
            if let Some((d, end)) = unc_root(&p) {
                if end == len {
                    // A UNC root alone.
                    let mut out = d;
                    out.push(BACKSLASH);
                    return text(&out);
                }
                device = Some(d);
                root_end = end;
            }
        } else {
            root_end = 1;
        }
    } else if is_device_root(code) && p[1] == COLON {
        device = Some(p[..2].to_vec());
        root_end = 2;
        if len > 2 && is_sep(p[2]) {
            absolute = true;
            root_end = 3;
        }
    }
    let mut tail = if root_end < len {
        normalize_string(&p[root_end..], !absolute)
    } else {
        Vec::new()
    };
    if tail.is_empty() && !absolute {
        tail = vec![DOT];
    }
    if !tail.is_empty() && is_sep(p[len - 1]) {
        tail.push(BACKSLASH);
    }
    if !absolute && device.is_none() && p.contains(&COLON) {
        // CVE-2024-36139: a relative path must not normalize to something Windows reads as a
        // drive (`.\` in front then).
        let dot_prefixed = |t: &[u16]| {
            let mut out = vec![DOT, BACKSLASH];
            out.extend_from_slice(t);
            text(&out)
        };
        if tail.len() >= 2 && is_device_root(tail[0]) && tail[1] == COLON {
            return dot_prefixed(&tail);
        }
        for (index, _) in p.iter().enumerate().filter(|(_, c)| **c == COLON) {
            if index == len - 1 || is_sep(p[index + 1]) {
                return dot_prefixed(&tail);
            }
        }
    }
    let mut out = device.unwrap_or_default();
    if absolute {
        out.push(BACKSLASH);
    }
    out.extend_from_slice(&tail);
    text(&out)
}

/// `path.win32.isAbsolute(path)`.
pub fn is_absolute(path: &str) -> bool {
    let p = units(path);
    let Some(&code) = p.first() else {
        return false;
    };
    is_sep(code) || (p.len() > 2 && is_device_root(code) && p[1] == COLON && is_sep(p[2]))
}

/// `path.win32.join(...paths)`.
pub fn join(paths: &[&str]) -> String {
    let parts: Vec<&str> = paths.iter().copied().filter(|p| !p.is_empty()).collect();
    let Some(first) = parts.first() else {
        return ".".into();
    };
    let mut joined = units(&parts.join("\\"));
    let first = units(first);
    // A joined path that starts with two separators would read as UNC: keep one, unless the
    // first part clearly is a UNC path (exactly two separators and then a name).
    let mut needs_replace = true;
    let mut slash_count = 0;
    if is_sep(first[0]) {
        slash_count += 1;
        if first.len() > 1 && is_sep(first[1]) {
            slash_count += 1;
            if first.len() > 2 {
                if is_sep(first[2]) {
                    slash_count += 1;
                } else {
                    needs_replace = false;
                }
            }
        }
    }
    if needs_replace {
        while slash_count < joined.len() && is_sep(joined[slash_count]) {
            slash_count += 1;
        }
        if slash_count >= 2 {
            let mut out = vec![BACKSLASH];
            out.extend_from_slice(&joined[slash_count..]);
            joined = out;
        }
    }
    normalize(&text(&joined))
}

/// `path.win32.relative(from, to)`, against `resolve_with(.., cwd, drive_cwd)`.
pub fn relative_with(
    from: &str,
    to: &str,
    cwd: &str,
    drive_cwd: &dyn Fn(&str) -> Option<String>,
) -> String {
    if from == to {
        return String::new();
    }
    let from_orig = resolve_with(&[from], cwd, drive_cwd);
    let to_orig = resolve_with(&[to], cwd, drive_cwd);
    if from_orig == to_orig {
        return String::new();
    }
    let from = units(&from_orig.to_lowercase());
    let to = units(&to_orig.to_lowercase());
    if from == to {
        return String::new();
    }
    let to_orig = units(&to_orig);

    let mut from_start = 0;
    while from_start < from.len() && from[from_start] == BACKSLASH {
        from_start += 1;
    }
    let mut from_end = from.len();
    while from_end > from_start + 1 && from[from_end - 1] == BACKSLASH {
        from_end -= 1;
    }
    let from_len = from_end - from_start;
    let mut to_start = 0;
    while to_start < to.len() && to[to_start] == BACKSLASH {
        to_start += 1;
    }
    let mut to_end = to.len();
    while to_end > to_start + 1 && to[to_end - 1] == BACKSLASH {
        to_end -= 1;
    }
    let to_len = to_end - to_start;

    let length = from_len.min(to_len);
    let mut last_common_sep: isize = -1;
    let mut i = 0;
    while i < length {
        let c = from[from_start + i];
        if c != to[to_start + i] {
            break;
        } else if c == BACKSLASH {
            last_common_sep = i as isize;
        }
        i += 1;
    }
    let slice = |a: usize, b: usize| text(to_orig.get(a..b.max(a)).unwrap_or(&[]));
    if i != length {
        if last_common_sep == -1 {
            return text(&to_orig);
        }
    } else {
        if to_len > length {
            if to[to_start + i] == BACKSLASH {
                return slice(to_start + i + 1, to_orig.len());
            }
            if i == 2 {
                return slice(to_start + i, to_orig.len());
            }
        }
        if from_len > length {
            if from[from_start + i] == BACKSLASH {
                last_common_sep = i as isize;
            } else if i == 2 {
                last_common_sep = 3;
            }
        }
        if last_common_sep == -1 {
            last_common_sep = 0;
        }
    }
    let mut out = String::new();
    let mut j = (from_start as isize + last_common_sep + 1) as usize;
    while j <= from_end {
        if j == from_end || from[j] == BACKSLASH {
            out.push_str(if out.is_empty() { ".." } else { "\\.." });
        }
        j += 1;
    }
    let mut to_start = (to_start as isize + last_common_sep) as usize;
    if !out.is_empty() {
        return format!("{out}{}", slice(to_start, to_end));
    }
    if at(&to_orig, to_start) == BACKSLASH {
        to_start += 1;
    }
    slice(to_start, to_end)
}

/// `path.win32.relative(from, to)` with this process's working directories.
pub fn relative(from: &str, to: &str) -> String {
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "C:\\".into());
    relative_with(from, to, &cwd, &|device| {
        std::env::var(format!("={device}")).ok()
    })
}
