//! The parts of a path: `dirname`, `basename` and `extname`.

use super::{COLON, DOT, is_device_root, is_sep, text, unc_root, units};

/// `path.win32.dirname(path)`.
pub fn dirname(path: &str) -> String {
    let p = units(path);
    let len = p.len();
    if len == 0 {
        return ".".into();
    }
    if len == 1 {
        return if is_sep(p[0]) {
            path.into()
        } else {
            ".".into()
        };
    }
    let mut root_end: isize = -1;
    let mut offset = 0;
    let code = p[0];
    if is_sep(code) {
        root_end = 1;
        offset = 1;
        if is_sep(p[1])
            && let Some((_, end)) = unc_root(&p)
        {
            if end == len {
                return path.into();
            }
            root_end = end as isize + 1;
            offset = end + 1;
        }
    } else if is_device_root(code) && p[1] == COLON {
        let end = if len > 2 && is_sep(p[2]) { 3 } else { 2 };
        root_end = end as isize;
        offset = end;
    }
    let mut end: isize = -1;
    let mut matched_slash = true;
    let mut i = len as isize - 1;
    while i >= offset as isize {
        if is_sep(p[i as usize]) {
            if !matched_slash {
                end = i;
                break;
            }
        } else {
            matched_slash = false;
        }
        i -= 1;
    }
    if end == -1 {
        if root_end == -1 {
            return ".".into();
        }
        end = root_end;
    }
    text(&p[..(end as usize).min(len)])
}

/// `path.win32.basename(path, suffix?)`.
pub fn basename(path: &str, suffix: Option<&str>) -> String {
    let p = units(path);
    let mut start = 0usize;
    let mut end: isize = -1;
    let mut matched_slash = true;
    if p.len() >= 2 && is_device_root(p[0]) && p[1] == COLON {
        start = 2;
    }
    let slice = |a: usize, b: usize| text(p.get(a..b.max(a)).unwrap_or(&[]));
    if let Some(sfx) = suffix
        .map(units)
        .filter(|s| !s.is_empty() && s.len() <= p.len())
    {
        if sfx == p {
            return String::new();
        }
        let mut ext_idx: isize = sfx.len() as isize - 1;
        let mut first_non_slash_end: isize = -1;
        let mut i = p.len() as isize - 1;
        while i >= start as isize {
            let code = p[i as usize];
            if is_sep(code) {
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
                    if code == sfx[ext_idx as usize] {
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
        return slice(start, end.max(0) as usize);
    }
    let mut i = p.len() as isize - 1;
    while i >= start as isize {
        if is_sep(p[i as usize]) {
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
    slice(start, end as usize)
}

/// `path.win32.extname(path)`.
pub fn extname(path: &str) -> String {
    let p = units(path);
    let mut start = 0usize;
    let mut start_dot: isize = -1;
    let mut start_part: isize = 0;
    let mut end: isize = -1;
    let mut matched_slash = true;
    let mut pre_dot_state = 0;
    if p.len() >= 2 && p[1] == COLON && is_device_root(p[0]) {
        start = 2;
        start_part = 2;
    }
    let mut i = p.len() as isize - 1;
    while i >= start as isize {
        let code = p[i as usize];
        if is_sep(code) {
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
        if code == DOT {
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
    text(&p[start_dot as usize..end as usize])
}
