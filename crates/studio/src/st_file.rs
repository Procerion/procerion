use std::{io::Read, path::Path};
pub fn read(path: &Path) -> Result<String, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 1_048_576 {
        return Err("ST file exceeds 1 MiB.".into());
    }
    let source =
        String::from_utf8(bytes).map_err(|_| "ST files must use UTF-8 encoding.".to_string())?;
    let source = source.trim_start_matches('\u{feff}').to_owned();
    if source.contains('\0') {
        return Err("ST file contains binary/NUL data.".into());
    }
    Ok(source)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf8_bom_is_supported_and_binary_or_oversized_files_are_rejected() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/st-file-tests");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{}.st", std::process::id()));
        std::fs::write(&path, "\u{feff}PROGRAM Main\n(* æøå *)\nEND_PROGRAM").unwrap();
        assert!(read(&path).unwrap().starts_with("PROGRAM Main"));
        std::fs::write(&path, b"A\0B").unwrap();
        assert!(read(&path).is_err());
        std::fs::write(&path, [255, 255]).unwrap();
        assert!(read(&path).is_err());
        std::fs::write(&path, vec![b'X'; 1_048_577]).unwrap();
        assert!(read(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
