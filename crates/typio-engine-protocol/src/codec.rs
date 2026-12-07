use crate::{ProtocolError, Result};

/// Compact big-endian binary encoder for Protocol v2 payloads.
pub(crate) struct Encoder {
    buf: Vec<u8>,
}

impl Encoder {
    pub(crate) fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: Vec::with_capacity(capacity),
        }
    }

    pub(crate) fn into_vec(self) -> Vec<u8> {
        self.buf
    }

    pub(crate) fn put_u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    pub(crate) fn put_bool(&mut self, value: bool) {
        self.buf.push(u8::from(value));
    }

    pub(crate) fn put_u16(&mut self, value: u16) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    pub(crate) fn put_i32(&mut self, value: i32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    pub(crate) fn put_u32(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    pub(crate) fn put_u64(&mut self, value: u64) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    pub(crate) fn put_f64(&mut self, value: f64) {
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    pub(crate) fn put_bytes(&mut self, bytes: &[u8]) {
        let len = u32::try_from(bytes.len()).expect("payload slice exceeds u32::MAX");
        self.put_u32(len);
        self.buf.extend_from_slice(bytes);
    }

    pub(crate) fn put_str(&mut self, value: &str) {
        self.put_bytes(value.as_bytes());
    }

    pub(crate) fn put_opt_str(&mut self, value: Option<&str>) {
        match value {
            Some(s) => {
                self.put_u8(1);
                self.put_str(s);
            }
            None => self.put_u8(0),
        }
    }

    pub(crate) fn put_len(&mut self, len: usize) {
        let len = u32::try_from(len).expect("collection length exceeds u32::MAX");
        self.put_u32(len);
    }
}

/// Bounds-checked big-endian binary decoder for Protocol v2 payloads.
pub(crate) struct Decoder<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Decoder<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or_else(|| ProtocolError::invalid("binary payload length overflow"))?;
        if end > self.bytes.len() {
            return Err(ProtocolError::invalid(format!(
                "truncated binary payload: needed {len} bytes at offset {}, total {}",
                self.offset,
                self.bytes.len()
            )));
        }
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }

    pub(crate) fn get_u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub(crate) fn get_bool(&mut self) -> Result<bool> {
        match self.get_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(ProtocolError::invalid(format!(
                "invalid boolean tag 0x{other:02x}"
            ))),
        }
    }

    pub(crate) fn get_u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }

    pub(crate) fn get_i32(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub(crate) fn get_u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub(crate) fn get_u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub(crate) fn get_f64(&mut self) -> Result<f64> {
        Ok(f64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub(crate) fn get_bytes(&mut self) -> Result<Vec<u8>> {
        let len = self.get_u32()? as usize;
        Ok(self.take(len)?.to_vec())
    }

    pub(crate) fn get_str(&mut self) -> Result<String> {
        let len = self.get_u32()? as usize;
        let slice = self.take(len)?;
        std::str::from_utf8(slice)
            .map(str::to_owned)
            .map_err(|error| ProtocolError::invalid(format!("invalid UTF-8 string: {error}")))
    }

    pub(crate) fn get_opt_str(&mut self) -> Result<Option<String>> {
        match self.get_u8()? {
            0 => Ok(None),
            1 => self.get_str().map(Some),
            other => Err(ProtocolError::invalid(format!(
                "invalid option tag 0x{other:02x}"
            ))),
        }
    }

    pub(crate) fn get_len(&mut self) -> Result<usize> {
        Ok(self.get_u32()? as usize)
    }

    pub(crate) fn finish(self) -> Result<()> {
        if self.offset != self.bytes.len() {
            return Err(ProtocolError::invalid(format!(
                "trailing payload bytes: {} unconsumed",
                self.bytes.len() - self.offset
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_codec_round_trip() {
        let mut enc = Encoder::new();
        enc.put_u8(0xab);
        enc.put_bool(true);
        enc.put_u16(0x1234);
        enc.put_i32(-42);
        enc.put_u32(7);
        enc.put_u64(0xdead_beef_cafe_babe);
        enc.put_f64(3.25);
        enc.put_bytes(&[0, 1, 0xfe, 0xff]);
        enc.put_str("输入法");
        enc.put_opt_str(None);
        enc.put_opt_str(Some("label"));

        let data = enc.into_vec();
        let mut dec = Decoder::new(&data);
        assert_eq!(dec.get_u8().unwrap(), 0xab);
        assert!(dec.get_bool().unwrap());
        assert_eq!(dec.get_u16().unwrap(), 0x1234);
        assert_eq!(dec.get_i32().unwrap(), -42);
        assert_eq!(dec.get_u32().unwrap(), 7);
        assert_eq!(dec.get_u64().unwrap(), 0xdead_beef_cafe_babe);
        assert_eq!(dec.get_f64().unwrap(), 3.25);
        assert_eq!(dec.get_bytes().unwrap(), vec![0, 1, 0xfe, 0xff]);
        assert_eq!(dec.get_str().unwrap(), "输入法");
        assert_eq!(dec.get_opt_str().unwrap(), None);
        assert_eq!(dec.get_opt_str().unwrap().as_deref(), Some("label"));
        dec.finish().unwrap();
    }

    #[test]
    fn rejects_truncation_invalid_tags_and_trailing_bytes() {
        assert!(Decoder::new(&[0, 0]).get_u32().is_err());
        assert!(Decoder::new(&[2]).get_bool().is_err());
        assert!(Decoder::new(&[2]).get_opt_str().is_err());
        let dec = Decoder::new(&[1]);
        assert!(dec.finish().is_err());
    }
}
