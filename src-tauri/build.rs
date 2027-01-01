use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        link_clang_runtime_for_metal_availability_checks();
        build_media_adapter();
    }
    stage_transcribe_libs();
    tauri_build::build()
}

fn build_media_adapter() {
    println!("cargo:rerun-if-changed=../scripts/build-media-adapter.sh");
    println!("cargo:rerun-if-changed=../vendor/mediaremote-adapter");
    let status = Command::new("sh").arg("../scripts/build-media-adapter.sh").status();
    assert!(
        status.is_ok_and(|status| status.success()),
        "building the media adapter from vendor/mediaremote-adapter failed"
    );
}

fn link_clang_runtime_for_metal_availability_checks() {
    let Ok(output) = Command::new("clang").arg("--print-runtime-dir").output() else {
        return;
    };
    let runtime_dir = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if Path::new(&runtime_dir).join("libclang_rt.osx.a").exists() {
        println!("cargo:rustc-link-search=native={runtime_dir}");
        println!("cargo:rustc-link-lib=static=clang_rt.osx");
    }
}

/// Stage runtime DLLs and dynamic compute backends (Vulkan GPU + per-ISA CPU
/// modules) produced by `transcribe-cpp` when built with `shared` /
/// `dynamic-backends` (used on Windows so installers ship all DLLs next to the
/// executable and automatically fall back to CPU if no Vulkan GPU is present).
fn stage_transcribe_libs() {
    println!("cargo:rerun-if-env-changed=DEP_TRANSCRIBE_CPP_RUNTIME_DIR");
    println!("cargo:rerun-if-env-changed=DEP_TRANSCRIBE_CPP_MODULE_DIR");
    let Some(runtime_dir) = env::var_os("DEP_TRANSCRIBE_CPP_RUNTIME_DIR") else {
        return;
    };

    let dest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("transcribe-libs");
    if dest.exists() {
        let _ = fs::remove_dir_all(&dest);
    }
    fs::create_dir_all(&dest).expect("create resources/transcribe-libs");

    let runtime_dir = PathBuf::from(runtime_dir);
    let copied = copy_libs(&runtime_dir, &dest);
    assert!(
        copied > 0,
        "no runtime libraries found in {}",
        runtime_dir.display()
    );

    if let Some(module_dir) = env::var_os("DEP_TRANSCRIBE_CPP_MODULE_DIR") {
        let module_dir = PathBuf::from(module_dir);
        if module_dir != runtime_dir {
            let modules = copy_libs(&module_dir, &dest);
            assert!(
                modules > 0,
                "no backend modules found in {}",
                module_dir.display()
            );
        }
    }
}

fn copy_libs(src: &Path, dest: &Path) -> usize {
    let mut count = 0;
    for entry in fs::read_dir(src).unwrap_or_else(|e| panic!("read {}: {e}", src.display())) {
        let path = entry.expect("dir entry").path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let is_lib = name.ends_with(".dll")
            || name.ends_with(".dylib")
            || name.ends_with(".so")
            || name.contains(".so.");
        if is_lib {
            fs::copy(&path, dest.join(name)).expect("copy native library");
            count += 1;
        }
    }
    count
}
