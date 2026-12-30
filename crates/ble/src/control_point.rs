//! Fitness Machine Control Point (0x2AD9): requests and their responses,
//! from FTMS 1.0, section 4.16.
//!
//! A client writes a request (an op code and its parameter) with a write
//! with response. The machine answers with an indication on the same
//! characteristic: op code 0x80, the op code of the request, a result code,
//! and for some requests a response parameter. Multi-byte fields are
//! little-endian.

use std::fmt;

/// Op code of the response indication.
pub const RESPONSE_OP_CODE: u8 = 0x80;

/// The requests this crate sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlRequest {
    /// 0x00: ask for control. Other requests are refused until it succeeds.
    RequestControl,
    /// 0x01: reset the machine's controllable settings; the machine gives up
    /// control.
    Reset,
    /// 0x04: target resistance level, unitless, in tenths (UINT8 with a
    /// resolution of 0.1 in FTMS 1.0).
    SetTargetResistanceLevel { tenths: u8 },
    /// 0x05: target power in watts (SINT16).
    SetTargetPower { watts: i16 },
    /// 0x07: start or resume.
    StartOrResume,
    /// 0x08 with parameter 0x01: stop.
    Stop,
    /// 0x08 with parameter 0x02: pause.
    Pause,
}

impl ControlRequest {
    pub fn op_code(self) -> u8 {
        match self {
            Self::RequestControl => 0x00,
            Self::Reset => 0x01,
            Self::SetTargetResistanceLevel { .. } => 0x04,
            Self::SetTargetPower { .. } => 0x05,
            Self::StartOrResume => 0x07,
            Self::Stop | Self::Pause => 0x08,
        }
    }

    /// The bytes to write.
    pub fn encode(self) -> Vec<u8> {
        let mut bytes = vec![self.op_code()];
        match self {
            Self::RequestControl | Self::Reset | Self::StartOrResume => {}
            Self::SetTargetResistanceLevel { tenths } => bytes.push(tenths),
            Self::SetTargetPower { watts } => bytes.extend_from_slice(&watts.to_le_bytes()),
            Self::Stop => bytes.push(0x01),
            Self::Pause => bytes.push(0x02),
        }
        bytes
    }

    /// The request in the bytes of [`ControlRequest::encode`].
    pub fn decode(data: &[u8]) -> Option<Self> {
        Some(match *data {
            [0x00] => Self::RequestControl,
            [0x01] => Self::Reset,
            [0x04, tenths] => Self::SetTargetResistanceLevel { tenths },
            [0x05, low, high] => Self::SetTargetPower {
                watts: i16::from_le_bytes([low, high]),
            },
            [0x07] => Self::StartOrResume,
            [0x08, 0x01] => Self::Stop,
            [0x08, 0x02] => Self::Pause,
            _ => return None,
        })
    }
}

impl fmt::Display for ControlRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RequestControl => f.write_str("control"),
            Self::Reset => f.write_str("reset"),
            Self::SetTargetResistanceLevel { tenths } => {
                write!(f, "target resistance {:.1}", f64::from(*tenths) / 10.0)
            }
            Self::SetTargetPower { watts } => write!(f, "target power {watts} W"),
            Self::StartOrResume => f.write_str("start"),
            Self::Stop => f.write_str("stop"),
            Self::Pause => f.write_str("pause"),
        }
    }
}

/// The name of a control point op code.
pub fn op_code_name(op_code: u8) -> &'static str {
    match op_code {
        0x00 => "request control",
        0x01 => "reset",
        0x02 => "set target speed",
        0x03 => "set target inclination",
        0x04 => "set target resistance level",
        0x05 => "set target power",
        0x06 => "set target heart rate",
        0x07 => "start or resume",
        0x08 => "stop or pause",
        0x09 => "set targeted expended energy",
        0x0A => "set targeted number of steps",
        0x0B => "set targeted number of strides",
        0x0C => "set targeted distance",
        0x0D => "set targeted training time",
        0x0E => "set targeted time in two heart rate zones",
        0x0F => "set targeted time in three heart rate zones",
        0x10 => "set targeted time in five heart rate zones",
        0x11 => "set indoor bike simulation parameters",
        0x12 => "set wheel circumference",
        0x13 => "spin down control",
        0x14 => "set targeted cadence",
        RESPONSE_OP_CODE => "response code",
        _ => "reserved",
    }
}

/// The result of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultCode {
    /// 0x01
    Success,
    /// 0x02
    OpCodeNotSupported,
    /// 0x03
    InvalidParameter,
    /// 0x04
    OperationFailed,
    /// 0x05: another client has control, or control was never requested.
    ControlNotPermitted,
    /// Any other value, reserved for future use.
    Reserved(u8),
}

impl ResultCode {
    pub fn from_u8(value: u8) -> Self {
        match value {
            0x01 => Self::Success,
            0x02 => Self::OpCodeNotSupported,
            0x03 => Self::InvalidParameter,
            0x04 => Self::OperationFailed,
            0x05 => Self::ControlNotPermitted,
            other => Self::Reserved(other),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::OpCodeNotSupported => "op code not supported",
            Self::InvalidParameter => "invalid parameter",
            Self::OperationFailed => "operation failed",
            Self::ControlNotPermitted => "control not permitted",
            Self::Reserved(_) => "reserved result code",
        }
    }
}

/// A response indication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlResponse {
    /// Op code of the request this answers.
    pub request_op_code: u8,
    pub result: ResultCode,
    /// Response parameter, for the few requests that have one.
    pub parameter: Vec<u8>,
}

impl ControlResponse {
    /// Decodes an indication. `None` if it is not a response: too short, or
    /// a first byte other than 0x80.
    pub fn decode(data: &[u8]) -> Option<Self> {
        match data {
            [RESPONSE_OP_CODE, request_op_code, result, parameter @ ..] => Some(Self {
                request_op_code: *request_op_code,
                result: ResultCode::from_u8(*result),
                parameter: parameter.to_vec(),
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_encode_per_spec() {
        assert_eq!(ControlRequest::RequestControl.encode(), [0x00]);
        assert_eq!(ControlRequest::Reset.encode(), [0x01]);
        assert_eq!(
            ControlRequest::SetTargetResistanceLevel { tenths: 10 }.encode(),
            [0x04, 0x0A]
        );
        // 250 W is 0x00FA, little-endian.
        assert_eq!(
            ControlRequest::SetTargetPower { watts: 250 }.encode(),
            [0x05, 0xFA, 0x00]
        );
        assert_eq!(
            ControlRequest::SetTargetPower { watts: 1000 }.encode(),
            [0x05, 0xE8, 0x03]
        );
        assert_eq!(ControlRequest::StartOrResume.encode(), [0x07]);
        assert_eq!(ControlRequest::Stop.encode(), [0x08, 0x01]);
        assert_eq!(ControlRequest::Pause.encode(), [0x08, 0x02]);
    }

    #[test]
    fn requests_decode_to_what_they_were() {
        for request in [
            ControlRequest::RequestControl,
            ControlRequest::Reset,
            ControlRequest::SetTargetResistanceLevel { tenths: 10 },
            ControlRequest::SetTargetPower { watts: 1000 },
            ControlRequest::StartOrResume,
            ControlRequest::Stop,
            ControlRequest::Pause,
        ] {
            assert_eq!(ControlRequest::decode(&request.encode()), Some(request));
        }
        assert_eq!(ControlRequest::decode(&[0x05, 0x01]), None);
        assert_eq!(ControlRequest::decode(&[]), None);
    }

    #[test]
    fn response_decodes() {
        assert_eq!(
            ControlResponse::decode(&[0x80, 0x05, 0x01]),
            Some(ControlResponse {
                request_op_code: 0x05,
                result: ResultCode::Success,
                parameter: vec![],
            })
        );
        assert_eq!(
            ControlResponse::decode(&[0x80, 0x00, 0x05]).map(|r| r.result),
            Some(ResultCode::ControlNotPermitted)
        );
        assert_eq!(
            ControlResponse::decode(&[0x80, 0x13, 0x01, 0x10, 0x27]).map(|r| r.parameter),
            Some(vec![0x10, 0x27])
        );
        assert_eq!(
            ControlResponse::decode(&[0x80, 0x07, 0x09]).map(|r| r.result),
            Some(ResultCode::Reserved(0x09))
        );
    }

    #[test]
    fn non_responses_are_rejected() {
        assert_eq!(ControlResponse::decode(&[]), None);
        assert_eq!(ControlResponse::decode(&[0x80, 0x05]), None);
        // An echo of a request is not a response.
        assert_eq!(ControlResponse::decode(&[0x05, 0xFA, 0x00]), None);
    }

    #[test]
    fn names() {
        assert_eq!(op_code_name(0x05), "set target power");
        assert_eq!(op_code_name(0x80), "response code");
        assert_eq!(op_code_name(0x7F), "reserved");
        assert_eq!(ResultCode::InvalidParameter.name(), "invalid parameter");
    }
}
