#![no_main]

use enva::transfer::{infer_import_format, PortableBundle, TransferFormat};
use libfuzzer_sys::fuzz_target;

// Exercises the real transfer/import parsers: format sniffing (by content and
// by file extension) plus portable-bundle decoding for both JSON and YAML.
fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };

    let _ = TransferFormat::parse(text);
    let _ = infer_import_format(text, None);
    let _ = infer_import_format(text, Some("import.json"));
    let _ = infer_import_format(text, Some("import.yaml"));
    let _ = infer_import_format(text, Some("import.yml"));
    let _ = infer_import_format(text, Some("import.env"));
    let _ = infer_import_format(text, Some("import.txt"));

    let _ = serde_json::from_str::<PortableBundle>(text);
    let _ = serde_norway::from_str::<PortableBundle>(text);
});
