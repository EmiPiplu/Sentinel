#[derive(Clone, Copy, Default)]
pub struct PciNames<'a> {
    pub vendor: Option<&'a str>,
    pub device: Option<&'a str>,

    pub subsystem_vendor: Option<&'a str>,
    pub subsystem: Option<&'a str>,
}

pub struct Database<'a> {
    text: &'a str,
}

fn parse_subsystem_record(
    line: &str,
) -> Option<(u16, u16, &str)> {
    let vendor_text = line.get(..4)?;

    if !vendor_text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }

    let vendor =
        u16::from_str_radix(vendor_text, 16).ok()?;

    let remainder = line.get(4..)?;

    if !remainder.as_bytes().first()?.is_ascii_whitespace() {
        return None;
    }

    let (device, name) =
        parse_record(remainder.trim_start())?;

    Some((vendor, device, name))
}

fn parse_record(line: &str) -> Option<(u16, &str)> {
    let bytes = line.as_bytes();

    if bytes.len() < 6 {
        return None;
    }

    if !bytes[..4].iter().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }

    if !bytes[4].is_ascii_whitespace() {
        return None;
    }

    let id = u16::from_str_radix(&line[..4], 16).ok()?;

    let name = line[5..].trim();

    if name.is_empty() || name.chars().any(|c| c.is_control()) {
        return None;
    }

    Some((id, name))
}

impl<'a> Database<'a> {
    pub fn new(bytes: &'a [u8]) -> Option<Self> {
        let text = core::str::from_utf8(bytes).ok()?;

        if !text.lines().any(|line| parse_record(line).is_some()) {
            return None;
        }

        Some(Self { text })
    }

	pub fn lookup_full(
		&self,
		vendor_id: u16,
		device_id: u16,
		subsystem_ids: Option<(u16, u16)>,
	) -> PciNames<'a> {
		let mut result = self.lookup(vendor_id, device_id);

		let Some((subsystem_vendor, subsystem_id)) =
			subsystem_ids
		else {
			return result;
		};

		let mut matching_vendor = false;
		let mut matching_device = false;

		let text = self.text;

		for line in text.lines() {
			if line.is_empty() || line.starts_with('#') {
				continue;
			}

			if line.starts_with("C ") {
				break;
			}

			// Subsystem record.
			if let Some(record) = line.strip_prefix("\t\t") {
				if matching_vendor && matching_device {
					if let Some((vendor, id, name)) =
						parse_subsystem_record(record)
					{
						if vendor == subsystem_vendor
							&& id == subsystem_id
						{
							result.subsystem = Some(name);
						}
					}
				}

				continue;
			}

			// Device record.
			if let Some(record) = line.strip_prefix('\t') {
				matching_device = false;

				if matching_vendor {
					if let Some((id, _)) = parse_record(record) {
						matching_device = id == device_id;
					}
				}

				continue;
			}

			// Vendor record.
			matching_vendor = false;
			matching_device = false;

			if let Some((id, name)) = parse_record(line) {
				matching_vendor = id == vendor_id;

				if id == subsystem_vendor {
					result.subsystem_vendor = Some(name);
				}
			}
		}

		result
	}

    pub fn lookup(
        &self,
        vendor_id: u16,
        device_id: u16,
    ) -> PciNames<'a> {
        let mut result = PciNames::default();

        let mut matching_vendor = false;

        let text = self.text;

        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            // End of vendor/device entries.
            if line.starts_with("C ") {
                break;
            }

            // Ignore subsystem records for now.
            if line.starts_with("\t\t") {
                continue;
            }

            // Device record.
            if let Some(record) = line.strip_prefix('\t') {
                if !matching_vendor {
                    continue;
                }

                if let Some((id, name)) = parse_record(record) {
                    if id == device_id {
                        result.device = Some(name);
                        break;
                    }
                }

                continue;
            }

            // Vendor record.
            if let Some((id, name)) = parse_record(line) {
                if matching_vendor {
                    break;
                }

                if id == vendor_id {
                    matching_vendor = true;
                    result.vendor = Some(name);
                }
            } else {
                matching_vendor = false;
            }
        }

        result
    }
}