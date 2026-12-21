const HEADER_SIZE: usize = 110;

const TYPE_MASK: u32 = 0o170000;
const REGULAR: u32 = 0o100000;
const DIRECTORY: u32 = 0o040000;

fn parse_hex(bytes: &[u8]) -> Option<u32> {
    let mut value = 0u32;

    for &byte in bytes {
        let digit = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => return None,
        };

        value = (value << 4) | digit as u32;
    }

    Some(value)
}

fn align4(offset: usize) -> Option<usize> {
    Some(offset.checked_add(3)? & !3)
}

pub fn find_file<'a>(
    archive: &'a [u8],
    path: &[u8],
) -> Option<&'a [u8]> {
    let mut offset = 0usize;
    let mut found = None;

    let path = path.strip_prefix(b"./").unwrap_or(path);

    loop {
        let header_end = offset.checked_add(HEADER_SIZE)?;
        let header = archive.get(offset..header_end)?;

        if &header[..6] != b"070701" {
            return None;
        }

        let mut fields = [0u32; 13];

        for (index, field) in fields.iter_mut().enumerate() {
            let start = 6 + index * 8;

            *field = parse_hex(&header[start..start + 8])?;
        }

        let name_size = fields[11] as usize;
        let file_size = fields[6] as usize;

        if name_size < 2 || fields[12] != 0 {
            return None;
        }

        let name_end = header_end.checked_add(name_size)?;

        let name = archive.get(header_end..name_end)?;

        let name = name.strip_suffix(&[0])?;

        if name.contains(&0) {
            return None;
        }

        let data_start = align4(name_end)?;
        let data_end = data_start.checked_add(file_size)?;

        let data = archive.get(data_start..data_end)?;

        offset = align4(data_end)?;

        if offset > archive.len() {
            return None;
        }

        if name == b"TRAILER!!!" {
            if file_size != 0 {
                return None;
            }

            if archive[offset..].iter().any(|&b| b != 0) {
                return None;
            }

            return found;
        }

        match fields[1] & TYPE_MASK {
            REGULAR if fields[4] == 1 => {
                let name = name.strip_prefix(b"./").unwrap_or(name);

                if name == path {
                    if found.is_some() {
                        return None;
                    }

                    found = Some(data);
                }
            }

            DIRECTORY if file_size == 0 => {}

            _ => return None,
        }
    }
}