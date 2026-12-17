use sha2::{Digest, Sha256};
use std::{env, fs, path::Path, process::Command};

// RapidOCR v3.10.0 PP-OCRv5 Mobile ONNX conversions. The dictionary is
// embedded in the recognition model's "character" metadata.
const MODELS: [(&str, &str); 2] = [
    (
        "det",
        "4d97c44a20d30a81aad087d6a396b08f786c4635742afc391f6621f5c6ae78ae",
    ),
    (
        "rec",
        "5825fc7ebf84ae7a412be049820b4d86d77620f204a041697b0494669b1742c5",
    ),
];

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    let dir = Path::new("target/paddle");
    fs::create_dir_all(dir)?;
    for (kind, sha) in MODELS {
        let file = dir.join(format!("{kind}.onnx"));
        println!("cargo:rerun-if-changed={}", file.display());
        if !file.exists() {
            assert_ne!(
                env::var("CARGO_NET_OFFLINE").as_deref(),
                Ok("true"),
                "missing {}",
                file.display()
            );
            let url = format!(
                "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv5/{kind}/ch_PP-OCRv5_{kind}_mobile.onnx"
            );
            let temp = file.with_extension(format!("{}.part", std::process::id()));
            let result = Command::new("curl.exe")
                .args([
                    "--disable",
                    "--proto",
                    "=https",
                    "-fsSL",
                    "--retry",
                    "2",
                    "--max-time",
                    "150",
                    "-o",
                ])
                .arg(&temp)
                .arg(url)
                .status()?;
            assert!(result.success(), "download failed for {}", file.display());
            verify(&temp, sha)?;
            fs::rename(temp, &file)?;
        } else {
            verify(&file, sha)?;
        }
    }
    Ok(())
}

fn verify(file: &Path, expected: &str) -> std::io::Result<()> {
    let hash = Sha256::digest(fs::read(file)?);
    assert_eq!(
        format!("{hash:x}"),
        expected,
        "model checksum mismatch: {}",
        file.display()
    );
    Ok(())
}
