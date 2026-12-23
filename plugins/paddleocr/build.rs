use sha2::{Digest, Sha256};
use std::{env, fs, path::Path, process::Command};

// RapidOCR v3.10.0 PP-OCRv6 ONNX conversions. The dictionary is
// embedded in the recognition model's "character" metadata.
const MODELS: [(&str, &str, &str); 6] = [
    (
        "tiny",
        "det",
        "f42c0fbd294d95eac1a550e131b277dac97462c8025fa4b6c3cec1b7894bd3d5",
    ),
    (
        "tiny",
        "rec",
        "e16e242de5937ad92609223f19bc2aff3727ee40b095f996907c24749bad251b",
    ),
    (
        "small",
        "det",
        "090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f",
    ),
    (
        "small",
        "rec",
        "6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884",
    ),
    (
        "medium",
        "det",
        "92078b7355007ccfffcd4c8cd441a3afd4538904d06881b29a155e1e679907c2",
    ),
    (
        "medium",
        "rec",
        "eef444829dbbe18d7fea59a3f6eb75647518d2b3a9568d27c92e42940204894b",
    ),
];

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    let dir = Path::new("target/paddle");
    fs::create_dir_all(dir)?;
    for (tier, kind, sha) in MODELS {
        let filename = format!("PP-OCRv6_{kind}_{tier}.onnx");
        let file = dir.join(&filename);
        println!("cargo:rerun-if-changed={}", file.display());
        if !file.exists() {
            assert_ne!(
                env::var("CARGO_NET_OFFLINE").as_deref(),
                Ok("true"),
                "missing {}",
                file.display()
            );
            let url = format!(
                "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/{kind}/{filename}"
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
