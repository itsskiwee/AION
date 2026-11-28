//! Standard three-byte PS/2 packets. Positive Y points up.

#[derive(Clone, Copy)]
pub struct PointerEvent {
    pub dx: i16,
    pub dy: i16,
    /// Bits 0..2 are the current left, right and middle button states.
    pub buttons: u8,
}

pub struct Decoder {
    packet: [u8; 3],
    used: usize,
}

impl Decoder {
    pub const fn new() -> Self {
        Self {
            packet: [0; 3],
            used: 0,
        }
    }

    pub fn decode(&mut self, byte: u8) -> Option<PointerEvent> {
        if self.used == 0 && byte & 0x08 == 0 {
            return None;
        }
        self.packet[self.used] = byte;
        self.used += 1;
        if self.used < 3 {
            return None;
        }
        self.used = 0;
        let [flags, x, y] = self.packet;
        // A counter overflow makes that axis unreliable. Still deliver the
        // other axis and button transitions from this complete packet.
        let axis = |low: u8, sign, overflow| {
            if flags & overflow != 0 {
                0
            } else if flags & sign != 0 {
                i16::from(low) - 256
            } else {
                i16::from(low)
            }
        };
        Some(PointerEvent {
            dx: axis(x, 0x10, 0x40),
            dy: axis(y, 0x20, 0x80),
            buttons: flags & 7,
        })
    }
}
