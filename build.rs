fn main() {
    // exe 图标：Windows MSVC 工具链下 embed-resource 调用 rc 编译。
    #[cfg(windows)]
    {
        let _ = embed_resource::compile("assets/app.rc", embed_resource::NONE);
    }
}
