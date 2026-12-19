#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Decimal,
    Hex,
    Binary,
}
impl Format {
    pub fn display(self, kind: &str, value: &str) -> String {
        if self == Self::Decimal {
            return value.into();
        }
        let (bits, signed) = match kind {
            "SINT" => (8, true),
            "INT" => (16, true),
            "DINT" => (32, true),
            "LINT" => (64, true),
            "USINT" | "BYTE" => (8, false),
            "UINT" | "WORD" => (16, false),
            "UDINT" | "DWORD" => (32, false),
            "ULINT" | "LWORD" => (64, false),
            _ => return value.into(),
        };
        let Ok(number) = value.parse::<i128>() else {
            return value.into();
        };
        let (min, max) = if signed {
            (-(1_i128 << (bits - 1)), (1_i128 << (bits - 1)) - 1)
        } else {
            (0, (1_i128 << bits) - 1)
        };
        if number < min || number > max {
            return value.into();
        }
        // Show the declared PLC type's exact two's-complement bit pattern.
        let raw = (number & ((1_i128 << bits) - 1)) as u64;
        match self {
            Self::Hex => format!("16#{raw:0width$X}", width = bits / 4),
            Self::Binary => format!("2#{raw:0width$b}", width = bits),
            Self::Decimal => value.into(),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::Format::*;
    #[test]
    fn preserves_declared_width_signedness_and_full_64_bit_range() {
        assert_eq!(Hex.display("SINT", "-1"), "16#FF");
        assert_eq!(Hex.display("INT", "-32768"), "16#8000");
        assert_eq!(
            Hex.display("LINT", "-9223372036854775808"),
            "16#8000000000000000"
        );
        assert_eq!(
            Hex.display("ULINT", "18446744073709551615"),
            "16#FFFFFFFFFFFFFFFF"
        );
        assert_eq!(Binary.display("BYTE", "5"), "2#00000101");
        assert_eq!(Binary.display("INT", "-1"), "2#1111111111111111");
        for (kind, value) in [
            ("BOOL", "TRUE"),
            ("TIME", "1000.000 ms"),
            ("REAL", "3.5"),
            ("BYTE", "256"),
            ("UINT", "-1"),
            ("INT", "bad"),
        ] {
            assert_eq!(Hex.display(kind, value), value);
        }
        assert_eq!(Decimal.display("INT", "-1"), "-1");
    }
}
