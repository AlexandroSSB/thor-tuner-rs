package dev.thortuner.rs;

import android.content.Context;
import android.os.IBinder;
import android.os.Parcel;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.lang.reflect.Method;

// No-Magisk bootstrap via AYN's PServerBinder.
// Works around pservice's 256-byte strcpy limit and single-fgets truncation by running short temp scripts.
public final class PServer {
    private static volatile IBinder cached;

    public static void exemptHiddenApi() {
        try {
            Method getDecl = Class.class.getDeclaredMethod("getDeclaredMethod", String.class, Class[].class);
            Class<?> vm = (Class<?>) Class.class.getDeclaredMethod("forName", String.class).invoke(null, "dalvik.system.VMRuntime");
            Method getRt = (Method) getDecl.invoke(vm, "getRuntime", null);
            Method setEx = (Method) getDecl.invoke(vm, "setHiddenApiExemptions", new Class<?>[]{String[].class});
            setEx.invoke(getRt.invoke(null), new Object[]{new String[]{"L"}});
        } catch (Throwable ignored) { }
    }

    private static IBinder binder() {
        IBinder b = cached;
        if (b != null && b.isBinderAlive()) return b;
        try {
            Class<?> sm = Class.forName("android.os.ServiceManager");
            b = (IBinder) sm.getMethod("getService", String.class).invoke(null, "PServerBinder");
            if (b != null && b.isBinderAlive()) {
                cached = b;
                return b;
            }
        } catch (Throwable ignored) { }
        return null;
    }

    public static String exec(File filesDir, String cmd) {
        File sh = null, outF = null;
        try {
            IBinder b = binder();
            if (b == null) return "ERROR pservice unavailable";
            sh = File.createTempFile("cmd", ".sh", filesDir);
            outF = File.createTempFile("out", ".txt", filesDir);
            String script = "#!/system/bin/sh\n{\n" + cmd + "\n} > " + outF.getAbsolutePath() + " 2>&1\n";
            try (FileOutputStream o = new FileOutputStream(sh)) {
                o.write(script.getBytes("UTF-8"));
            }
            Parcel data = Parcel.obtain();
            Parcel reply = Parcel.obtain();
            try {
                data.writeStringArray(new String[]{"sh " + sh.getAbsolutePath(), "0"});
                if (!b.transact(0, data, reply, 0)) return "ERROR pservice transact failed";
                reply.createByteArray();
            } finally {
                data.recycle();
                reply.recycle();
            }
            ByteArrayOutputStream buf = new ByteArrayOutputStream();
            try (InputStream in = new FileInputStream(outF)) {
                byte[] chunk = new byte[4096];
                for (int n; (n = in.read(chunk)) > 0; ) buf.write(chunk, 0, n);
            }
            return buf.toString("UTF-8");
        } catch (Throwable t) {
            return "ERROR " + t;
        } finally {
            if (sh != null) sh.delete();
            if (outF != null) outF.delete();
        }
    }

    // Extract bundled Rust daemon binary from assets/thortuner-d and start it as root if not running or updated.
    public static String ensureDaemon(Context ctx, String token) {
        exemptHiddenApi();
        File filesDir = ctx.getFilesDir();
        File staged = new File(filesDir, "thortuner-d");
        try (InputStream in = ctx.getAssets().open("thortuner-d");
             FileOutputStream out = new FileOutputStream(staged)) {
            byte[] buf = new byte[65536];
            for (int n; (n = in.read(buf)) > 0; ) out.write(buf, 0, n);
        } catch (Throwable t) {
            return "ERROR extract: " + t;
        }
        File stagedDsp = new File(filesDir, "thordsp.dex");
        boolean hasDsp = extractAsset(ctx, "thordsp.dex", stagedDsp);
        File stagedTheme = new File(filesDir, "thortheme.dex");
        boolean hasTheme = extractAsset(ctx, "thortheme.dex", stagedTheme);
        File stagedPanel = new File(filesDir, "thorpanel.dex");
        boolean hasPanel = extractAsset(ctx, "thorpanel.dex", stagedPanel);
        File stagedViews = new File(filesDir, "thorviews.dex");
        boolean hasViews = extractAsset(ctx, "thorviews.dex", stagedViews);
        String dst = "/data/thor_tuner_rs/thortuner-d";
        String boot = "/data/thor_tuner_rs/boot.sh";
        String dspCmd = hasDsp
                ? "cp -f " + stagedDsp.getAbsolutePath() + " /data/thor_tuner_rs/thordsp.dex && chmod 644 /data/thor_tuner_rs/thordsp.dex\n"
                : "";
        String themeCmd = hasTheme
                ? "cp -f " + stagedTheme.getAbsolutePath() + " /data/thor_tuner_rs/thortheme.dex && chmod 644 /data/thor_tuner_rs/thortheme.dex\n"
                : "";
        String panelCmd = hasPanel
                ? "cp -f " + stagedPanel.getAbsolutePath() + " /data/thor_tuner_rs/thorpanel.dex && chmod 644 /data/thor_tuner_rs/thorpanel.dex\n"
                : "";
        String viewsCmd = hasViews
                ? "cp -f " + stagedViews.getAbsolutePath() + " /data/thor_tuner_rs/thorviews.dex && chmod 644 /data/thor_tuner_rs/thorviews.dex\n"
                : "";
        String cmd =
                "mkdir -p /data/thor_tuner_rs\n" +
                dspCmd +
                themeCmd +
                panelCmd +
                viewsCmd +
                "printf '%s' '" + token.replace("'", "") + "' > /data/thor_tuner_rs/token && chmod 600 /data/thor_tuner_rs/token\n" +
                "kill $(cat /data/thor_tuner_rs/daemon.pid 2>/dev/null) 2>/dev/null || true\n" +
                "pkill -x thortuner-d 2>/dev/null || true\n" +
                "sleep 0.15\n" +
                "cp -f " + staged.getAbsolutePath() + " " + dst + ".new && chmod 755 " + dst + ".new && mv -f " + dst + ".new " + dst + "\n" +
                "printf '#!/system/bin/sh\\ni=0\\nwhile [ \"$(getprop sys.boot_completed)\" != \"1\" ] && [ $i -lt 60 ]; do\\n  sleep 1; i=$((i+1))\\ndone\\npgrep -f \"/data/thor_tuner_rs/thortuner-d\" >/dev/null 2>&1 && exit 0\\nsetsid " + dst + " --exclusive </dev/null >/dev/null 2>&1 &\\n' > " + boot + "\n" +
                "chmod 755 " + boot + "\n" +
                "setsid " + dst + " </dev/null >/dev/null 2>&1 &\n" +
                "echo started\n";
        String res = exec(filesDir, cmd);
        android.util.Log.i("ThorTunerRS", "ensureDaemon: " + res);
        staged.delete();
        stagedDsp.delete();
        stagedTheme.delete();
        stagedPanel.delete();
        stagedViews.delete();
        return res.trim();
    }

    private static boolean extractAsset(Context ctx, String name, File dst) {
        try (InputStream in = ctx.getAssets().open(name);
             FileOutputStream out = new FileOutputStream(dst)) {
            byte[] buf = new byte[65536];
            for (int n; (n = in.read(buf)) > 0; ) out.write(buf, 0, n);
            return true;
        } catch (Throwable ignored) {
            return false;
        }
    }
}
