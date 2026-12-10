#![no_main]

use enva_core::vault_crypto;
use enva_core::vault_format;
use libfuzzer_sys::fuzz_target;

// Exercises the real on-disk vault parser and everything reachable from it:
// JSON/schema parsing, metadata validation, base64 salt decoding, canonical
// HMAC payload construction, HMAC verification input, and legacy migration.
fuzz_target!(|data: &[u8]| {
    let Ok(parsed) = vault_format::parse(data) else {
        return;
    };

    let canonical = vault_format::canonical_data(&parsed.file);
    let _ = vault_crypto::compute_hmac(&[0x42u8; 32], &canonical);
    let _ = vault_format::decode_hmac(&parsed.file);

    let mut legacy_file = parsed.file;
    let _ = vault_format::migrate_in_place(&mut legacy_file);
    let _ = vault_format::canonical_data(&legacy_file);
});
