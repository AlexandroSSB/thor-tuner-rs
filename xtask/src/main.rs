// Pure Rust build/package/sign/install runner (replaces bash/python glue in build.sh).
// Usage: cargo run -p xtask -- build [--install]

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

fn main() {
    let args: Vec<String> = env::args().collect();
    let do_install = args.iter().any(|a| a == "--install");

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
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

    // Sync single VERSION across manifest, daemon, and Java client
    replace_between(&root.join("app/AndroidManifest.xml"), "android:versionCode=\"", "\"", &vcode.to_string());
    replace_between(&root.join("app/AndroidManifest.xml"), "android:versionName=\"", "\"", &ver);
    replace_between(&root.join("app/src/dev/thortuner/rs/DaemonClient.java"), "EXPECTED_VER = \"", "\"", &ver);
    replace_between(&root.join("daemon/src/ipc.rs"), "\\\"ver\\\":\\\"", "\\\"", &ver);
    replace_between(&root.join("daemon/src/ipc.rs"), "Report (", ")", &ver);
    replace_between(&root.join("daemon/src/main.rs"), "panic (", ")", &ver);

    println!("=== [1/4] Building Rust workspace (daemon + libthor_core.so) v{} ===", ver);
    run(Command::new("cargo")
        .current_dir(&root)
        .args(["build", "--release", "--target", "aarch64-linux-android", "-p", "thortuner-d", "-p", "thor-jni"]));

    let bin = root.join("target/aarch64-linux-android/release/thortuner-d");
    let so = root.join("target/aarch64-linux-android/release/libthor_core.so");

    let home = env::var("HOME").unwrap_or_default();
    let sdk = env::var("ANDROID_HOME").unwrap_or_else(|_| format!("{}/Android/Sdk", home));
    let bt = PathBuf::from(&sdk).join("build-tools/36.0.0");
    let platform = PathBuf::from(&sdk).join("platforms/android-35/android.jar");
    let javac = "/usr/lib/jvm/java-17-openjdk/bin/javac";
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

    println!("=== [2/4] Compiling dex helpers & Android Views shims ===");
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
        run(Command::new(javac).args(["--release", "8", "-encoding", "UTF-8", "-cp"]).arg(&platform).arg("-d").arg(&cd).arg(&sp));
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
    let mut jc = Command::new(javac);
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

    // Pack base.apk + classes.dex + lib/arm64-v8a/libthor_core.so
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
