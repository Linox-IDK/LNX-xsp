//! Textures of the title's that a plugin has replaced by a picture of the
//! user's (`plugin::replace_picture`): the one request that reads such a
//! texture gets the picture. Nothing in the store itself is touched.

use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use larp_gpu::overlay::StandIn;

use super::{BCPACK, MEMORY_SOURCE, Request, ZLIB};

/// Each with the path of its store within the title's folder.
static ALL: RwLock<Vec<(String, StandIn)>> = RwLock::new(Vec::new());
/// All that is read without one.
static ANY: AtomicBool = AtomicBool::new(false);

/// From now on the title gets `picture` out of `store`.
pub(crate) fn put(store: &str, picture: StandIn) {
    let store = plain(store);
    let mut all = ALL.write().unwrap_or_else(|e| e.into_inner());
    all.retain(|(of, before)| *of != store || before.at != picture.at);
    all.push((store, picture));
    ANY.store(true, Ordering::Release);
}

#[cfg(test)]
pub(crate) fn count() -> usize {
    ALL.read().unwrap_or_else(|e| e.into_inner()).len()
}

fn plain(path: &str) -> String {
    path.replace('/', "\\").to_ascii_lowercase()
}

/// What `request`, of the file the title opened as `name`, gets instead.
pub(super) fn find(name: Option<&str>, request: &Request) -> Option<Vec<u8>> {
    if !ANY.load(Ordering::Acquire) || request.options & (ZLIB | BCPACK | MEMORY_SOURCE) != ZLIB {
        return None;
    }
    let all = ALL.read().unwrap_or_else(|e| e.into_inner());
    let (_, found) = all.iter().find(|(store, p)| {
        let fits = (p.at, p.packed) == (request.offset, request.source_size.into())
            && p.texture.len() == request.destination_size as usize;
        fits && name.is_some_and(|name| {
            let name = plain(name);
            name.strip_suffix(store.as_str())
                .is_some_and(|before| before.is_empty() || before.ends_with('\\'))
        })
    })?;
    tracing::info!(
        offset = format_args!("{:#x}", request.offset),
        "plugin: the title was given a picture of the user's"
    );
    Some(found.texture.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_very_request_gets_the_picture() {
        put(
            "data/ui/A.bin",
            StandIn {
                at: 0x5000,
                packed: 77,
                texture: vec![7; 4096],
            },
        );
        // SAFETY: plain numbers and pointers, which can all be zero.
        let mut request: Request = unsafe { std::mem::zeroed() };
        request.options = ZLIB;
        (
            request.offset,
            request.source_size,
            request.destination_size,
        ) = (0x5000, 77, 4096);
        let name = Some(r"G:\Data\UI\a.bin");
        assert_eq!(find(name, &request), Some(vec![7; 4096]));
        for other in [None, Some(r"G:\a.bin"), Some(r"G:\moredata\ui\a.bin")] {
            assert_eq!(find(other, &request), None);
        }
        let change = |change: fn(&mut Request)| {
            let mut other = request;
            change(&mut other);
            assert_eq!(find(name, &other), None);
        };
        change(|r| r.offset += 1);
        change(|r| r.source_size += 1);
        change(|r| r.destination_size -= 1);
        change(|r| r.options |= MEMORY_SOURCE);
    }
}
