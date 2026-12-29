//! A serial port for the Modbus RTU master (runtime v0.23.0): `procerion_serial` with the
//! silence between frames.
//!
//! On a PFC200 the serial interface's mode (RS-232 or RS-485) is set in the web-based
//! management; this module only sets the line.
use crate::modbus_rtu::{Parity, Port};
use std::time::Duration;

pub struct SerialPort {
    port: procerion_serial::SerialPort,
    /// 3.5 character times: the silence that ends a frame.
    silence: Duration,
}

/// The silence between frames: 3.5 characters of 11 bits, 1.75 ms above 19200 baud.
fn silence(baud: u32) -> Duration {
    if baud > 19200 {
        Duration::from_micros(1750)
    } else {
        Duration::from_micros(38_500_000 / baud as u64 + 1)
    }
}

impl SerialPort {
    pub fn open(name: &str, baud: u32, parity: Parity, stop_bits: u8) -> std::io::Result<Self> {
        let line = procerion_serial::Line { baud, parity, stop_bits, held: false };
        Ok(Self { port: procerion_serial::SerialPort::open(name, &line)?, silence: silence(baud) })
    }
}

impl Port for SerialPort {
    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        std::thread::sleep(self.silence);
        self.port.discard_input();
        self.port.send(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], timeout: Duration) -> std::io::Result<usize> {
        self.port.receive(buffer, timeout)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_silence_follows_the_baud_rate() {
        assert_eq!(super::silence(9600).as_micros(), 4011);
        assert_eq!(super::silence(19200).as_micros(), 2006);
        assert_eq!(super::silence(115200).as_micros(), 1750);
    }

    #[test]
    fn a_missing_port_says_so() {
        let name = if cfg!(windows) { "COM250" } else { "/dev/procerion-no-such-tty" };
        assert!(super::SerialPort::open(name, 19200, crate::modbus_rtu::Parity::Even, 1).is_err());
    }
}
