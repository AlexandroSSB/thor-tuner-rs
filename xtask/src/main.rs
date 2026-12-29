// Pure Rust build/check/clean/package/sign/install runner for Thor Tuner RS.
// Usage:
//   cargo run -p xtask -- build [--install]
//   cargo run -p xtask -- check
//   cargo run -p xtask -- clean

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(cmd: &mut Command) {
    let status = cmd.status().unwrap_or_else(|e| panic!("failed to spawn {:?}: {}", cmd, e));
    if !status.success() {
        panic!("command failed ({:?}): {:?}", status, cmd);
    }
}

fn find_files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            find_files(&p, ext, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some(ext) {
            out.push(p);
        }
    }
}

fn replace_between(path: &Path, prefix: &str, suffix: &str, new_val: &str) {
    let Ok(text) = fs::read_to_string(path) else { return };
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(i) = rest.find(prefix) {
        out.push_str(&rest[..i + prefix.len()]);
        rest = &rest[i + prefix.len()..];
        if let Some(j) = rest.find(suffix) {
            out.push_str(new_val);
            out.push_str(suffix);
            rest = &rest[j + suffix.len()..];
        } else {
            out.push_str(rest);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    if out != text {
        let _ = fs::write(path, out);
    }
}

fn numeric_key(name: &str) -> Vec<u32> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok())
        .collect()
}

fn latest_dir_matching(parent: &Path, must_contain: &str) -> Option<PathBuf> {
    let mut candidates: Vec<(Vec<u32>, PathBuf)> = fs::read_dir(parent)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.join(must_contain).exists())
        .map(|p| {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            (numeric_key(name), p)
        })
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    candidates.pop().map(|(_, p)| p)
}

fn find_javac() -> String {
    if let Ok(jh) = env::var("JAVA_HOME") {
        let cand = PathBuf::from(jh).join("bin/javac");
        if cand.exists() {
            return cand.to_string_lossy().into_owned();
        }
    }
    let jdk17 = Path::new("/usr/lib/jvm/java-17-openjdk/bin/javac");
    if jdk17.exists() {
        return jdk17.to_string_lossy().into_owned();
    }
    "javac".to_string()
}

fn find_sdk() -> (PathBuf, PathBuf) {
    let home = env::var("HOME").unwrap_or_default();
    let sdk = env::var("ANDROID_HOME")
        .or_else(|_| env::var("ANDROID_SDK_ROOT"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(home).join("Android/Sdk"));
    let bt = latest_dir_matching(&sdk.join("build-tools"), "d8")
        .unwrap_or_else(|| sdk.join("build-tools/36.0.0"));
    let platform = latest_dir_matching(&sdk.join("platforms"), "android.jar")
        .map(|p| p.join("android.jar"))
        .unwrap_or_else(|| sdk.join("platforms/android-35/android.jar"));
    if !bt.join("d8").exists() {
        panic!("Android build-tools not found under {} (set ANDROID_HOME)", sdk.display());
    }
    if !platform.exists() {
        panic!("Android platform android.jar not found under {} (set ANDROID_HOME)", sdk.display());
    }
    (bt, platform)
}

fn sync_version(root: &Path) -> String {
    let ver = fs::read_to_string(root.join("VERSION"))
        .unwrap_or_else(|_| "1.4.0-rs".into())
        .trim()
        .to_string();
    let nums: Vec<u32> = ver
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    let vcode = nums.first().copied().unwrap_or(1) * 10000
        + nums.get(1).copied().unwrap_or(0) * 100
        + nums.get(2).copied().unwrap_or(0);

    replace_between(&root.join("app/AndroidManifest.xml"), "android:versionCode=\"", "\"", &vcode.to_string());
    replace_between(&root.join("app/AndroidManifest.xml"), "android:versionName=\"", "\"", &ver);
    replace_between(&root.join("app/src/dev/thortuner/rs/DaemonClient.java"), "EXPECTED_VER = \"", "\"", &ver);
    replace_between(&root.join("daemon/src/ipc.rs"), "\\\"ver\\\":\\\"", "\\\"", &ver);
    replace_between(&root.join("daemon/src/ipc.rs"), "Report (", ")", &ver);
    replace_between(&root.join("daemon/src/main.rs"), "panic (", ")", &ver);
    ver
}

fn cmd_check(root: &Path) {
    println!("=== [1/4] cargo test --workspace ===");
    run(Command::new("cargo").current_dir(root).args(["test", "--workspace"]));

    println!("=== [2/4] cargo clippy --workspace -D warnings ===");
    run(Command::new("cargo")
        .current_dir(root)
        .args(["clippy", "--workspace", "--", "-D", "warnings"]));

    println!("=== [3/4] cargo clippy (aarch64-linux-android) -D warnings ===");
    run(Command::new("cargo")
        .current_dir(root)
        .args([
            "clippy",
            "--target",
            "aarch64-linux-android",
            "-p",
            "thortuner-d",
            "-p",
            "thor-jni",
            "-p",
            "thor-core",
            "--",
            "-D",
            "warnings",
        ]));

    println!("=== [4/4] JNI & i18n static sync check ===");
    let jni_src = fs::read_to_string(root.join("jni/src/lib.rs")).unwrap();
    let tc_src = fs::read_to_string(root.join("app/src/dev/thortuner/rs/ThorCore.java")).unwrap();
    let mut jni_exports = BTreeSet::new();
    for line in jni_src.lines() {
        if let Some(rest) = line.split("Java_dev_thortuner_rs_ThorCore_").nth(1) {
            let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            if !name.is_empty() {
                jni_exports.insert(name);
            }
        }
    }
    let mut java_natives = BTreeSet::new();
    for line in tc_src.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("static native ") {
            if let Some(paren) = rest.find('(') {
                if let Some(name) = rest[..paren].split_whitespace().last() {
                    java_natives.insert(name.to_string());
                }
            }
        }
    }
    if jni_exports != java_natives {
        let only_jni: Vec<_> = jni_exports.difference(&java_natives).collect();
        let only_java: Vec<_> = java_natives.difference(&jni_exports).collect();
        panic!("JNI mismatch! only_jni={:?} only_java={:?}", only_jni, only_java);
    }

    let i18n_src = fs::read_to_string(root.join("core/src/i18n.rs")).unwrap();
    let mut i18n_keys = BTreeSet::new();
    for line in i18n_src.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix('"') {
            if let Some(end) = rest.find("\" =>") {
                i18n_keys.insert(rest[..end].to_string());
            }
        }
    }
    let mut javas = Vec::new();
    find_files(&root.join("app/src"), "java", &mut javas);
    let mut missing = BTreeSet::new();
    for jp in &javas {
        let src = fs::read_to_string(jp).unwrap();
        let mut rest = src.as_str();
        while let Some(i) = rest.find("I18n.tr(\"") {
            rest = &rest[i + 9..];
            if let Some(end) = rest.find("\")") {
                let k = &rest[..end];
                if !k.contains('"') && !i18n_keys.contains(k) {
                    missing.insert(k.to_string());
                }
                rest = &rest[end + 2..];
            } else {
                break;
            }
        }
    }
    if !missing.is_empty() {
        panic!("Missing i18n translations ({}): {:?}", missing.len(), missing);
    }
    println!("check OK: {} JNI symbols synced, {} i18n keys, 0 missing I18n.tr", jni_exports.len(), i18n_keys.len());
}

fn cmd_clean(root: &Path) {
    let build = root.join("build");
    if build.exists() {
        fs::remove_dir_all(&build).unwrap();
        println!("Removed {}", build.display());
    } else {
        println!("Nothing to clean.");
    }
}

fn cmd_build(root: &Path, do_install: bool) {
    let ver = sync_version(root);
    let (bt, platform) = find_sdk();
    let javac = find_javac();

    println!(
        "=== [1/4] Building Rust workspace (daemon + libthor_core.so) v{} ===",
        ver
    );
    run(Command::new("cargo")
        .current_dir(root)
        .args(["build", "--release", "--target", "aarch64-linux-android", "-p", "thortuner-d", "-p", "thor-jni"]));

    let bin = root.join("target/aarch64-linux-android/release/thortuner-d");
    let so = root.join("target/aarch64-linux-android/release/libthor_core.so");

    let out = root.join("build");
    let _ = fs::remove_dir_all(&out);
    for d in ["res_flat", "gen", "classes", "dex", "assets", "lib/arm64-v8a", "theme_cls", "theme_dex"] {
        fs::create_dir_all(out.join(d)).unwrap();
    }

    fs::copy(&bin, out.join("assets/thortuner-d")).unwrap();
    fs::copy(&so, out.join("lib/arm64-v8a/libthor_core.so")).unwrap();
    if root.join("app/assets/thordsp.dex").exists() {
        fs::copy(root.join("app/assets/thordsp.dex"), out.join("assets/thordsp.dex")).unwrap();
    }

    println!("=== [2/4] Compiling dex helpers & Android Views shims ({}) ===", bt.file_name().unwrap_or_default().to_string_lossy());
    for (src_rel, cls_dir, dex_dir, out_dex) in [
        ("tools/ThorTheme.java", "theme_cls", "theme_dex", "assets/thortheme.dex"),
        ("tools/ThorPanel.java", "panel_cls", "panel_dex", "assets/thorpanel.dex"),
        ("tools/ThorViews.java", "views_cls", "views_dex", "assets/thorviews.dex"),
    ] {
        let sp = root.join(src_rel);
        if !sp.exists() { continue; }
        let cd = out.join(cls_dir);
        let dd = out.join(dex_dir);
        fs::create_dir_all(&cd).unwrap();
        fs::create_dir_all(&dd).unwrap();
        run(Command::new(&javac).args(["--release", "8", "-encoding", "UTF-8", "-cp"]).arg(&platform).arg("-d").arg(&cd).arg(&sp));
        let mut cls = Vec::new();
        find_files(&cd, "class", &mut cls);
        let mut d8 = Command::new(bt.join("d8"));
        d8.args(["--release", "--min-api", "29", "--lib"]).arg(&platform).arg("--output").arg(&dd);
        for c in cls { d8.arg(c); }
        run(&mut d8);
        fs::copy(dd.join("classes.dex"), out.join(out_dex)).unwrap();
    }

    run(Command::new(bt.join("aapt2"))
        .arg("compile").arg("--dir").arg(root.join("app/res"))
        .arg("-o").arg(out.join("res_flat/res.zip")));
    run(Command::new(bt.join("aapt2"))
        .args(["link", "-o"]).arg(out.join("base.apk"))
        .arg("-I").arg(&platform)
        .arg("--manifest").arg(root.join("app/AndroidManifest.xml"))
        .arg("--java").arg(out.join("gen"))
        .arg("-A").arg(out.join("assets"))
        .args(["--min-sdk-version", "29", "--target-sdk-version", "29"])
        .arg(out.join("res_flat/res.zip")));

    let mut javas = Vec::new();
    find_files(&root.join("app/src"), "java", &mut javas);
    find_files(&out.join("gen"), "java", &mut javas);
    let mut jc = Command::new(&javac);
    jc.args(["--release", "8", "-encoding", "UTF-8", "-cp"]).arg(&platform).arg("-d").arg(out.join("classes"));
    for j in javas { jc.arg(j); }
    run(&mut jc);

    println!("=== [3/4] Dexing & packaging APK (with lib/arm64-v8a/libthor_core.so) ===");
    let mut app_cls = Vec::new();
    find_files(&out.join("classes"), "class", &mut app_cls);
    let mut d8 = Command::new(bt.join("d8"));
    d8.args(["--release", "--min-api", "29", "--lib"]).arg(&platform).arg("--output").arg(out.join("dex"));
    for c in app_cls { d8.arg(c); }
    run(&mut d8);

    run(Command::new("python3")
        .args(["-c", r#"
import sys, zipfile
base, dex, so, dst = sys.argv[1:5]
with zipfile.ZipFile(base, "r") as zin, zipfile.ZipFile(dst, "w") as zout:
    for item in zin.infolist():
        zout.writestr(item, zin.read(item.filename))
    zout.write(dex, "classes.dex", compress_type=zipfile.ZIP_DEFLATED)
    zout.write(so, "lib/arm64-v8a/libthor_core.so", compress_type=zipfile.ZIP_DEFLATED)
"#])
        .arg(out.join("base.apk"))
        .arg(out.join("dex/classes.dex"))
        .arg(out.join("lib/arm64-v8a/libthor_core.so"))
        .arg(out.join("unsigned.apk")));

    println!("=== [4/4] Zipalign & sign ===");
    let ks = root.join("debug.keystore");
    run(Command::new(bt.join("zipalign")).args(["-f", "4"]).arg(out.join("unsigned.apk")).arg(out.join("aligned.apk")));
    run(Command::new(bt.join("apksigner"))
        .args(["sign", "--ks"]).arg(&ks)
        .args(["--ks-key-alias", "thortuner_rs", "--ks-pass", "pass:android", "--key-pass", "pass:android", "--out"])
        .arg(out.join("ThorTunerRS.apk"))
        .arg(out.join("aligned.apk")));
    run(Command::new(bt.join("apksigner")).arg("verify").arg(out.join("ThorTunerRS.apk")));
    let sz = fs::metadata(out.join("ThorTunerRS.apk")).map(|m| m.len() / 1024).unwrap_or(0);
    println!("Built {} ({} KB)", out.join("ThorTunerRS.apk").display(), sz);

    if do_install {
        let serial = env::var("ADB_SERIAL").ok();
        let adb = || {
            let mut c = Command::new("adb");
            if let Some(s) = serial.as_deref() {
                if !s.is_empty() { c.args(["-s", s]); }
            }
            c
        };
        let _ = adb().args(["shell", "input", "keyevent", "KEYCODE_WAKEUP"]).status();
        run(adb().args(["install", "-r", "--no-incremental"]).arg(out.join("ThorTunerRS.apk")));
        run(adb().args(["shell", "am", "start", "-n", "dev.thortuner.rs/.MainActivity"]));
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let sub = args.get(1).map(|s| s.as_str()).unwrap_or("build");
    match sub {
        "check" => cmd_check(&root),
        "clean" => cmd_clean(&root),
        "build" => cmd_build(&root, args.iter().any(|a| a == "--install")),
        other => {
            eprintln!("Unknown command: {} (expected: build [--install], check, clean)", other);
            std::process::exit(2);
        }
    }
}
