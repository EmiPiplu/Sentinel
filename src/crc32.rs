pub struct Crc32 {
    state: u32,
}

impl Crc32 {
    pub const fn new() -> Self {
        Self {
            state: 0xFFFF_FFFF,
        }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.state ^= byte as u32;

            for _ in 0..8 {
                if self.state & 1 != 0 {
                    self.state =
                        (self.state >> 1) ^ 0xEDB8_8320;
                } else {
                    self.state >>= 1;
                }
            }
        }
    }

    pub fn finish(self) -> u32 {
        self.state ^ 0xFFFF_FFFF
    }
}

pub fn self_test() -> bool {
    let mut crc = Crc32::new();

    crc.update(b"1234");
    crc.update(b"56789");

    crc.finish() == 0xCBF4_3926
}