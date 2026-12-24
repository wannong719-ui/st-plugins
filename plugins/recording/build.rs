fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=recording.ico");
    winresource::WindowsResource::new()
        .set_icon("recording.ico")
        .set("FileDescription", "ST 屏幕录制")
        .compile()
}
