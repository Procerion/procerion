//! Read-only Modbus TCP foundation. No write function codes are exposed.
pub mod wago;
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    Coils = 1,
    DiscreteInputs = 2,
    HoldingRegisters = 3,
    InputRegisters = 4,
}
impl Function {
    pub fn parse(value: u8) -> Result<Self, String> {
        match value {
            1 => Ok(Self::Coils),
            2 => Ok(Self::DiscreteInputs),
            3 => Ok(Self::HoldingRegisters),
            4 => Ok(Self::InputRegisters),
            _ => Err("Only read functions 1, 2, 3 and 4 are supported".into()),
        }
    }
    fn bits(self) -> bool {
        matches!(self, Self::Coils | Self::DiscreteInputs)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Request {
    pub transaction: u16,
    pub unit: u8,
    pub function: Function,
    pub address: u16,
    pub count: u16,
}
impl Request {
    pub fn validate(self) -> Result<(), String> {
        let maximum = if self.function.bits() { 2000 } else { 125 };
        if self.count == 0 || self.count > maximum {
            return Err(format!("Read count must be 1..={maximum}"));
        }
        if u32::from(self.address) + u32::from(self.count) > 65536 {
            return Err("Address range exceeds 65535".into());
        }
        Ok(())
    }
    pub fn encode(self) -> Result<[u8; 12], String> {
        self.validate()?;
        let mut bytes = [0; 12];
        bytes[0..2].copy_from_slice(&self.transaction.to_be_bytes());
        bytes[4..6].copy_from_slice(&6u16.to_be_bytes());
        bytes[6] = self.unit;
        bytes[7] = self.function as u8;
        bytes[8..10].copy_from_slice(&self.address.to_be_bytes());
        bytes[10..12].copy_from_slice(&self.count.to_be_bytes());
        Ok(bytes)
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Values {
    Bits(Vec<bool>),
    Registers(Vec<u16>),
}
fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// Validate the entire ADU, including transaction, protocol, unit and exact payload length.
pub fn decode(request: Request, bytes: &[u8]) -> io::Result<Values> {
    request.validate().map_err(invalid)?;
    if bytes.len() < 9 || bytes.len() > 260 {
        return Err(invalid("Invalid Modbus TCP response size"));
    }
    let word = |index| u16::from_be_bytes([bytes[index], bytes[index + 1]]);
    if word(0) != request.transaction || word(2) != 0 || bytes[6] != request.unit {
        return Err(invalid("Transaction, protocol or unit mismatch"));
    }
    if usize::from(word(4)) + 6 != bytes.len() {
        return Err(invalid("MBAP length mismatch"));
    }
    if bytes[7] == request.function as u8 | 0x80 {
        if bytes.len() != 9 {
            return Err(invalid("Invalid exception response"));
        }
        return Err(invalid(format!("Modbus exception 0x{:02X}", bytes[8])));
    }
    if bytes[7] != request.function as u8 {
        return Err(invalid("Function code mismatch"));
    }
    let expected = if request.function.bits() {
        usize::from(request.count).div_ceil(8)
    } else {
        usize::from(request.count) * 2
    };
    if usize::from(bytes[8]) != expected || bytes.len() != expected + 9 {
        return Err(invalid("Response byte count mismatch"));
    }
    if request.function.bits() {
        Ok(Values::Bits(
            (0..usize::from(request.count))
                .map(|index| bytes[9 + index / 8] & (1 << (index % 8)) != 0)
                .collect(),
        ))
    } else {
        Ok(Values::Registers(
            bytes[9..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|word| u16::from_be_bytes([word[0], word[1]]))
                .collect(),
        ))
    }
}

/// One bounded read on a fresh connection. No retries, polling or background traffic.
pub fn read_once(endpoint: SocketAddr, request: Request, timeout: Duration) -> io::Result<Values> {
    if timeout.is_zero() || timeout > Duration::from_secs(30) {
        return Err(invalid(
            "Timeout must be greater than zero and at most 30 seconds",
        ));
    }
    let bytes = request.encode().map_err(invalid)?;
    let mut stream = TcpStream::connect_timeout(&endpoint, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.write_all(&bytes)?;
    let deadline = std::time::Instant::now() + timeout;
    let mut frame = vec![0; 7];
    read_until_deadline(&mut stream, &mut frame, deadline)?;
    let length = usize::from(u16::from_be_bytes([frame[4], frame[5]]));
    if !(3..=254).contains(&length) {
        return Err(invalid("Invalid MBAP length"));
    }
    frame.resize(length + 6, 0);
    read_until_deadline(&mut stream, &mut frame[7..], deadline)?;
    decode(request, &frame)
}
fn read_until_deadline(
    stream: &mut TcpStream,
    mut target: &mut [u8],
    deadline: std::time::Instant,
) -> io::Result<()> {
    while !target.is_empty() {
        let remaining = deadline
            .checked_duration_since(std::time::Instant::now())
            .filter(|duration| !duration.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Modbus response timeout"))?;
        stream.set_read_timeout(Some(remaining))?;
        match stream.read(target) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Incomplete Modbus response",
                ))
            }
            Ok(count) => {
                target = &mut target[count..];
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(function: Function, count: u16) -> Request {
        Request {
            transaction: 7,
            unit: 1,
            function,
            address: 0,
            count,
        }
    }
    #[test]
    fn request_is_zero_based_big_endian_and_rejects_write_codes_and_overflow() {
        assert_eq!(
            request(Function::InputRegisters, 2).encode().unwrap(),
            [0, 7, 0, 0, 0, 6, 1, 4, 0, 0, 0, 2]
        );
        for code in [5, 6, 15, 16, 23] {
            assert!(Function::parse(code).is_err());
        }
        assert!(request(Function::HoldingRegisters, 126).validate().is_err());
        assert!(Request {
            address: 65535,
            ..request(Function::Coils, 2)
        }
        .validate()
        .is_err());
    }
    #[test]
    fn payloads_decode_bits_lsb_first_and_unsigned_registers() {
        assert_eq!(
            decode(
                request(Function::DiscreteInputs, 9),
                &[0, 7, 0, 0, 0, 5, 1, 2, 2, 0x81, 1]
            )
            .unwrap(),
            Values::Bits(vec![
                true, false, false, false, false, false, false, true, true
            ])
        );
        assert_eq!(
            decode(
                request(Function::InputRegisters, 2),
                &[0, 7, 0, 0, 0, 7, 1, 4, 4, 0x80, 0, 0xFF, 0xFF]
            )
            .unwrap(),
            Values::Registers(vec![32768, 65535])
        );
    }
    #[test]
    fn malformed_and_exception_frames_are_not_values() {
        let valid = [0, 7, 0, 0, 0, 5, 1, 3, 2, 0, 42];
        for index in [0, 2, 4, 6, 7, 8] {
            let mut frame = valid;
            frame[index] ^= 1;
            assert!(decode(request(Function::HoldingRegisters, 1), &frame).is_err());
        }
        assert!(decode(
            request(Function::HoldingRegisters, 1),
            &[0, 7, 0, 0, 0, 3, 1, 0x83, 2]
        )
        .unwrap_err()
        .to_string()
        .contains("0x02"));
        for end in 0..valid.len() {
            assert!(decode(request(Function::HoldingRegisters, 1), &valid[..end]).is_err());
        }
    }
    #[test]
    fn local_fixture_handles_fragmented_tcp_response() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = server.local_addr().unwrap();
        let thread = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut received = [0; 12];
            socket.read_exact(&mut received).unwrap();
            assert_eq!(
                received,
                request(Function::HoldingRegisters, 1).encode().unwrap()
            );
            for part in [&[0, 7, 0][..], &[0, 0, 5, 1, 3][..], &[2, 0, 42][..]] {
                socket.write_all(part).unwrap();
            }
        });
        assert_eq!(
            read_once(
                endpoint,
                request(Function::HoldingRegisters, 1),
                Duration::from_secs(2)
            )
            .unwrap(),
            Values::Registers(vec![42])
        );
        thread.join().unwrap();
    }
}
