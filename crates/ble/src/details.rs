//! What a device says of its make in the Device Information Service, as far
//! as a session may keep it.
//!
//! Serial Number (0x2A25) and System ID (0x2A23) identify a single unit and
//! are never read. A maker may have put such a number into another text all
//! the same, so a text that may hold one is left out as a whole: see [`text`].

use std::collections::HashMap;

use takeapull_core::device::Details;

use crate::gatt::characteristic as ch;
use crate::unit_number::{has_number, may_be_a_number, number_of, words};

/// What is read, in this order.
pub(crate) const READS: [u16; 4] = [
    ch::MANUFACTURER_NAME,
    ch::MODEL_NUMBER,
    ch::FIRMWARE_REVISION,
    ch::HARDWARE_REVISION,
];

/// In characters. A longer text is no name of a model.
const LONGEST: usize = 40;

/// `name`: what the device calls itself on the air, if that is known.
pub(crate) fn details(reads: &HashMap<u16, Vec<u8>>, name: Option<&str>) -> Details {
    let own = |short| text(reads.get(&short)?, name.unwrap_or_default());
    Details {
        make: own(ch::MANUFACTURER_NAME),
        model: own(ch::MODEL_NUMBER),
        firmware: own(ch::FIRMWARE_REVISION),
        hardware: own(ch::HARDWARE_REVISION),
    }
}

/// `value` as text, or `None` for one that is empty, no plain text or too
/// long, or that holds what may be a serial number or an address.
///
/// A text may repeat all of the name on the air but the number in it: see
/// [`crate::unit_number`].
fn text(value: &[u8], name: &str) -> Option<String> {
    let text = std::str::from_utf8(value).ok()?;
    let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    let plain = !text.is_empty() && !text.chars().any(char::is_control);
    let (lower, name) = (text.to_lowercase(), name.to_lowercase());
    let names_a_unit = match number_of(&name) {
        Some(own) => words(&lower).collect::<String>().contains(own),
        // Any word may be the number then, but for a model in front.
        None => words(&lower).enumerate().any(|(i, own)| {
            let leads = i == 0 && own.starts_with(char::is_alphabetic);
            !leads && may_be_a_number(own)
        }),
    };
    let safe = plain && text.chars().count() <= LONGEST && !names_a_unit && !has_number(&lower);
    safe.then(|| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_models_and_revisions_are_kept() {
        for (value, name) in [
            ("CDZN Tech Co.,Ltd", "H1 01234"),
            ("T2", "T2 01234"),
            ("1.2.5", "T2 01234"),
            ("H10", "Polar H10 12345678"),
            ("HRM200", "HRM200:098765"),
            ("KICKR CORE", "KICKR CORE 1A2B"),
            ("4.12.10", ""),
            ("NEO 2T Smart", "Tacx Neo 2T 12345"),
            ("Feedback-Decade", ""),
            // A model that is in the name too.
            ("D500", "Van Rysel D500 1234"),
            ("H303", "Magene H303 12345"),
            ("HRM200", "Garmin HRM200:098765"),
            ("Edge 1040", "Edge 1040 12345"),
            ("TICKR", "TICKR"),
            ("KICKR CORE", "KICKR CORE"),
            ("HRM200", "HRM200"),
            ("H303", "Magene H303"),
            ("D500", ""),
        ] {
            let kept = text(value.as_bytes(), name);
            assert_eq!(kept.as_deref(), Some(value), "{name}");
        }
        assert_eq!(text(b" T2 \0\0", "").as_deref(), Some("T2"));
    }

    #[test]
    fn what_may_name_one_unit_is_left_out() {
        for (value, name) in [
            // The name itself, and the number in it.
            ("T2 01234", "T2 01234"),
            ("t2 01234 ", "T2 01234"),
            ("T2-01234", "T2 01234"),
            ("KICKR1A2B", "KICKR CORE 1A2B"),
            ("KICKR FACE", "KICKR CORE FACE"),
            // Numbers, addresses.
            ("T2 123456", ""),
            ("SN20231105", ""),
            ("KICKR SN1234", ""),
            ("2023-11-05", ""),
            ("A1B2C3D4", ""),
            ("C0:FF:EE:12:34:56", ""),
            ("c0-ff-ee-ab-cd-e1", ""),
            ("C0 FF EE 12 34 56", ""),
            ("C0.FF.EE.12.34.56", "TICKR"),
            ("T2 C0FF.EE12.3456", "T2 01234"),
            ("CA:FE:BA:BE:FA:CE", "T2 01234"),
            ("T2 1234 5678", "T2 01234"),
            ("KICKR C0FFE1", "KICKR CORE 1A2B"),
            ("KICKR C0FFE1", ""),
            ("T2 12345", ""),
            ("12345", "TICKR"),
            // The name does not say which word is the number.
            ("T2 1234", ""),
            ("TICKR 1A2B", "TICKR"),
            ("1A2B", ""),
            // It may be a model, and it may be a number.
            ("D500", "Van Rysel D500"),
            ("Edge 1040", "Edge"),
            // No names at all.
            ("", ""),
            ("\0\0", ""),
            ("T2\u{7}", ""),
            ("A text that no maker would call a model by", ""),
        ] {
            assert_eq!(text(value.as_bytes(), name), None, "{value:?} of {name:?}");
        }
        assert_eq!(text(&[0x54, 0xFF, 0xFE], ""), None);
    }

    #[test]
    fn what_names_one_unit_is_not_read() {
        assert!(!READS.contains(&ch::SERIAL_NUMBER) && !READS.contains(&ch::SYSTEM_ID));
    }
}
