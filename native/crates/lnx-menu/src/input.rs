//! The names of the function keys.

/// The name of a function key.
pub fn function_name(vk: u8) -> Option<String> {
    (0x70..=0x7B).contains(&vk).then(|| format!("F{}", vk - 0x6F))
}
