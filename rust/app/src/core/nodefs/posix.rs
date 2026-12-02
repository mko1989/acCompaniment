//! Node's `path.posix`: what `nodefs` uses off Windows.

// ---- path.posix ---------------------------------------------------------------------------------

const SEP: u8 = b'/';

fn normalize_string(path: &str, allow_above_root: bool) -> String {
    let p = path.as_bytes();
    let mut res = String::new();
    let mut last_segment_length: usize = 0;
    let mut last_slash: isize = -1;
    let mut dots: i32 = 0;
    let mut code: u8 = 0;
    let n = p.len();
    for i in 0..=n {
        if i < n {
            code = p[i];
        } else if code == SEP {
            break;
        } else {
            code = SEP;
        }
        if code == SEP {
            let ii = i as isize;
            if last_slash == ii - 1 || dots == 1 {
                // nothing
            } else if dots == 2 {
                let rb = res.as_bytes();
                if rb.len() < 2
                    || last_segment_length != 2
                    || rb[rb.len() - 1] != b'.'
                    || rb[rb.len() - 2] != b'.'
                {
                    if res.len() > 2 {
                        match res.rfind('/') {
                            None => {
                                res.clear();
                                last_segment_length = 0;
                            }
                            Some(idx) => {
                                res.truncate(idx);
                                // res.length - 1 - res.lastIndexOf('/'), with lastIndexOf -1
                                last_segment_length = match res.rfind('/') {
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
                    res.push_str(if res.is_empty() { ".." } else { "/.." });
                    last_segment_length = 2;
                }
            } else {
                let seg = &path[(last_slash + 1) as usize..i];
                if res.is_empty() {
                    res.push_str(seg);
                } else {
                    res.push('/');
                    res.push_str(seg);
                }
                last_segment_length = (ii - last_slash - 1) as usize;
            }
            last_slash = ii;
            dots = 0;
        } else if code == b'.' && dots != -1 {
            dots += 1;
        } else {
            dots = -1;
        }
    }
    res
}

/// `path.resolve(...paths)`.
pub(super) fn posix_resolve(paths: &[&str]) -> String {
    let mut resolved = String::new();
    let mut absolute = false;
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "/".into());
    let mut i = paths.len() as isize - 1;
    while i >= -1 && !absolute {
        let p = if i >= 0 {
            paths[i as usize]
        } else {
            cwd.as_str()
        };
        i -= 1;
        if p.is_empty() {
            continue;
        }
        resolved = format!("{p}/{resolved}");
        absolute = p.starts_with('/');
    }
    let norm = normalize_string(&resolved, !absolute);
    if absolute {
        format!("/{norm}")
    } else if norm.is_empty() {
        ".".into()
    } else {
        norm
    }
}

/// `path.normalize(path)`.
pub(super) fn posix_normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let absolute = path.starts_with('/');
    let trailing = path.ends_with('/');
    let mut p = normalize_string(path, !absolute);
    if p.is_empty() {
        if absolute {
            return "/".into();
        }
        return if trailing { "./".into() } else { ".".into() };
    }
    if trailing {
        p.push('/');
    }
    if absolute { format!("/{p}") } else { p }
}

/// `path.join(...paths)`.
pub(super) fn posix_join(paths: &[&str]) -> String {
    let parts: Vec<&str> = paths.iter().copied().filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return ".".into();
    }
    posix_normalize(&parts.join("/"))
}

pub(super) fn posix_is_absolute(p: &str) -> bool {
    p.starts_with('/')
}

/// `path.relative(from, to)`.
pub(super) fn posix_relative(from: &str, to: &str) -> String {
    if from == to {
        return String::new();
    }
    let from = posix_resolve(&[from]);
    let to = posix_resolve(&[to]);
    if from == to {
        return String::new();
    }
    let f = from.as_bytes();
    let t = to.as_bytes();
    let from_start = 1;
    let from_end = f.len();
    let from_len = from_end - from_start;
    let to_start = 1;
    let to_len = t.len() - to_start;
    let length = from_len.min(to_len);
    let mut last_common_sep: isize = -1;
    let mut i = 0;
    while i < length {
        let fc = f[from_start + i];
        if fc != t[to_start + i] {
            break;
        } else if fc == SEP {
            last_common_sep = i as isize;
        }
        i += 1;
    }
    if i == length {
        if to_len > length {
            if t[to_start + i] == SEP {
                return to[to_start + i + 1..].to_string();
            }
            if i == 0 {
                return to[to_start + i..].to_string();
            }
        } else if from_len > length {
            if f[from_start + i] == SEP {
                last_common_sep = i as isize;
            } else if i == 0 {
                last_common_sep = 0;
            }
        }
    }
    let mut out = String::new();
    let mut j = (from_start as isize + last_common_sep + 1) as usize;
    while j <= from_end {
        if j == from_end || f[j] == SEP {
            out.push_str(if out.is_empty() { ".." } else { "/.." });
        }
        j += 1;
    }
    let tail_start = (to_start as isize + last_common_sep) as usize;
    format!("{out}{}", &to[tail_start..])
}

/// `path.dirname(path)`.
pub(super) fn posix_dirname(path: &str) -> String {
    let p = path.as_bytes();
    if p.is_empty() {
        return ".".into();
    }
    let has_root = p[0] == SEP;
    let mut end: isize = -1;
    let mut matched_slash = true;
    let mut i = p.len() - 1;
    while i >= 1 {
        if p[i] == SEP {
            if !matched_slash {
                end = i as isize;
                break;
            }
        } else {
            matched_slash = false;
        }
        i -= 1;
    }
    if end == -1 {
        return if has_root { "/".into() } else { ".".into() };
    }
    if has_root && end == 1 {
        return "//".into();
    }
    path[..end as usize].to_string()
}

/// `path.basename(path, suffix?)`.
pub(super) fn posix_basename(path: &str, suffix: Option<&str>) -> String {
    let p = path.as_bytes();
    let mut start = 0usize;
    let mut end: isize = -1;
    let mut matched_slash = true;
    if let Some(sfx) = suffix.filter(|s| !s.is_empty() && s.len() <= path.len()) {
        if sfx == path {
            return String::new();
        }
        let s = sfx.as_bytes();
        let mut ext_idx: isize = s.len() as isize - 1;
        let mut first_non_slash_end: isize = -1;
        let mut i = p.len() as isize - 1;
        while i >= 0 {
            let code = p[i as usize];
            if code == SEP {
                if !matched_slash {
                    start = (i + 1) as usize;
                    break;
                }
            } else {
                if first_non_slash_end == -1 {
                    matched_slash = false;
                    first_non_slash_end = i + 1;
                }
                if ext_idx >= 0 {
                    if code == s[ext_idx as usize] {
                        ext_idx -= 1;
                        if ext_idx == -1 {
                            end = i;
                        }
                    } else {
                        ext_idx = -1;
                        end = first_non_slash_end;
                    }
                }
            }
            i -= 1;
        }
        if start as isize == end {
            end = first_non_slash_end;
        } else if end == -1 {
            end = p.len() as isize;
        }
        return slice_bytes(path, start, end.max(start as isize) as usize);
    }
    let mut i = p.len() as isize - 1;
    while i >= 0 {
        if p[i as usize] == SEP {
            if !matched_slash {
                start = (i + 1) as usize;
                break;
            }
        } else if end == -1 {
            matched_slash = false;
            end = i + 1;
        }
        i -= 1;
    }
    if end == -1 {
        return String::new();
    }
    slice_bytes(path, start, end as usize)
}

fn slice_bytes(s: &str, start: usize, end: usize) -> String {
    String::from_utf8_lossy(&s.as_bytes()[start..end]).into_owned()
}

/// `path.extname(path)`.
pub(super) fn posix_extname(path: &str) -> String {
    let p = path.as_bytes();
    let mut start_dot: isize = -1;
    let mut start_part: isize = 0;
    let mut end: isize = -1;
    let mut matched_slash = true;
    let mut pre_dot_state = 0;
    let mut i = p.len() as isize - 1;
    while i >= 0 {
        let code = p[i as usize];
        if code == SEP {
            if !matched_slash {
                start_part = i + 1;
                break;
            }
            i -= 1;
            continue;
        }
        if end == -1 {
            matched_slash = false;
            end = i + 1;
        }
        if code == b'.' {
            if start_dot == -1 {
                start_dot = i;
            } else if pre_dot_state != 1 {
                pre_dot_state = 1;
            }
        } else if start_dot != -1 {
            pre_dot_state = -1;
        }
        i -= 1;
    }
    if start_dot == -1
        || end == -1
        || pre_dot_state == 0
        || (pre_dot_state == 1 && start_dot == end - 1 && start_dot == start_part + 1)
    {
        return String::new();
    }
    slice_bytes(path, start_dot as usize, end as usize)
}
