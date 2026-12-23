fn main() -> std::process::ExitCode {
    st_paddleocr::run(st_paddleocr::Models {
        budget: std::time::Duration::from_secs(54),
        detector: include_bytes!("../../target/paddle/PP-OCRv6_det_medium.onnx"),
        recognizer: include_bytes!("../../target/paddle/PP-OCRv6_rec_medium.onnx"),
    })
}
