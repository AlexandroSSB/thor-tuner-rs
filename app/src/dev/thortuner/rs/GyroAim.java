package dev.thortuner.rs;

import android.content.Context;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.os.Handler;
import android.os.HandlerThread;
import java.util.concurrent.ExecutorService;

// Native SensorEventListener for Gyro Aim (no dynamic Proxy equals/hashCode bug).
// Reads TYPE_GYROSCOPE at ~50 Hz and forwards scaled right-stick values (-32767..32767)
// to thortuner-d's isolated /dev/uinput device via GYRO_STICK IPC.
final class GyroAim implements SensorEventListener {
    private final SensorManager sm;
    private final Sensor gyro;
    private final ExecutorService io;
    private final DaemonClient client;
    private HandlerThread thread;
    private Handler handler;
    private volatile boolean running = false;
    private volatile float sens = 0f;
    private long lastSendMs = 0L;
    private int lastRx = 0, lastRy = 0;

    GyroAim(Context ctx, ExecutorService io, DaemonClient client) {
        this.sm = (SensorManager) ctx.getSystemService(Context.SENSOR_SERVICE);
        this.gyro = sm != null ? sm.getDefaultSensor(Sensor.TYPE_GYROSCOPE) : null;
        this.io = io;
        this.client = client;
    }

    boolean isRunning() {
        return running;
    }

    void updateMode(String mode) {
        float next = ThorCore.LOADED ? ThorCore.gyroSens(mode)
                : ("low".equals(mode) ? 0.35f : ("med".equals(mode) ? 0.60f : ("high".equals(mode) ? 0.90f : 0f)));
        if (Math.abs(next - sens) < 0.01f) return;
        sens = next;
        if (sens > 0f) start();
        else stop();
    }

    private void start() {
        if (running || sm == null || gyro == null) return;
        running = true;
        thread = new HandlerThread("thor-gyro");
        thread.start();
        handler = new Handler(thread.getLooper());
        sm.registerListener(this, gyro, SensorManager.SENSOR_DELAY_GAME, handler);
    }

    void stop() {
        if (!running) return;
        running = false;
        try { if (sm != null) sm.unregisterListener(this); } catch (Throwable ignored) { }
        try { if (thread != null) thread.quitSafely(); } catch (Throwable ignored) { }
        thread = null;
        handler = null;
        if (lastRx != 0 || lastRy != 0) {
            lastRx = 0; lastRy = 0;
            io.execute(() -> client.call("GYRO_STICK 0 0"));
        }
    }

    @Override
    public void onSensorChanged(SensorEvent ev) {
        if (!running || sens <= 0f || ev.values == null || ev.values.length < 3) return;
        long now = android.os.SystemClock.uptimeMillis();
        if (now - lastSendMs < 24) return; // ~40 Hz cap
        float yaw = -ev.values[1];
        float pitch = -ev.values[0];
        int rx, ry;
        if (ThorCore.LOADED) {
            long packed = ThorCore.gyroPack(yaw, pitch, sens);
            rx = (int) (packed >> 32);
            ry = (int) packed;
        } else {
            if (Math.abs(yaw) < 0.06f) yaw = 0f;
            if (Math.abs(pitch) < 0.06f) pitch = 0f;
            rx = Math.max(-32767, Math.min(32767, Math.round(yaw * sens * 16000f)));
            ry = Math.max(-32767, Math.min(32767, Math.round(pitch * sens * 16000f)));
        }
        if (rx == lastRx && ry == lastRy) return;
        lastSendMs = now;
        lastRx = rx;
        lastRy = ry;
        final String cmd = "GYRO_STICK " + rx + " " + ry;
        io.execute(() -> client.call(cmd));
    }

    @Override
    public void onAccuracyChanged(Sensor sensor, int accuracy) { }
}
