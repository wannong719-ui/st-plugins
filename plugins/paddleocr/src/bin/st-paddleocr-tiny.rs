fn main() -> std::process::ExitCode {
    st_paddleocr::run(st_paddleocr::Models {
        budget: std::time::Duration::from_secs(14),
        detector: include_bytes!("../../target/paddle/PP-OCRv6_det_tiny.onnx"),
        recognizer: include_bytes!("../../target/paddle/PP-OCRv6_rec_tiny.onnx"),
    })
}
