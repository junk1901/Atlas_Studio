//! UV를 펼치는 xatlas(C++)를 함께 빌드한다.

fn main() {
    let dir = "vendor/xatlas";
    println!("cargo::rerun-if-changed={dir}");
    cc::Build::new()
        .cpp(true)
        .std("c++14")
        .define("NDEBUG", None)
        .flag_if_supported("/utf-8")
        .files(["xatlas.cpp", "bridge.cpp"].map(|f| format!("{dir}/{f}")))
        .warnings(false)
        .compile("studio_xatlas");
}
