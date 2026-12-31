use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is not set"));
    let repo_root = manifest_dir
        .parent()
        .expect("src-tauri must be inside the repository")
        .to_path_buf();
    let native_src = manifest_dir.join("native");

    for changed in [
        "native/CMakeLists.txt",
        "native/ct2_shim.cpp",
        "native/ct2_shim.h",
    ] {
        println!("cargo:rerun-if-changed={changed}");
    }
    println!("cargo:rerun-if-env-changed=CT2_NATIVE_DIR");

    // Native prerequisites prepared by scripts/prepare-native.ps1 (or a
    // compatible directory selected through CT2_NATIVE_DIR).
    let native_dir = match env::var_os("CT2_NATIVE_DIR") {
        Some(value) if !value.is_empty() => {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                path
            } else {
                repo_root.join(path)
            }
        }
        _ => repo_root.join(".native"),
    };
    let native_include = native_dir.join("include");
    let ct2_include = native_include.clone();
    let sp_include = native_include.join("sentencepiece");
    let ct2_lib = native_dir.join("lib").join("ctranslate2.lib");
    let sp_lib = native_dir.join("lib").join("sentencepiece.lib");
    let ct2_dll = native_dir.join("bin").join("ctranslate2.dll");
    let iomp_dll = native_dir.join("bin").join("libiomp5md.dll");

    let required = [
        (
            ct2_include.join("ctranslate2").join("translator.h"),
            "CTranslate2 headers",
        ),
        (
            sp_include.join("sentencepiece_processor.h"),
            "SentencePiece headers",
        ),
        (ct2_lib.clone(), "CTranslate2 import library"),
        (sp_lib.clone(), "SentencePiece static library"),
        (ct2_dll.clone(), "CTranslate2 runtime DLL"),
        (iomp_dll.clone(), "libiomp5md runtime DLL"),
    ];
    for (path, description) in &required {
        if !path.is_file() {
            panic!(
                "Missing {description} at {}. Run scripts/prepare-native.ps1 first (see README.md).",
                path.display()
            );
        }
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rerun-if-changed={}", native_include.display());

    // CMake 3.31.10 from scripts/.venv is required because CMake 4.x rejects
    // SentencePiece 0.1.99's cmake_minimum_required. Fall back to PATH.
    let venv_cmake = repo_root
        .join("scripts")
        .join(".venv")
        .join("Scripts")
        .join("cmake.exe");
    let cmake = if venv_cmake.is_file() {
        venv_cmake
    } else {
        PathBuf::from("cmake")
    };
    let build_dir = native_src.join("build");
    // MSBuild (invoked by CMake's Visual Studio generator) writes its scratch
    // files under %TEMP%. Keep them inside the repository so the build also
    // works when the process is confined to the workspace and cannot write to
    // the user's global temp directory.
    let build_tmp = build_dir.join("tmp");
    fs::create_dir_all(&build_tmp).unwrap_or_else(|error| {
        panic!("failed to create {}: {error}", build_tmp.display());
    });

    let mut configure = Command::new(&cmake);
    configure
        .env("TEMP", &build_tmp)
        .env("TMP", &build_tmp)
        .env("TMPDIR", &build_tmp)
        .arg("-S")
        .arg(&native_src)
        .arg("-B")
        .arg(&build_dir)
        .arg("-G")
        .arg("Visual Studio 17 2022")
        .arg("-A")
        .arg("x64")
        .arg(format!("-DCT2_INCLUDE_DIR={}", ct2_include.display()))
        .arg(format!("-DSP_INCLUDE_DIR={}", sp_include.display()))
        .arg(format!("-DCT2_IMPORT_LIB={}", ct2_lib.display()))
        .arg(format!("-DSP_LIB={}", sp_lib.display()));
    run(&mut configure, "configure ct2_shim with CMake");

    let mut build = Command::new(&cmake);
    build
        .env("TEMP", &build_tmp)
        .env("TMP", &build_tmp)
        .env("TMPDIR", &build_tmp)
        .arg("--build")
        .arg(&build_dir)
        .arg("--config")
        .arg("Release")
        .arg("--target")
        .arg("ct2_shim");
    run(&mut build, "build ct2_shim with CMake");

    let release_dir = build_dir.join("Release");
    let shim_dll = release_dir.join("ct2_shim.dll");
    let shim_lib = release_dir.join("ct2_shim.lib");
    for path in [&shim_dll, &shim_lib] {
        if !path.is_file() {
            panic!(
                "CMake did not produce {}. Check the CMake output above.",
                path.display()
            );
        }
    }

    println!("cargo:rustc-link-search=native={}", release_dir.display());
    println!("cargo:rustc-link-lib=dylib=ct2_shim");

    // Copy the shim and its runtime DLLs next to the executables Cargo builds
    // (target/<profile> for cargo run, target/<profile>/deps for cargo test)
    // and into src-tauri/native so Tauri can bundle them from there.
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is not set"));
    let profile_dir = out_dir
        .ancestors()
        .find(|path| path.file_name() == Some(OsStr::new("build")))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .expect("OUT_DIR does not have the expected build script layout");
    let deps_dir = profile_dir.join("deps");
    fs::create_dir_all(&deps_dir)
        .unwrap_or_else(|error| panic!("failed to create {}: {error}", deps_dir.display()));

    let runtime_dlls = [
        (&shim_dll, "ct2_shim.dll"),
        (&ct2_dll, "ctranslate2.dll"),
        (&iomp_dll, "libiomp5md.dll"),
    ];
    for (source, file_name) in runtime_dlls {
        for destination_dir in [&native_src, &profile_dir, &deps_dir] {
            copy_if_changed(source, &destination_dir.join(file_name));
        }
    }

    // Run last so the native DLLs are already present in src-tauri/native when
    // tauri-build copies the bundle resources declared in tauri.conf.json.
    tauri_build::build();
}

fn run(command: &mut Command, description: &str) {
    let status = command.status().unwrap_or_else(|error| {
        panic!(
            "failed to {description} ({error}); install Visual Studio 2022 Build Tools or run scripts/prepare-native.ps1"
        )
    });
    if !status.success() {
        panic!("failed to {description}: {status}");
    }
}

fn copy_if_changed(source: &Path, destination: &Path) {
    if let (Ok(source_meta), Ok(destination_meta)) =
        (fs::metadata(source), fs::metadata(destination))
    {
        if source_meta.len() == destination_meta.len()
            && fs::read(source).ok() == fs::read(destination).ok()
        {
            // Do not touch unchanged files: tauri-build watches the copies in
            // src-tauri/native and would otherwise re-run this script forever.
            return;
        }
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|error| panic!("failed to create {}: {error}", parent.display()));
    }
    fs::copy(source, destination).unwrap_or_else(|error| {
        panic!(
            "failed to copy {} to {}: {error}",
            source.display(),
            destination.display()
        )
    });
}
