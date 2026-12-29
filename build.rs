fn main() {
    println!("cargo:rerun-if-changed=native/gpu.cpp");
    let cuda = ["CUDA_PATH_V12_9", "CUDA_PATH"].iter().find_map(|k| std::env::var(k).ok()).unwrap_or(r"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.9".into());
    cc::Build::new().cpp(true).std("c++17").file("native/gpu.cpp").include("vendor/tensorrt/include").include(format!(r"{cuda}\include"))
        .flag("/EHsc").flag("/utf-8").warnings(false).define("NOMINMAX", None).define("WIN32_LEAN_AND_MEAN", None).compile("mynah_gpu");
    println!(r"cargo:rustc-link-search=native={cuda}\lib\x64");
    println!("cargo:rustc-link-lib=cuda");
    // The driver is looked up when first used, so the app can start and explain itself on a PC without one.
    println!("cargo:rustc-link-lib=delayimp");
    println!("cargo:rustc-link-arg=/DELAYLOAD:nvcuda.dll");
    println!("cargo:rerun-if-changed=assets/app.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/app.ico").set("FileDescription", "Mynah").set("ProductName", "Mynah");
    r.compile().expect("app icon");
}
