fn main() {
    println!("cargo:rerun-if-changed=assets/anirust.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/anirust.ico")
        .set("ProductName", "AniRust")
        .set("FileDescription", "AniRust")
        .set("OriginalFilename", "AniRust.exe");
    res.compile().expect("compilation des ressources Windows");
}
