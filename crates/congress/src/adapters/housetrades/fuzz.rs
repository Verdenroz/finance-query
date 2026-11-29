//! Hooks into the PDF parsers for `fuzz/` and `benches/`.

/// Parse PDF text lines from arbitrary bytes, for `fuzz/fuzz_targets`.
///
/// Not part of the public API. Requires the `fuzzing` feature, which no normal
/// build enables.
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub fn __fuzz_pdf_extract_lines(bytes: Vec<u8>) -> Option<Vec<String>> {
    super::pdf::extract_lines(bytes).ok()
}

/// Drive the PDF parsers that need no decryption, for `fuzz/fuzz_targets`.
///
/// Not part of the public API. Requires the `fuzzing` feature.
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub fn __fuzz_pdf_unencrypted(bytes: &[u8]) {
    super::pdf::fuzz_unencrypted(bytes);
}

/// Extract the text lines of a House PTR disclosure PDF.
#[cfg(feature = "bench-internals")]
pub fn house_ptr_lines(pdf: &[u8]) -> Option<Vec<String>> {
    super::pdf::extract_lines(pdf.to_vec()).ok()
}
