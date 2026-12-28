//! Reading and writing the capability containers that `DAT_CAPABILITY` passes,
//! as plain bytes copied out of or into a `TW_HANDLE`.

use std::mem::{offset_of, size_of};

use crate::{
    Error,
    consts::{TWON_ENUMERATION, TWON_ONEVALUE, TWTY_BOOL, TWTY_INT16, TWTY_UINT16},
    raw::{Enumeration, OneValue},
};

/// A `TW_ONEVALUE` holding a `TW_UINT16`, laid out for this platform.
pub(crate) fn one_value_u16(value: u16) -> Vec<u8> {
    let mut bytes = vec![0; size_of::<OneValue>()];
    put(
        &mut bytes,
        offset_of!(OneValue, item_type),
        &TWTY_UINT16.to_ne_bytes(),
    );
    put(
        &mut bytes,
        offset_of!(OneValue, item),
        &u32::from(value).to_ne_bytes(),
    );
    bytes
}

/// The current value of a 16-bit capability from a `TW_ONEVALUE` or a
/// `TW_ENUMERATION`, the containers sources answer `MSG_GETCURRENT` with.
pub(crate) fn current_u16(con_type: u16, bytes: &[u8]) -> Result<u16, Error> {
    let item_type = u16_at(bytes, 0)?;
    if ![TWTY_UINT16, TWTY_INT16, TWTY_BOOL].contains(&item_type) {
        return Err(Error::InvalidData("the capability is not a 16-bit value"));
    }
    match con_type {
        // A 16-bit item is stored in the first bytes of the 32-bit `Item`.
        TWON_ONEVALUE => u16_at(bytes, offset_of!(OneValue, item)),
        TWON_ENUMERATION => {
            let count = u32_at(bytes, offset_of!(Enumeration, num_items))?;
            let current = u32_at(bytes, offset_of!(Enumeration, current_index))?;
            if current >= count {
                return Err(Error::InvalidData("the current item is out of range"));
            }
            let offset = usize::try_from(current)
                .ok()
                .and_then(|index| index.checked_mul(size_of::<u16>()))
                .and_then(|offset| offset.checked_add(size_of::<Enumeration>()))
                .ok_or(Error::InvalidData("the current item is out of range"))?;
            u16_at(bytes, offset)
        }
        _ => Err(Error::InvalidData("unexpected capability container")),
    }
}

fn put(bytes: &mut [u8], offset: usize, value: &[u8]) {
    if let Some(target) = bytes.get_mut(offset..offset + value.len()) {
        target.copy_from_slice(value);
    }
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    bytes
        .get(offset..offset + 2)
        .and_then(|slice| slice.try_into().ok())
        .map(u16::from_ne_bytes)
        .ok_or(Error::InvalidData("the capability container is too short"))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    bytes
        .get(offset..offset + 4)
        .and_then(|slice| slice.try_into().ok())
        .map(u32::from_ne_bytes)
        .ok_or(Error::InvalidData("the capability container is too short"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enumeration(item_type: u16, current: u32, items: &[u16]) -> Vec<u8> {
        let mut bytes = vec![0; size_of::<Enumeration>()];
        let count = u32::try_from(items.len()).unwrap();
        put(&mut bytes, 0, &item_type.to_ne_bytes());
        put(
            &mut bytes,
            offset_of!(Enumeration, num_items),
            &count.to_ne_bytes(),
        );
        put(
            &mut bytes,
            offset_of!(Enumeration, current_index),
            &current.to_ne_bytes(),
        );
        for item in items {
            bytes.extend_from_slice(&item.to_ne_bytes());
        }
        bytes
    }

    #[test]
    fn a_written_one_value_reads_back() {
        let bytes = one_value_u16(2);
        assert_eq!(bytes.len(), size_of::<OneValue>());
        assert_eq!(current_u16(TWON_ONEVALUE, &bytes).unwrap(), 2);
    }

    #[test]
    fn reads_the_current_item_of_an_enumeration() {
        let bytes = enumeration(TWTY_UINT16, 1, &[0, 1]);
        assert_eq!(current_u16(TWON_ENUMERATION, &bytes).unwrap(), 1);
    }

    #[test]
    fn rejects_a_current_index_past_the_items() {
        let bytes = enumeration(TWTY_UINT16, 2, &[0, 1]);
        assert!(current_u16(TWON_ENUMERATION, &bytes).is_err());
    }

    #[test]
    fn rejects_a_count_larger_than_the_buffer() {
        let mut bytes = enumeration(TWTY_UINT16, 5, &[0, 1]);
        put(
            &mut bytes,
            offset_of!(Enumeration, num_items),
            &9u32.to_ne_bytes(),
        );
        assert!(current_u16(TWON_ENUMERATION, &bytes).is_err());
    }

    #[test]
    fn rejects_other_item_types() {
        let mut bytes = one_value_u16(1);
        put(&mut bytes, 0, &0x0005u16.to_ne_bytes());
        assert!(current_u16(TWON_ONEVALUE, &bytes).is_err());
    }

    #[test]
    fn rejects_other_containers_and_short_buffers() {
        assert!(current_u16(6, &one_value_u16(1)).is_err());
        assert!(current_u16(TWON_ONEVALUE, &[4, 0]).is_err());
        assert!(current_u16(TWON_ONEVALUE, &[]).is_err());
    }
}
