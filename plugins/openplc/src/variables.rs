//! `runtime.read` and `runtime.write` on top of the OpenPLC debug protocol. The protocol
//! can force and release variables, not write them once.
use plc_runtime_client::{
    validate_symbols, width, IecValue, ReadRequest, ReadResult, Reading, Symbol, VariableAccess,
    WriteMode, WriteRequest, WriteResult,
};
use plc_runtime_client::{ErrorKind, RpcError};
use serde::Deserialize;

/// Symbols per `runtime.read`; the adapter splits them into debug requests of 64.
pub const MAX_SYMBOLS: u32 = 512;
const DEBUG_BATCH: usize = 64;
const DEBUG_HEADER: usize = 10;

pub fn access() -> VariableAccess {
    VariableAccess {
        read: true,
        subscribe: true,
        max_symbols: MAX_SYMBOLS,
        min_interval_ms: crate::subscribe::MIN_INTERVAL_MS,
        write: true,
        write_modes: vec![WriteMode::Force, WriteMode::Release],
        // OpenPLC's debug protocol is not used for STRING here.
        strings: false,
    }
}

/// Where OpenPLC's debug map places a variable.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Address {
    array: u8,
    element: u16,
}

pub fn read(
    request: &ReadRequest,
    mut debug_read: impl FnMut(&str, &[(u8, u16)]) -> Result<Vec<u8>, RpcError>,
) -> Result<ReadResult, RpcError> {
    validate_symbols(&request.program, &request.symbols, MAX_SYMBOLS as usize)
        .map_err(|error| RpcError::new(ErrorKind::InvalidRequest, error))?;
    check_program(&request.program)?;
    let mut values = Vec::with_capacity(request.symbols.len());
    for chunk in request.symbols.chunks(DEBUG_BATCH) {
        let addresses = chunk.iter().map(address).collect::<Result<Vec<_>, _>>()?;
        let bytes = debug_read(&request.program, &addresses)?;
        values.extend(decode(chunk, &bytes)?);
    }
    Ok(ReadResult {
        program: request.program.clone(),
        values,
        scans: None,
    })
}

/// Forces or releases every target in order. All targets are checked before the first
/// one is sent; a later failure leaves the earlier ones applied.
pub fn write(
    request: &WriteRequest,
    mut debug_force: impl FnMut(&str, (u8, u16), Option<&[u8]>) -> Result<(), RpcError>,
) -> Result<WriteResult, RpcError> {
    request
        .validate()
        .map_err(|error| RpcError::new(ErrorKind::InvalidRequest, error))?;
    check_program(&request.program)?;
    if request.mode == WriteMode::Write {
        return Err(RpcError::new(
            ErrorKind::Unsupported,
            procerion_i18n::tr("OpenPLC can only force and release variables, not write them once"),
        ));
    }
    let targets = request
        .targets
        .iter()
        .map(|target| {
            let value = target
                .typed()
                .map_err(|error| RpcError::new(ErrorKind::InvalidRequest, error))?;
            Ok((address(&target.symbol)?, value.map(|v| v.to_le_bytes())))
        })
        .collect::<Result<Vec<_>, RpcError>>()?;
    for (address, value) in &targets {
        debug_force(&request.program, *address, value.as_deref())?;
    }
    Ok(WriteResult {
        program: request.program.clone(),
    })
}

fn check_program(program: &str) -> Result<(), RpcError> {
    if program.len() != 32 || !program.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(RpcError::new(
            ErrorKind::InvalidRequest,
            procerion_i18n::tr("The program identity is not an OpenPLC build MD5"),
        ));
    }
    Ok(())
}

fn address(symbol: &Symbol) -> Result<(u8, u16), RpcError> {
    serde_json::from_value::<Address>(symbol.address.clone())
        .map(|address| (address.array, address.element))
        .map_err(|_| {
            RpcError::new(
                ErrorKind::InvalidRequest,
                procerion_i18n::format("{} has no valid OpenPLC address", &[&(symbol.path).to_string()]),
            )
        })
}

fn decode(symbols: &[Symbol], bytes: &[u8]) -> Result<Vec<Reading>, RpcError> {
    let widths = symbols
        .iter()
        .map(|symbol| width(&symbol.kind).ok_or(procerion_i18n::format("{} cannot be read", &[&(symbol.path).to_string()])))
        .collect::<Result<Vec<_>, _>>()?;
    if bytes.len() != DEBUG_HEADER + widths.iter().sum::<usize>() {
        return Err(procerion_i18n::tr("The debug data does not match the symbols").into());
    }
    let mut cursor = DEBUG_HEADER;
    symbols
        .iter()
        .zip(widths)
        .map(|(symbol, width)| {
            let value = IecValue::from_le_bytes(&symbol.kind, &bytes[cursor..cursor + width])?;
            cursor += width;
            Ok(Reading {
                path: symbol.path.clone(),
                value,
                quality: None,
                quality_text: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn symbol(path: String, kind: &str, element: u16) -> Symbol {
        Symbol {
            path,
            kind: kind.into(),
            address: json!({"array": 0, "element": element}),
        }
    }

    #[test]
    fn reads_are_split_into_debug_batches_and_typed() {
        let mut symbols: Vec<_> = (0..70)
            .map(|i| symbol(format!("RES0.MAIN.X{i}"), "BOOL", i))
            .collect();
        symbols.push(symbol("RES0.MAIN.COUNT".into(), "LINT", 70));
        let request = ReadRequest {
            program: "a".repeat(32),
            symbols,
        };
        let mut batches = Vec::new();
        let reply = read(&request, |program, addresses| {
            assert_eq!(program, request.program);
            batches.push(addresses.len());
            let mut bytes = vec![0; DEBUG_HEADER];
            for &(_, element) in addresses {
                if element == 70 {
                    bytes.extend(i64::MAX.to_le_bytes());
                } else {
                    bytes.push((element % 2) as u8);
                }
            }
            Ok(bytes)
        })
        .unwrap();
        assert_eq!(batches, [64, 7]);
        plc_runtime_client::check_reply(&request, &reply).unwrap();
        assert_eq!(reply.values[1].value, IecValue::Bool(true));
        assert_eq!(reply.values[70].value, IecValue::Lint(i64::MAX));
    }

    #[test]
    fn forces_are_encoded_little_endian_and_checked_before_the_first_is_sent() {
        use plc_runtime_client::WriteTarget;
        let program = "c".repeat(32);
        let targets = vec![
            WriteTarget::with_value(symbol("A".into(), "INT", 4), IecValue::Int(-20)).unwrap(),
            WriteTarget::with_value(symbol("B".into(), "BOOL", 5), IecValue::Bool(true)).unwrap(),
        ];
        let mut sent = Vec::new();
        let request = WriteRequest {
            program: program.clone(),
            mode: WriteMode::Force,
            targets: targets.clone(),
        };
        let reply = write(&request, |md5, address, value| {
            assert_eq!(md5, program);
            sent.push((address, value.map(<[u8]>::to_vec)));
            Ok(())
        })
        .unwrap();
        assert_eq!(reply.program, program);
        assert_eq!(
            sent,
            [((0, 4), Some(vec![0xec, 0xff])), ((0, 5), Some(vec![1]))]
        );
        let release = WriteRequest {
            mode: WriteMode::Release,
            targets: vec![WriteTarget::release(symbol("A".into(), "INT", 4))],
            ..request.clone()
        };
        let mut released = Vec::new();
        write(&release, |_, address, value| {
            released.push((address, value.is_none()));
            Ok(())
        })
        .unwrap();
        assert_eq!(released, [((0, 4), true)]);
        let mut foreign = request.clone();
        foreign.targets[1].symbol.address = json!({"slot": 1});
        let never = |_: &str, _: (u8, u16), _: Option<&[u8]>| -> Result<(), RpcError> {
            panic!("nothing may be sent")
        };
        assert_eq!(
            write(&foreign, never).unwrap_err().kind,
            Some(ErrorKind::InvalidRequest)
        );
        let once = WriteRequest {
            mode: WriteMode::Write,
            ..request
        };
        assert_eq!(
            write(&once, never).unwrap_err().kind,
            Some(ErrorKind::Unsupported)
        );
    }

    #[test]
    fn foreign_addresses_programs_and_short_replies_are_rejected() {
        let request = |program: &str, address| ReadRequest {
            program: program.into(),
            symbols: vec![Symbol {
                path: "A".into(),
                kind: "INT".into(),
                address,
            }],
        };
        let ok = |_: &str, _: &[(u8, u16)]| Ok(vec![0; DEBUG_HEADER + 2]);
        let md5 = "b".repeat(32);
        assert!(read(&request(&md5, json!({"array":0,"element":1})), ok).is_ok());
        assert!(read(&request("build-1", json!({"array":0,"element":1})), ok).is_err());
        assert!(read(&request(&md5, json!({"slot":1})), ok).is_err());
        assert!(
            read(&request(&md5, json!({"array":0,"element":1})), |_, _| Ok(
                vec![0; DEBUG_HEADER + 1]
            ))
            .is_err()
        );
    }
}
