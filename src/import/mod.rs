pub mod kasboek_xlsx;
pub mod rabobank;

/// Decode a text file that is either UTF-8 or Windows-1252 (Rabobank exports
/// are the latter).
pub fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}
