package dev.thortuner.rs;

// Thin JNI binding to Rust thor-core (libthor_core.so).
final class ThorCore {
    static final boolean LOADED;

    static {
        boolean ok = false;
        try {
            System.loadLibrary("thor_core");
            ok = true;
        } catch (Throwable t) {
            android.util.Log.e("ThorTunerRS", "Failed to load libthor_core.so: " + t);
        }
        LOADED = ok;
    }

    static native int accentColor(String name);
    static native int onAccentColor(int argb);
    static native int heatColor(int t, int g, int o, int r);
    static native int hsvToRgb(float h, float s, float v);
    static native float rgbToHue(int r, int g, int b);

    static native String tr(String en, boolean es);
    static native String boundLabel(String b, boolean es);
    static native String limitLabel(int c, boolean es);
    static native String busyLabel(int pct, boolean es);

    static native long ipcNew(String token);
    static native boolean ipcConnect(long handle);
    static native String ipcServerVer(long handle);
    static native String ipcCall(long handle, String cmd);
    static native void ipcClose(long handle);
    static native void ipcFree(long handle);

    static native float gyroSens(String mode);
    static native long gyroPack(float yaw, float pitch, float sens);
    static native long parseLedPair(String ledCsv);
    static native float normY(float val, float lo, float hi);
    static native int filterTile12(String name, int[] out144);
    static native String enterLabel(int action);
    static native int keysHitTest(float[] flatBoxes, int n, float x, float y);

    static native String navStep(String curPage, int dir);
    static native String effectivePerfStyle(String engineMode, String perfStyle);
    static native String nextPerfMode(String engineMode, String perfStyle, String cur);
    static native String nextFanProfile(int fanManual, String cur);
    static native int nextFpsCap(int cur);
    static native String fmtGameLine(String game, float fps, int targetFps, int hz, String bound,
                                     int u0, int u1, int u2, boolean hasUtil, boolean es);
    static native String fmtMemLine(long ramU, long ramT, long ramA, long swp, float psi, boolean es);
    static native String fmtNetLine(String qdisc, String ioSched, float freeGb, boolean es);
    static native String searchPages(String query, boolean es);

    static native long tpNew();
    static native String tpEvent(long handle, int kind, int id, float x, float y, long timeMs);
    static native void tpFree(long handle);
}
