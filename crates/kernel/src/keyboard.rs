//! Interrupt-driven PS/2 keyboard input through the 8042-compatible controller.
//!
//! Controller ports, status bits, and commands follow OSDev's 8042 reference:
//! https://wiki.osdev.org/I8042_PS/2_Controller

use aunivra_x86_io::{inb, outb};
use core::arch::asm;

const DATA_PORT: u16 = 0x60;
const STATUS_PORT: u16 = 0x64;

const STATUS_OUTPUT_FULL: u8 = 1 << 0;
const STATUS_INPUT_FULL: u8 = 1 << 1;
const STATUS_TIMEOUT: u8 = 1 << 6;
const STATUS_PARITY: u8 = 1 << 7;

const COMMAND_READ_CONFIG: u8 = 0x20;
const COMMAND_WRITE_CONFIG: u8 = 0x60;
const COMMAND_DISABLE_FIRST_PORT: u8 = 0xad;
const COMMAND_DISABLE_SECOND_PORT: u8 = 0xa7;
const COMMAND_TEST_FIRST_PORT: u8 = 0xab;
const COMMAND_ENABLE_FIRST_PORT: u8 = 0xae;

const CONFIG_FIRST_IRQ: u8 = 1 << 0;
const CONFIG_SECOND_IRQ: u8 = 1 << 1;
const CONFIG_FIRST_CLOCK_DISABLED: u8 = 1 << 4;
const CONFIG_TRANSLATION: u8 = 1 << 6;

const DEVICE_ENABLE_SCANNING: u8 = 0xf4;
const DEVICE_ACK: u8 = 0xfa;
const DEVICE_RESEND: u8 = 0xfe;
const DEVICE_RETRIES: usize = 3;
const WAIT_LIMIT: usize = 100_000;

#[derive(Clone, Copy)]
pub struct KeyEvent {
    pub scan_code: u8,
    pub extended: bool,
    pub pressed: bool,
    pub character: Option<u8>,
}

pub enum PollError {
    ControllerUnavailable,
    DataError,
    QueueOverflow,
}

pub struct Keyboard;

impl Keyboard {
    pub fn initialize() -> Option<Self> {
        if read_status() == u8::MAX {
            return None;
        }
        if !write_controller(COMMAND_DISABLE_FIRST_PORT)
            || !write_controller(COMMAND_DISABLE_SECOND_PORT)
        {
            return None;
        }
        if !drain_output() {
            return None;
        }

        if !write_controller(COMMAND_READ_CONFIG) {
            return None;
        }
        let mut config = read_output()?;
        config &= !(CONFIG_FIRST_IRQ | CONFIG_SECOND_IRQ | CONFIG_FIRST_CLOCK_DISABLED);
        config |= CONFIG_TRANSLATION;
        if !write_controller(COMMAND_WRITE_CONFIG) || !write_data(config) {
            return None;
        }

        if !write_controller(COMMAND_TEST_FIRST_PORT) || read_output()? != 0 {
            return None;
        }
        if !write_controller(COMMAND_ENABLE_FIRST_PORT) || !enable_scanning() {
            return None;
        }

        if !write_controller(COMMAND_WRITE_CONFIG) || !write_data(config | CONFIG_FIRST_IRQ) {
            return None;
        }
        // SAFETY: IF remains clear. Capture any byte already in the output
        // register, including one received before the controller IRQ enable.
        unsafe {
            capture_byte();
        }
        super::pic::unmask(1);

        Some(Self)
    }

    pub fn wait_event(&mut self) -> Result<Option<KeyEvent>, PollError> {
        // SAFETY: only this CPU and its IRQ1 handler access the queue. CLI and
        // STI act as compiler barriers for those accesses.
        unsafe {
            asm!("cli", options(nostack));
            let queue_ptr = &raw mut QUEUE;
            let queue = &mut *queue_ptr;
            if let Some(error) = queue.error.take() {
                asm!("sti", options(nostack));
                return Err(error);
            }
            if queue.read == queue.write {
                // STI defers maskable IRQ recognition through the following
                // HLT, so IRQ1 cannot land between the empty check and sleep.
                asm!("sti; hlt", options(nostack));
                return Ok(None);
            }
            let event = queue.events[queue.read];
            queue.read = (queue.read + 1) % QUEUE_SIZE;
            asm!("sti", options(nostack));
            Ok(Some(event))
        }
    }
}

// A single empty slot distinguishes full from empty, so this holds 15 events.
const QUEUE_SIZE: usize = 16;

struct Queue {
    events: [KeyEvent; QUEUE_SIZE],
    read: usize,
    write: usize,
    error: Option<PollError>,
}

static mut QUEUE: Queue = Queue {
    events: [KeyEvent::EMPTY; QUEUE_SIZE],
    read: 0,
    write: 0,
    error: None,
};
static mut DECODER: Decoder = Decoder::new();

unsafe fn capture_byte() {
    let status = read_status();
    // SAFETY: callers run with IF clear on the only boot CPU.
    let queue_ptr = &raw mut QUEUE;
    let queue = unsafe { &mut *queue_ptr };
    if status == u8::MAX {
        queue.error = Some(PollError::ControllerUnavailable);
    } else if status & STATUS_OUTPUT_FULL != 0 {
        let byte = read_data();
        if status & (STATUS_TIMEOUT | STATUS_PARITY) != 0 {
            queue.error = Some(PollError::DataError);
            return;
        }
        // SAFETY: capture_byte runs with maskable interrupts disabled, so the
        // decoder has one writer and cannot be observed mid-update.
        let decoder = &raw mut DECODER;
        if let Some(event) = unsafe { (*decoder).decode(byte) } {
            let next = (queue.write + 1) % QUEUE_SIZE;
            if next == queue.read {
                queue.error = Some(PollError::QueueOverflow);
            } else {
                queue.events[queue.write] = event;
                queue.write = next;
            }
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn keyboard_irq() {
    // SAFETY: the interrupt gate clears IF; the kernel PIC driver owns IRQ1.
    unsafe {
        capture_byte();
    }
    super::pic::eoi(1);
}

fn enable_scanning() -> bool {
    for _ in 0..DEVICE_RETRIES {
        if !write_data(DEVICE_ENABLE_SCANNING) {
            return false;
        }
        match read_output() {
            Some(DEVICE_ACK) => return true,
            Some(DEVICE_RESEND) => continue,
            _ => return false,
        }
    }
    false
}

fn write_controller(value: u8) -> bool {
    if !wait_input_empty() {
        return false;
    }
    write_port(STATUS_PORT, value);
    true
}

fn write_data(value: u8) -> bool {
    if !wait_input_empty() {
        return false;
    }
    write_port(DATA_PORT, value);
    true
}

fn wait_input_empty() -> bool {
    for _ in 0..WAIT_LIMIT {
        let status = read_status();
        if status == u8::MAX {
            return false;
        }
        if status & STATUS_INPUT_FULL == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn read_output() -> Option<u8> {
    for _ in 0..WAIT_LIMIT {
        let status = read_status();
        if status == u8::MAX {
            return None;
        }
        if status & STATUS_OUTPUT_FULL != 0 {
            let value = read_data();
            return (status & (STATUS_TIMEOUT | STATUS_PARITY) == 0).then_some(value);
        }
        core::hint::spin_loop();
    }
    None
}

fn drain_output() -> bool {
    for _ in 0..WAIT_LIMIT {
        let status = read_status();
        if status == u8::MAX {
            return false;
        }
        if status & STATUS_OUTPUT_FULL == 0 {
            return true;
        }
        let _ = read_data();
    }
    false
}

fn read_status() -> u8 {
    // SAFETY: the 8042 status port can be read at any time.
    unsafe { inb(STATUS_PORT) }
}

fn read_data() -> u8 {
    // SAFETY: callers have confirmed the output buffer is full.
    unsafe { inb(DATA_PORT) }
}

fn write_port(port: u16, value: u8) {
    // SAFETY: callers wait for the controller input buffer to become empty.
    unsafe { outb(port, value) };
}

struct Decoder {
    extended: bool,
    pause_bytes: u8,
    left_shift: bool,
    right_shift: bool,
    caps_lock: bool,
    caps_down: bool,
}

impl Decoder {
    const fn new() -> Self {
        Self {
            extended: false,
            pause_bytes: 0,
            left_shift: false,
            right_shift: false,
            caps_lock: false,
            caps_down: false,
        }
    }

    fn decode(&mut self, byte: u8) -> Option<KeyEvent> {
        if self.pause_bytes != 0 {
            self.pause_bytes -= 1;
            return None;
        }
        if byte == 0xe1 {
            self.pause_bytes = 5;
            self.extended = false;
            return None;
        }
        if byte == 0xe0 {
            self.extended = true;
            return None;
        }

        let extended = core::mem::replace(&mut self.extended, false);

        let released = byte & 0x80 != 0;
        let code = byte & 0x7f;
        // Set 1 Print Screen includes E0 2A and E0 AA fake Shift bytes.
        if !extended {
            match code {
                0x2a => self.left_shift = !released,
                0x36 => self.right_shift = !released,
                0x3a if released => self.caps_down = false,
                0x3a if !self.caps_down => {
                    self.caps_lock = !self.caps_lock;
                    self.caps_down = true;
                }
                _ => {}
            }
        }
        Some(KeyEvent {
            scan_code: code,
            extended,
            pressed: !released,
            character: (!released && !extended)
                .then(|| ascii_character(code, self.left_shift || self.right_shift, self.caps_lock))
                .flatten(),
        })
    }
}

impl KeyEvent {
    const EMPTY: Self = Self {
        scan_code: 0,
        extended: false,
        pressed: false,
        character: None,
    };
}

// The 8042 translation bit selects the conventional Set 1 byte stream. The
// table below follows the US layout documented by OSDev's PS/2 Keyboard page.
// https://wiki.osdev.org/PS/2_Keyboard
fn ascii_character(code: u8, shift: bool, caps_lock: bool) -> Option<u8> {
    let unshifted = match code {
        0x02..=0x0b => *b"1234567890".get((code - 0x02) as usize)?,
        0x10..=0x19 => *b"qwertyuiop".get((code - 0x10) as usize)?,
        0x1e..=0x26 => *b"asdfghjkl".get((code - 0x1e) as usize)?,
        0x2c..=0x32 => *b"zxcvbnm".get((code - 0x2c) as usize)?,
        0x39 => b' ',
        0x0c => b'-',
        0x0d => b'=',
        0x1a => b'[',
        0x1b => b']',
        0x27 => b';',
        0x28 => b'\'',
        0x29 => b'`',
        0x2b => b'\\',
        0x33 => b',',
        0x34 => b'.',
        0x35 => b'/',
        _ => return None,
    };
    if unshifted.is_ascii_alphabetic() {
        return Some(if shift ^ caps_lock {
            unshifted.to_ascii_uppercase()
        } else {
            unshifted
        });
    }
    if !shift {
        return Some(unshifted);
    }
    Some(match code {
        0x02..=0x0b => *b"!@#$%^&*()".get((code - 0x02) as usize)?,
        0x0c => b'_',
        0x0d => b'+',
        0x1a => b'{',
        0x1b => b'}',
        0x27 => b':',
        0x28 => b'"',
        0x29 => b'~',
        0x2b => b'|',
        0x33 => b'<',
        0x34 => b'>',
        0x35 => b'?',
        _ => unshifted,
    })
}
