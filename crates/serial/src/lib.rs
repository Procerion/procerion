// SPDX-License-Identifier: MIT OR Apache-2.0
//! Serial ports: 8 data bits, the parity and stop bits given, raw, no flow control. termios on
//! Linux and macOS (`/dev/ttyO0`, `/dev/ttyUSB0`), the Win32 communications API on Windows
//! (`COM3`). Used by the runtime's Modbus RTU master and the measuring instruments.
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Parity {
    None,
    #[default]
    Even,
    Odd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// 1200 to 115200.
    pub baud: u32,
    pub parity: Parity,
    pub stop_bits: u8,
    /// Holds DTR and RTS on (Windows; a Unix port does it by itself): many instruments answer
    /// only then, and an optical adapter takes its power from them.
    pub held: bool,
}

pub struct SerialPort {
    file: std::fs::File,
}

impl SerialPort {
    pub fn open(name: &str, line: &Line) -> std::io::Result<Self> {
        Ok(Self {
            file: platform::open(name, line)?,
        })
    }

    /// Forgets what has arrived and was not read.
    pub fn discard_input(&self) {
        platform::discard_input(&self.file);
    }

    pub fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        self.file.write_all(bytes)?;
        self.file.flush()
    }

    /// Reads what has arrived, waiting at most `timeout` for the first byte; 0 when none came.
    pub fn receive(&mut self, buffer: &mut [u8], timeout: Duration) -> std::io::Result<usize> {
        platform::receive(&mut self.file, buffer, timeout)
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::os::unix::io::AsRawFd;

    fn speed(baud: u32) -> std::io::Result<libc::speed_t> {
        Ok(match baud {
            1200 => libc::B1200,
            2400 => libc::B2400,
            4800 => libc::B4800,
            9600 => libc::B9600,
            19200 => libc::B19200,
            38400 => libc::B38400,
            57600 => libc::B57600,
            115200 => libc::B115200,
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("baud {baud}"),
                ))
            }
        })
    }

    pub fn open(name: &str, line: &Line) -> std::io::Result<std::fs::File> {
        use std::os::unix::fs::OpenOptionsExt;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
            .open(name)?;
        let fd = file.as_raw_fd();
        // SAFETY: plain termios calls on the descriptor just opened.
        unsafe {
            let mut tio: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut tio) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            libc::cfmakeraw(&mut tio);
            tio.c_cflag &=
                !(libc::CSIZE | libc::PARENB | libc::PARODD | libc::CSTOPB | libc::CRTSCTS);
            tio.c_cflag |= libc::CS8 | libc::CLOCAL | libc::CREAD;
            match line.parity {
                Parity::None => {}
                Parity::Even => tio.c_cflag |= libc::PARENB,
                Parity::Odd => tio.c_cflag |= libc::PARENB | libc::PARODD,
            }
            if line.stop_bits == 2 {
                tio.c_cflag |= libc::CSTOPB;
            }
            tio.c_iflag &= !(libc::IXON | libc::IXOFF | libc::IXANY);
            tio.c_cc[libc::VMIN] = 0;
            tio.c_cc[libc::VTIME] = 0;
            let speed = speed(line.baud)?;
            libc::cfsetispeed(&mut tio, speed);
            libc::cfsetospeed(&mut tio, speed);
            if libc::tcsetattr(fd, libc::TCSANOW, &tio) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            libc::tcflush(fd, libc::TCIOFLUSH);
        }
        Ok(file)
    }

    pub fn discard_input(file: &std::fs::File) {
        // SAFETY: flushes the descriptor's input queue.
        unsafe {
            libc::tcflush(file.as_raw_fd(), libc::TCIFLUSH);
        }
    }

    pub fn receive(
        file: &mut std::fs::File,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> std::io::Result<usize> {
        use std::io::Read;
        let mut poll = libc::pollfd {
            fd: file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        // SAFETY: one pollfd for the descriptor.
        let ready = unsafe { libc::poll(&mut poll, 1, ms) };
        if ready < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if ready == 0 {
            return Ok(0);
        }
        match file.read(buffer) {
            Ok(n) => Ok(n),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(0),
            Err(error) => Err(error),
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Devices::Communication::{
        GetCommState, PurgeComm, SetCommState, SetCommTimeouts, COMMTIMEOUTS, DCB, EVENPARITY,
        NOPARITY, ODDPARITY, ONESTOPBIT, PURGE_RXCLEAR, TWOSTOPBITS,
    };

    fn handle(file: &std::fs::File) -> windows_sys::Win32::Foundation::HANDLE {
        file.as_raw_handle() as _
    }

    pub fn open(name: &str, line: &Line) -> std::io::Result<std::fs::File> {
        // COM10 and above only open with the device prefix; it works for all.
        let path = if name.starts_with(r"\\.\") {
            name.to_string()
        } else {
            format!(r"\\.\{name}")
        };
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)?;
        // SAFETY: the DCB is filled by GetCommState and changed in its documented fields.
        unsafe {
            let mut dcb: DCB = std::mem::zeroed();
            dcb.DCBlength = std::mem::size_of::<DCB>() as u32;
            if GetCommState(handle(&file), &mut dcb) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            dcb.BaudRate = line.baud;
            dcb.ByteSize = 8;
            dcb.Parity = match line.parity {
                Parity::None => NOPARITY,
                Parity::Even => EVENPARITY,
                Parity::Odd => ODDPARITY,
            };
            dcb.StopBits = if line.stop_bits == 2 {
                TWOSTOPBITS
            } else {
                ONESTOPBIT
            };
            // fBinary, and fParity when there is parity; no flow control. fDtrControl and
            // fRtsControl on when the lines are to be held.
            dcb._bitfield = 1
                | if line.parity == Parity::None { 0 } else { 2 }
                | if line.held { 1 << 4 | 1 << 12 } else { 0 };
            if SetCommState(handle(&file), &dcb) == 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        Ok(file)
    }

    pub fn discard_input(file: &std::fs::File) {
        // SAFETY: clears the driver's receive buffer.
        unsafe {
            PurgeComm(handle(file), PURGE_RXCLEAR);
        }
    }

    pub fn receive(
        file: &mut std::fs::File,
        buffer: &mut [u8],
        timeout: Duration,
    ) -> std::io::Result<usize> {
        use std::io::Read;
        // Returns what has arrived, or waits up to the timeout for the first byte.
        let timeouts = COMMTIMEOUTS {
            ReadIntervalTimeout: u32::MAX,
            ReadTotalTimeoutMultiplier: u32::MAX,
            ReadTotalTimeoutConstant: timeout.as_millis().clamp(1, u32::MAX as u128 - 1) as u32,
            WriteTotalTimeoutMultiplier: 0,
            WriteTotalTimeoutConstant: 1000,
        };
        // SAFETY: sets the timeouts of the port just opened.
        if unsafe { SetCommTimeouts(handle(file), &timeouts) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        file.read(buffer)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_missing_port_says_so() {
        let name = if cfg!(windows) {
            "COM250"
        } else {
            "/dev/procerion-no-such-tty"
        };
        let line = super::Line {
            baud: 19200,
            parity: super::Parity::Even,
            stop_bits: 1,
            held: true,
        };
        assert!(super::SerialPort::open(name, &line).is_err());
    }
}
