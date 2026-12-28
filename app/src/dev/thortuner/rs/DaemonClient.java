package dev.thortuner.rs;

import org.json.JSONObject;

// Thin Java wrapper over Rust thor-core::ipc_client (persistent TCP loopback to 127.0.0.1:47319).
public final class DaemonClient {
    public static final String EXPECTED_VER = "3.1.0-rs";
    private long handle;

    public DaemonClient(String token) {
        this.handle = ThorCore.LOADED ? ThorCore.ipcNew(token != null ? token : "") : 0L;
    }

    public synchronized String getServerVer() {
        return handle != 0L ? ThorCore.ipcServerVer(handle) : "";
    }

    public synchronized boolean connect() {
        return handle != 0L && ThorCore.ipcConnect(handle);
    }

    public synchronized JSONObject call(String cmd) {
        if (handle == 0L || cmd == null) return null;
        String line = ThorCore.ipcCall(handle, cmd);
        if (line == null || line.isEmpty()) return null;
        try {
            return new JSONObject(line);
        } catch (Throwable ignored) {
            return null;
        }
    }

    public synchronized void close() {
        if (handle != 0L) ThorCore.ipcClose(handle);
    }

    public synchronized void free() {
        if (handle != 0L) {
            ThorCore.ipcFree(handle);
            handle = 0L;
        }
    }
}
