//! Yahoo decoders exposed to `fuzz/` targets through `__fuzz_pricing`.

use crate::streaming::update::PriceUpdate;
use crate::streaming::yahoo::pricing::PricingData;

/// Decode a Yahoo pricing frame from arbitrary bytes, for `fuzz/fuzz_targets`.
pub fn __fuzz_pricing(bytes: &[u8]) {
    let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes);
    let _ = PricingData::from_base64(&encoded).map(PriceUpdate::from);
    let _ = PricingData::from_base64(&String::from_utf8_lossy(bytes));
}
