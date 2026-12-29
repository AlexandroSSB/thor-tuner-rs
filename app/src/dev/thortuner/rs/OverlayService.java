package dev.thortuner.rs;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapShader;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.RadialGradient;
import android.graphics.Shader;
import android.graphics.drawable.GradientDrawable;
import android.hardware.display.DisplayManager;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.view.Display;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicLong;
import org.json.JSONArray;
import org.json.JSONObject;

// Native 120 FPS overlay manager: Fullscreen Display 4 Thor Manager RS,
// Display 0 Crosshair overlay, OLED Standby clock, and Display 0 OSD banner.
public class OverlayService extends Service {
    private static final String ACT_HUD = "HUD";
    private static final String ACT_STANDBY = "STANDBY";
    private static final String ACT_BANNER = "BANNER";
    private static final String ACT_TAB = "TAB";
    private static final String ACT_BLANK_BOT = "BLANK_BOT";
    private static final String ACT_BLANK_TOP = "BLANK_TOP";
    private static final String ACT_CROSSHAIR = "CROSSHAIR";
    private static final String ACT_FILTER = "FILTER";
    private static final String ACT_EXTRA_DIM = "EXTRA_DIM";
    private static final int TXT = 0xFFF2F2F5;
    private static final int MUTED = 0xFF9696A2;

    private int acc() { return ThemeAcc.accent(this); }

    private final Handler ui = new Handler(Looper.getMainLooper());
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private final ExecutorService cmdIo = Executors.newSingleThreadExecutor();
    private DaemonClient client;
    private DaemonClient cmdClient;
    private final Object cfgLock = new Object();
    private final AtomicLong cmdSeq = new AtomicLong(0);

    private WindowManager hudWm, sbTopWm, sbBotWm, bannerWm, xhairWm, fltWm, pauseWm, blkTopWm, blkBotWm, gripWm, dimWm;
    private ThorManagerView tmView;
    private View sbTopView, sbBotView, bannerView, xhairView, pauseView, blkTopView, blkBotView, gripView, dimView;
    private android.content.BroadcastReceiver sleepClearRx;
    private WindowManager.LayoutParams gripLp;
    private int gripPillY = 0;
    private boolean gripOpen = false;
    private boolean gripPadApp = false;
    private GyroAim gyroAim;

    private boolean gyroActive() {
        return gyroAim != null && gyroAim.isRunning();
    }
    private FilterPatternView fltView;
    private TextView sbClock, sbDate, sbBat;
    private static final String CH_ID = "thor_overlay";
    private static final int FG_ID = 47;
    private boolean inForeground = false;
    private String tokenOverride = "";
    private String crosshairMode = "off";
    private String filterPattern = "off";
    private int tickCount = 0;
    private long lastCfgRev = -1;
    private JSONObject cachedCfg = null;
    private JSONObject lastStCache = null;
    private JSONObject lastSysCache = null;
    private int lastUiModeNight = -1;
    private String pendingRecreateTab = "quick";
    private int pendingRecreatePage = 0;
    private final Runnable hudRecreate = () -> {
        if (tmView == null) return;
        final String savedTab = pendingRecreateTab != null ? pendingRecreateTab : tmView.getCurrentTab();
        final int savedPage = pendingRecreatePage;
        if (hudWm != null) {
            try { hudWm.removeViewImmediate(tmView); } catch (Throwable ignored) { }
        }
        tmView = null;
        showHud();
        if (tmView != null) {
            if (lastSysCache != null) tmView.updateSys(lastSysCache);
            if (lastStCache != null) tmView.update(lastStCache, null);
            if (!"quick".equals(savedTab)) tmView.selectTab(savedTab);
            else tmView.setQuickPage(savedPage);
        }
    };

    private void scheduleHudRecreate(long delayMs) {
        if (tmView == null) return;
        pendingRecreateTab = tmView.getCurrentTab();
        pendingRecreatePage = tmView.getQuickPage();
        ui.removeCallbacks(hudRecreate);
        ui.postDelayed(hudRecreate, delayMs);
    }
    private final SimpleDateFormat fmtTime = new SimpleDateFormat("HH:mm", Locale.getDefault());
    private final SimpleDateFormat fmtDate = new SimpleDateFormat("EEEE, MMM d", Locale.getDefault());
    private final Runnable bannerHide = this::hideBanner;

    private final Runnable hudTick = new Runnable() {
        @Override
        public void run() {
            if (tmView == null && sbTopView == null && !gyroActive()) return;
            android.os.PowerManager pm = (android.os.PowerManager) getSystemService(POWER_SERVICE);
            boolean interactive = pm == null || pm.isInteractive();
            if (!interactive) {
                ui.postDelayed(this, 2500);
                return;
            }
            final boolean wantMedia = tmView != null;
            final boolean wantLogs = tmView != null
                    && "monitor".equals(tmView.getCurrentTab())
                    && (tickCount++ % 2 == 0);
            final long seqBefore = cmdSeq.get();
            io.execute(() -> {
                if (wantMedia) MediaService.refresh(OverlayService.this);
                if (client == null) initClient();
                long revReq;
                synchronized (cfgLock) {
                    revReq = lastCfgRev;
                }
                String scmd = revReq >= 0 ? ("STATUS " + revReq) : "STATUS";
                JSONObject st = client.call(scmd);
                mergeStatus(st);
                JSONArray logs = null;
                if (wantLogs) {
                    JSONObject lr = client.call("LOGS");
                    if (lr != null && lr.optBoolean("ok")) logs = lr.optJSONArray("lines");
                }
                final JSONArray fLogs = logs;
                if (st != null && st.optBoolean("ok") && cmdSeq.get() == seqBefore) {
                    ui.post(() -> {
                        if (cmdSeq.get() == seqBefore) updateOverlays(st, fLogs);
                    });
                }
            });
            ui.postDelayed(this, 1000);
        }
    };

    private void mergeStatus(JSONObject st) {
        if (st == null || !st.optBoolean("ok")) return;
        long rev = st.optLong("cfg_rev", -1);
        synchronized (cfgLock) {
            if (st.has("cfg")) {
                cachedCfg = st.optJSONObject("cfg");
                lastCfgRev = rev;
            } else if (cachedCfg != null) {
                try { st.put("cfg", cachedCfg); } catch (Throwable ignored) { }
            }
        }
    }

    private static void startOverlay(Context ctx, Intent i) {
        if (!i.hasExtra("tok")) {
            try {
                String tok = ctx.getSharedPreferences("rs_prefs", Context.MODE_PRIVATE).getString("token", "");
                if (tok != null && !tok.isEmpty()) i.putExtra("tok", tok);
            } catch (Throwable ignored) { }
        }
        try {
            ctx.startForegroundService(i);
        } catch (Throwable t) {
            ctx.startService(i);
        }
    }

    public static void toggleHud(Context ctx) {
        Intent i = new Intent(ctx, OverlayService.class);
        i.setAction(ACT_HUD);
        startOverlay(ctx, i);
    }

    public static void showStandby(Context ctx) {
        Intent i = new Intent(ctx, OverlayService.class);
        i.setAction(ACT_STANDBY);
        startOverlay(ctx, i);
    }

    public static void showBanner(Context ctx, String msg) {
        Intent i = new Intent(ctx, OverlayService.class);
        i.setAction(ACT_BANNER);
        i.putExtra("msg", msg);
        startOverlay(ctx, i);
    }

    public static void toggleBlankBot(Context ctx) {
        Intent i = new Intent(ctx, OverlayService.class);
        i.setAction(ACT_BLANK_BOT);
        startOverlay(ctx, i);
    }

    public static void toggleBlankTop(Context ctx) {
        Intent i = new Intent(ctx, OverlayService.class);
        i.setAction(ACT_BLANK_TOP);
        startOverlay(ctx, i);
    }

    public static void toggleExtraDim(Context ctx) {
        Intent i = new Intent(ctx, OverlayService.class);
        i.setAction(ACT_EXTRA_DIM);
        startOverlay(ctx, i);
    }

    public static void setCrosshairMode(Context ctx, String mode) {
        Intent i = new Intent(ctx, OverlayService.class);
        i.setAction(ACT_CROSSHAIR);
        i.putExtra("mode", mode);
        startOverlay(ctx, i);
    }

    public static void setFilterOverlay(Context ctx, String id) {
        Intent i = new Intent(ctx, OverlayService.class);
        i.setAction(ACT_FILTER);
        i.putExtra("id", id);
        startOverlay(ctx, i);
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        ThemeAcc.init(this);
        lastUiModeNight = getResources().getConfiguration().uiMode
                & android.content.res.Configuration.UI_MODE_NIGHT_MASK;
        ensureForeground();
        sleepClearRx = new android.content.BroadcastReceiver() {
            @Override
            public void onReceive(Context c, Intent i) {
                if (blkTopView != null) hideBlankTop();
                if (blkBotView != null) hideBlankBot();
            }
        };
        try {
            registerReceiver(sleepClearRx, new android.content.IntentFilter(Intent.ACTION_SCREEN_OFF));
        } catch (Throwable ignored) { }
    }

    private void ensureForeground() {
        if (inForeground) return;
        try {
            NotificationManager nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
            if (nm != null) {
                NotificationChannel ch = new NotificationChannel(CH_ID, "Thor Manager RS", NotificationManager.IMPORTANCE_MIN);
                ch.setShowBadge(false);
                ch.setSound(null, null);
                ch.enableVibration(false);
                nm.createNotificationChannel(ch);
            }
            Notification n = new Notification.Builder(this, CH_ID)
                    .setContentTitle("Thor Manager RS")
                    .setSmallIcon(R.mipmap.ic_launcher)
                    .setOngoing(true)
                    .build();
            startForeground(FG_ID, n);
            inForeground = true;
        } catch (Throwable ignored) { }
    }

    private void maybeStopIdle() {
        if (tmView == null && sbTopView == null && xhairView == null && fltView == null
                && pauseView == null && blkTopView == null && blkBotView == null && bannerView == null
                && gripView == null && dimView == null && !gyroActive()) {
            ui.removeCallbacks(hudTick);
            io.execute(() -> {
                if (client != null) {
                    client.close();
                    client = null;
                }
            });
            cmdIo.execute(() -> {
                if (cmdClient != null) {
                    cmdClient.close();
                    cmdClient = null;
                }
            });
            if (inForeground) {
                try { stopForeground(STOP_FOREGROUND_REMOVE); } catch (Throwable ignored) { }
                inForeground = false;
            }
            stopSelf();
        }
    }

    private String resolvedToken() {
        String tok = tokenOverride;
        if (tok == null || tok.isEmpty()) {
            SharedPreferences prefs = getSharedPreferences("rs_prefs", Context.MODE_PRIVATE);
            tok = prefs.getString("token", "thortuner-local");
        }
        return tok;
    }

    private void initClient() {
        client = new DaemonClient(resolvedToken());
    }

    private void initCmdClient() {
        cmdClient = new DaemonClient(resolvedToken());
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        ensureForeground();
        if (intent == null || intent.getAction() == null) {
            maybeStopIdle();
            return START_NOT_STICKY;
        }
        String extraTok = intent.getStringExtra("tok");
        if (extraTok != null && !extraTok.isEmpty() && !extraTok.equals(tokenOverride)) {
            tokenOverride = extraTok;
            io.execute(() -> {
                if (client != null) {
                    client.close();
                    client = null;
                }
            });
            cmdIo.execute(() -> {
                if (cmdClient != null) {
                    cmdClient.close();
                    cmdClient = null;
                }
            });
        }
        switch (intent.getAction()) {
            case ACT_HUD:
                // Pressing physical AYN button ALWAYS wakes any blanked screen first!
                if (blkTopView != null || blkBotView != null) {
                    hideBlankTop();
                    hideBlankBot();
                    if (tmView != null) tmView.setBlankState(false, false);
                    break;
                }
                if (tmView != null) hideHud();
                else showHud();
                break;
            case ACT_TAB: {
                String tab = intent.getStringExtra("tab");
                if (blkBotView != null) hideBlankBot();
                if (tmView == null) showHud();
                if (tmView != null && tab != null && !tab.isEmpty()) tmView.selectTab(tab);
                break;
            }
            case ACT_BLANK_BOT: {
                String force = intent.getStringExtra("force");
                if ("on".equals(force)) {
                    if (blkBotView == null) showBlankBot();
                } else if ("off".equals(force)) {
                    if (blkBotView != null) hideBlankBot();
                } else {
                    if (blkBotView != null) hideBlankBot();
                    else showBlankBot();
                }
                break;
            }
            case ACT_BLANK_TOP:
                if (blkTopView != null) hideBlankTop();
                else showBlankTop();
                break;
            case ACT_EXTRA_DIM:
                if (dimView != null) {
                    hideExtraDim();
                    showBannerView(I18n.tr("Extra Dim: Off"));
                } else {
                    showExtraDim();
                }
                break;
            case ACT_CROSSHAIR:
                setCrosshair(intent.getStringExtra("mode"));
                break;
            case ACT_FILTER:
                setFilterPattern(intent.getStringExtra("id"));
                break;
            case ACT_STANDBY:
                if (sbTopView != null) hideStandby();
                else showStandbyViews();
                break;
            case ACT_BANNER:
                String msg = intent.getStringExtra("msg");
                boolean warn = intent.getBooleanExtra("warn", false);
                if (msg != null && !msg.isEmpty()) showBannerView(msg, warn);
                break;
        }
        maybeStopIdle();
        return tmView != null || sbTopView != null || blkTopView != null || blkBotView != null
                || dimView != null || xhairView != null || fltView != null || gripView != null || gyroActive()
                ? START_STICKY
                : START_NOT_STICKY;
    }

    @Override
    public void onConfigurationChanged(android.content.res.Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        if (ThemeAcc.refresh(this) && tmView != null) {
            tmView.refreshTheme();
        }
        int nm = newConfig.uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK;
        if (nm != lastUiModeNight) {
            lastUiModeNight = nm;
            scheduleHudRecreate(300);
        }
    }

    @Override
    public void onDestroy() {
        ui.removeCallbacksAndMessages(null);
        if (gyroAim != null) gyroAim.stop();
        hideGrip();
        hideHud();
        hideStandby();
        hideBanner();
        hideBlankTop();
        hideBlankBot();
        hideExtraDim();
        if (sleepClearRx != null) {
            try { unregisterReceiver(sleepClearRx); } catch (Throwable ignored) { }
            sleepClearRx = null;
        }
        setCrosshair("off");
        setFilterPattern("off");
        setPauseOverlay(false);
        io.shutdownNow();
        cmdIo.shutdownNow();
        if (client != null) client.free();
        if (cmdClient != null) cmdClient.free();
        super.onDestroy();
    }

    private Display bottomDisplay() {
        DisplayManager dm = (DisplayManager) getSystemService(DISPLAY_SERVICE);
        if (dm == null) return null;
        for (Display d : dm.getDisplays(DisplayManager.DISPLAY_CATEGORY_PRESENTATION)) {
            if (d.getDisplayId() != 0) return d;
        }
        return null;
    }

    private void showHud() {
        try {
            Display bot = bottomDisplay();
            Context c = bot != null ? createDisplayContext(bot) : this;
            hudWm = (WindowManager) c.getSystemService(WINDOW_SERVICE);

            ThorManagerView.Host host = new ThorManagerView.Host() {
                @Override public void onCommand(String cmd) { sendCmd(cmd, true); }
                @Override public void onCommandSilent(String cmd) { sendCmd(cmd, false); }
                @Override public void onHide() { hideHud(); }
                @Override public void onOpenApp() {
                    Intent launch = new Intent(OverlayService.this, MainActivity.class);
                    launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
                    startActivity(launch);
                    hideHud();
                }
                @Override public void onStandby() {
                    showStandbyViews();
                    hideHud();
                }
                @Override public void onCrosshair(String mode) {
                    setCrosshair(mode);
                }
                @Override public void onFilterPattern(String id) {
                    setFilterPattern(id);
                }
                @Override public void onToggleBlankBot() {
                    if (blkBotView != null) hideBlankBot();
                    else showBlankBot();
                }
                @Override public void onToggleBlankTop() {
                    if (blkTopView != null) hideBlankTop();
                    else showBlankTop();
                }
                @Override public void onToggleExtraDim() {
                    if (dimView != null) {
                        hideExtraDim();
                        showBannerView(I18n.tr("Extra Dim: Off"));
                    } else {
                        showExtraDim();
                    }
                }
                @Override public void onRequestSys() {
                    io.execute(() -> {
                        if (client == null) initClient();
                        JSONObject r = client.call("SYS_GET");
                        if (r != null && r.optBoolean("ok")) {
                            JSONObject sys = r.optJSONObject("sys");
                            if (sys != null) {
                                lastSysCache = sys;
                                ui.post(() -> {
                                    if (tmView != null) tmView.updateSys(sys);
                                });
                            }
                        }
                    });
                }
                @Override public void onQueryJson(String cmd, ThorManagerView.JsonCb cb) {
                    io.execute(() -> {
                        if (client == null) initClient();
                        JSONObject r = client.call(cmd);
                        ui.post(() -> cb.onResult(r));
                    });
                }
                @Override public void onShowGrip() {
                    hideHud();
                    showGrip();
                }
            };

            tmView = new ThorManagerView(c, host, crosshairMode);
            tmView.setBlankState(blkTopView != null, blkBotView != null);
            tmView.setExtraDimState(dimView != null);
            int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                    | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                    | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS
                    | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED;
            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    WindowManager.LayoutParams.MATCH_PARENT,
                    WindowManager.LayoutParams.MATCH_PARENT,
                    WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                    flags,
                    PixelFormat.OPAQUE);
            if (android.os.Build.VERSION.SDK_INT >= 30) {
                lp.setFitInsetsTypes(0);
            }
            lp.setTitle("ThorManagerRS");
            hudWm.addView(tmView, lp);
            getSharedPreferences("rs_prefs", MODE_PRIVATE).edit().putBoolean("hud_open", true).apply();
            tickCount = 0;
            ui.removeCallbacks(hudTick);
            ui.post(hudTick);
        } catch (Throwable t) {
            showBannerView("Overlay error: " + t.getMessage());
        }
    }

    private void hideHud() {
        ui.removeCallbacks(hudRecreate);
        getSharedPreferences("rs_prefs", MODE_PRIVATE).edit().putBoolean("hud_open", false).apply();
        if (tmView != null && hudWm != null) {
            try { hudWm.removeViewImmediate(tmView); } catch (Throwable ignored) { }
        }
        tmView = null;
        if (sbTopView == null && !gyroActive()) ui.removeCallbacks(hudTick);
        maybeStopIdle();
    }

    // ─── Display 0 Crosshair Overlay ──────────────────────────────────────────

    private void setCrosshair(String mode) {
        String next = mode != null ? mode : "off";
        if (next.equals(crosshairMode) && (("off".equals(next) && xhairView == null) || (!"off".equals(next) && xhairView != null))) {
            return;
        }
        crosshairMode = next;
        if (xhairView != null && xhairWm != null) {
            try { xhairWm.removeViewImmediate(xhairView); } catch (Throwable ignored) { }
        }
        xhairView = null;
        if ("off".equals(crosshairMode)) return;
        try {
            xhairWm = (WindowManager) getSystemService(WINDOW_SERVICE);
            int dp = Math.max(1, Math.round(getResources().getDisplayMetrics().density));
            int sz = 32 * dp;
            xhairView = new CrosshairView(this, crosshairMode, dp);
            int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                    | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
                    | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                    | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED;
            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    sz, sz,
                    WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                    flags,
                    PixelFormat.TRANSLUCENT);
            lp.gravity = Gravity.CENTER;
            lp.setTitle("ThorCrosshairRS");
            xhairWm.addView(xhairView, lp);
        } catch (Throwable ignored) { }
    }

    // ─── Display 0 Hardware Filter Pattern Overlay (12x12 tile + vignette) ────

    private static boolean hasPattern(String f) {
        if (f == null) return false;
        switch (f) {
            case "crt": case "aperture": case "shadow": case "softcrt": case "scan":
            case "vhs": case "lcd": case "dot": case "gb": case "pocket": case "gblight": case "film":
                return true;
            default:
                return false;
        }
    }

    private void setFilterPattern(String f) {
        filterPattern = f != null ? f : "off";
        if (!hasPattern(filterPattern)) {
            if (fltView != null && fltWm != null) {
                try { fltWm.removeViewImmediate(fltView); } catch (Throwable ignored) { }
            }
            fltView = null;
            return;
        }
        try {
            if (fltView != null) {
                fltView.setFilter(filterPattern);
                return;
            }
            fltWm = (WindowManager) getSystemService(WINDOW_SERVICE);
            fltView = new FilterPatternView(this, filterPattern);
            int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                    | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
                    | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                    | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS
                    | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED;
            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    WindowManager.LayoutParams.MATCH_PARENT,
                    WindowManager.LayoutParams.MATCH_PARENT,
                    WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                    flags,
                    PixelFormat.TRANSLUCENT);
            lp.setTitle("ThorFilterRS");
            fltWm.addView(fltView, lp);
        } catch (Throwable ignored) { }
    }

    private static final class FilterPatternView extends View {
        private String f;
        private final Paint tilePaint = new Paint();
        private final Paint vigPaint = new Paint();
        private boolean hasTile = false;
        private boolean hasVig = false;
        private int builtW = -1, builtH = -1;
        private String builtF = "";

        FilterPatternView(Context c, String f) {
            super(c);
            this.f = f;
        }

        void setFilter(String nf) {
            if (!nf.equals(f)) {
                f = nf;
                builtF = "";
                invalidate();
            }
        }

        private void rebuildShaders(int w, int h) {
            builtF = f;
            builtW = w;
            builtH = h;
            int[] tile = new int[144];
            boolean any = false;
            float v = 0f;
            if (ThorCore.LOADED) {
                int meta = ThorCore.filterTile12(f, tile);
                any = (meta & 0x100) != 0;
                v = (meta & 0xFF) / 255f;
            }
            hasTile = any;
            if (any) {
                Bitmap b = Bitmap.createBitmap(12, 12, Bitmap.Config.ARGB_8888);
                b.setPixels(tile, 0, 12, 0, 0, 12, 12);
                tilePaint.setShader(new BitmapShader(b, Shader.TileMode.REPEAT, Shader.TileMode.REPEAT));
            } else {
                tilePaint.setShader(null);
            }
            hasVig = v > 0f;
            if (hasVig) {
                int[] col = new int[10];
                float[] pos = new float[10];
                for (int k = 1; k < 10; k++) {
                    float tk = (k - 1) / 8f;
                    pos[k] = 0.45f + 0.55f * tk;
                    col[k] = Math.round(v * tk * tk * 255f) << 24;
                }
                vigPaint.setShader(new RadialGradient(0, 0, (float) Math.sqrt(2.0), col, pos, Shader.TileMode.CLAMP));
            } else {
                vigPaint.setShader(null);
            }
        }

        @Override
        protected void onDraw(Canvas cv) {
            int w = getWidth(), h = getHeight();
            if (w <= 0 || h <= 0) return;
            if (!f.equals(builtF) || w != builtW || h != builtH) {
                rebuildShaders(w, h);
            }
            if (hasTile) {
                cv.drawRect(0, 0, w, h, tilePaint);
            }
            if (hasVig) {
                cv.save();
                cv.translate(w * 0.5f, h * 0.5f);
                cv.scale(w * 0.5f, h * 0.5f);
                cv.drawRect(-1f, -1f, 1f, 1f, vigPaint);
                cv.restore();
            }
        }
    }

    // ─── Display 0 Pause Screen Overlay ───────────────────────────────────────

    private void setPauseOverlay(boolean on) {
        if (!on) {
            if (pauseView != null && pauseWm != null) {
                try { pauseWm.removeViewImmediate(pauseView); } catch (Throwable ignored) { }
            }
            pauseView = null;
            return;
        }
        if (pauseView != null) return;
        try {
            pauseWm = (WindowManager) getSystemService(WINDOW_SERVICE);
            int dp = Math.max(1, Math.round(getResources().getDisplayMetrics().density));
            LinearLayout box = new LinearLayout(this);
            box.setOrientation(LinearLayout.VERTICAL);
            box.setGravity(Gravity.CENTER);
            box.setBackgroundColor(0xCC000000);
            TextView title = tv(this, "Paused", 28, TXT, true);
            title.setGravity(Gravity.CENTER);
            box.addView(title);
            TextView btn = tv(this, "Resume", 15, ThemeAcc.onAccent(), true);
            btn.setGravity(Gravity.CENTER);
            btn.setPadding(24 * dp, 12 * dp, 24 * dp, 12 * dp);
            btn.setBackground(pill(acc(), acc(), 14 * dp));
            btn.setOnClickListener(v -> sendCmd("PAUSE_GAME", true));
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
            blp.topMargin = 16 * dp;
            box.addView(btn, blp);
            int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                    | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                    | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED;
            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    WindowManager.LayoutParams.MATCH_PARENT,
                    WindowManager.LayoutParams.MATCH_PARENT,
                    WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                    flags,
                    PixelFormat.TRANSLUCENT);
            lp.setTitle("ThorPauseRS");
            pauseWm.addView(box, lp);
            pauseView = box;
        } catch (Throwable ignored) { }
    }

    // ─── Safe Display-Specific Blank Overlays (Easy Tap-to-Wake + AYN Button) ─

    private View buildBlankOverlay(Context ctx, Runnable onWake) {
        int dp = Math.max(1, Math.round(ctx.getResources().getDisplayMetrics().density));
        LinearLayout box = new LinearLayout(ctx);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setGravity(Gravity.CENTER);
        box.setBackgroundColor(0xFF000000);

        TextView hint = tv(ctx, "Tap again or press AYN to wake", 15, 0xFF888896, true);
        hint.setGravity(Gravity.CENTER);
        hint.setPadding(18 * dp, 10 * dp, 18 * dp, 10 * dp);
        hint.setBackground(pill(0xFF14141A, 0xFF2C2C38, 14 * dp));
        box.addView(hint);

        final Runnable fadeHint = () -> hint.animate().alpha(0f).setDuration(300).start();
        hint.postDelayed(fadeHint, 1800);

        final long[] lastTap = {0L};
        final long createdAt = android.os.SystemClock.uptimeMillis();
        box.setOnTouchListener((v, e) -> {
            if (e.getActionMasked() == android.view.MotionEvent.ACTION_DOWN) {
                long now = android.os.SystemClock.uptimeMillis();
                // 400 ms grace period so the activating tap cannot immediately wake the blank overlay
                if (now - createdAt < 400L) return true;
                if (now - lastTap[0] < 1600) {
                    onWake.run();
                } else {
                    lastTap[0] = now;
                    hint.removeCallbacks(fadeHint);
                    hint.animate().cancel();
                    hint.setAlpha(1f);
                    hint.postDelayed(fadeHint, 1600);
                }
            }
            return true;
        });
        return box;
    }

    private void showExtraDim() {
        if (dimView != null) return;
        try {
            dimWm = (WindowManager) getSystemService(WINDOW_SERVICE);
            dimView = new View(this);
            dimView.setBackgroundColor(0xFF000000);
            float maxOp = 0.6f;
            if (android.os.Build.VERSION.SDK_INT >= 31) {
                try {
                    android.hardware.input.InputManager im = (android.hardware.input.InputManager) getSystemService(INPUT_SERVICE);
                    if (im != null) maxOp = Math.min(0.6f, im.getMaximumObscuringOpacityForTouch());
                } catch (Throwable ignored) { }
            }
            int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                    | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
                    | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                    | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS;
            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    -1, -1, WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY, flags, PixelFormat.TRANSLUCENT);
            lp.alpha = maxOp;
            lp.setTitle("ThorExtraDimRS");
            dimWm.addView(dimView, lp);
            if (tmView != null) tmView.setExtraDimState(true);
            showBannerView(I18n.tr("Extra Dim: On"));
        } catch (Throwable t) {
            dimView = null;
            showBannerView("Extra Dim error: " + t.getMessage());
        }
    }

    private void hideExtraDim() {
        if (dimView != null && dimWm != null) {
            try { dimWm.removeViewImmediate(dimView); } catch (Throwable ignored) { }
        }
        dimView = null;
        if (tmView != null) tmView.setExtraDimState(false);
        maybeStopIdle();
    }

    private void showBlankBot() {
        if (blkBotView != null) return;
        try {
            Display bot = bottomDisplay();
            if (bot == null) {
                showBannerView(I18n.tr("Bottom screen not available"));
                return;
            }
            Context bc = createDisplayContext(bot);
            blkBotWm = (WindowManager) bc.getSystemService(WINDOW_SERVICE);
            blkBotView = buildBlankOverlay(bc, this::hideBlankBot);
            int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                    | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                    | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS
                    | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED;
            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    -1, -1, WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY, flags, PixelFormat.OPAQUE);
            lp.setTitle("ThorBlankBotRS");
            blkBotWm.addView(blkBotView, lp);
            hideHud();
        } catch (Throwable t) {
            showBannerView("Blank error: " + t.getMessage());
        }
    }

    private void hideBlankBot() {
        if (blkBotView != null && blkBotWm != null) {
            try { blkBotWm.removeViewImmediate(blkBotView); } catch (Throwable ignored) { }
        }
        blkBotView = null;
        if (tmView != null) tmView.setBlankState(blkTopView != null, false);
        maybeStopIdle();
    }

    private void showBlankTop() {
        if (blkTopView != null) return;
        try {
            blkTopWm = (WindowManager) getSystemService(WINDOW_SERVICE);
            blkTopView = buildBlankOverlay(this, this::hideBlankTop);
            int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                    | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                    | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS
                    | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED;
            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    -1, -1, WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY, flags, PixelFormat.OPAQUE);
            lp.setTitle("ThorBlankTopRS");
            blkTopWm.addView(blkTopView, lp);
            if (tmView != null) tmView.setBlankState(true, blkBotView != null);
        } catch (Throwable t) {
            showBannerView("Blank error: " + t.getMessage());
        }
    }

    private void hideBlankTop() {
        if (blkTopView != null && blkTopWm != null) {
            try { blkTopWm.removeViewImmediate(blkTopView); } catch (Throwable ignored) { }
        }
        blkTopView = null;
        if (tmView != null) tmView.setBlankState(false, blkBotView != null);
        maybeStopIdle();
    }

    private static final class CrosshairView extends View {
        private final String mode;
        private final float dp;
        private final Paint out = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint fg = new Paint(Paint.ANTI_ALIAS_FLAG);

        CrosshairView(Context c, String mode, float dp) {
            super(c);
            this.mode = mode;
            this.dp = dp;
            out.setColor(0xAA000000);
            out.setStyle(Paint.Style.STROKE);
            out.setStrokeWidth(3.5f * dp);
            fg.setColor(ThemeAcc.accent(c));
            fg.setStyle(Paint.Style.STROKE);
            fg.setStrokeWidth(1.8f * dp);
            fg.setStrokeCap(Paint.Cap.ROUND);
        }

        @Override
        protected void onDraw(Canvas cv) {
            float cx = getWidth() * 0.5f, cy = getHeight() * 0.5f;
            if ("dot".equals(mode)) {
                out.setStyle(Paint.Style.FILL);
                fg.setStyle(Paint.Style.FILL);
                cv.drawCircle(cx, cy, 3.6f * dp, out);
                cv.drawCircle(cx, cy, 2.4f * dp, fg);
            } else if ("circle".equals(mode)) {
                cv.drawCircle(cx, cy, 9f * dp, out);
                cv.drawCircle(cx, cy, 9f * dp, fg);
                fg.setStyle(Paint.Style.FILL);
                cv.drawCircle(cx, cy, 1.8f * dp, fg);
                fg.setStyle(Paint.Style.STROKE);
            } else { // cross
                float g = 3.5f * dp, l = 10f * dp;
                cv.drawLine(cx - l, cy, cx - g, cy, out);
                cv.drawLine(cx + g, cy, cx + l, cy, out);
                cv.drawLine(cx, cy - l, cx, cy - g, out);
                cv.drawLine(cx, cy + g, cx, cy + l, out);
                cv.drawLine(cx - l, cy, cx - g, cy, fg);
                cv.drawLine(cx + g, cy, cx + l, cy, fg);
                cv.drawLine(cx, cy - l, cx, cy - g, fg);
                cv.drawLine(cx, cy + g, cx, cy + l, fg);
            }
        }
    }

    // ─── OLED Standby Clock & Banner ──────────────────────────────────────────

    private void showStandbyViews() {
        try {
            sbTopWm = (WindowManager) getSystemService(WINDOW_SERVICE);
            LinearLayout top = new LinearLayout(this) {
                @Override
                public boolean dispatchKeyEvent(KeyEvent e) {
                    hideStandby();
                    return true;
                }
            };
            top.setOrientation(LinearLayout.VERTICAL);
            top.setGravity(Gravity.CENTER);
            top.setBackgroundColor(0xFF000000);
            top.setOnTouchListener((v, e) -> { hideStandby(); return true; });

            sbClock = tv(this, "00:00", 72, 0xFFEAEAF0, true);
            sbDate = tv(this, "", 16, MUTED, false);
            sbBat = tv(this, "Tap anywhere to wake", 13, acc(), false);
            sbClock.setGravity(Gravity.CENTER);
            sbDate.setGravity(Gravity.CENTER);
            sbBat.setGravity(Gravity.CENTER);
            top.addView(sbClock);
            top.addView(sbDate);
            top.addView(sbBat);

            int flags = WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                    | WindowManager.LayoutParams.FLAG_FULLSCREEN
                    | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED;
            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    -1, -1, WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY, flags, PixelFormat.OPAQUE);
            lp.setTitle("ThorStandbyRS");
            sbTopWm.addView(top, lp);
            sbTopView = top;

            Display bot = bottomDisplay();
            if (bot != null) {
                Context bc = createDisplayContext(bot);
                sbBotWm = (WindowManager) bc.getSystemService(WINDOW_SERVICE);
                View blk = new View(bc);
                blk.setBackgroundColor(0xFF000000);
                blk.setOnTouchListener((v, e) -> { hideStandby(); return true; });
                WindowManager.LayoutParams blp = new WindowManager.LayoutParams(
                        -1, -1, WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                        WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
                        PixelFormat.OPAQUE);
                sbBotWm.addView(blk, blp);
                sbBotView = blk;
            }
            updateStandbyClock(null);
            ui.removeCallbacks(hudTick);
            ui.post(hudTick);
        } catch (Throwable t) {
            showBannerView("Standby error: " + t.getMessage());
        }
    }

    private void hideStandby() {
        if (sbTopView != null && sbTopWm != null) {
            try { sbTopWm.removeViewImmediate(sbTopView); } catch (Throwable ignored) { }
        }
        if (sbBotView != null && sbBotWm != null) {
            try { sbBotWm.removeViewImmediate(sbBotView); } catch (Throwable ignored) { }
        }
        sbTopView = null;
        sbBotView = null;
        if (tmView == null && !gyroActive()) ui.removeCallbacks(hudTick);
        maybeStopIdle();
    }

    private void showBannerView(String msg) {
        showBannerView(msg, false);
    }

    private void showBannerView(String msg, boolean warn) {
        hideBanner();
        try {
            bannerWm = (WindowManager) getSystemService(WINDOW_SERVICE);
            int dp = Math.max(1, Math.round(getResources().getDisplayMetrics().density));
            TextView b = tv(this, msg, 14, warn ? 0xFFFFE4E4 : TXT, true);
            b.setBackground(pill(warn ? 0xF02B1111 : 0xEE14141C, warn ? 0xFFFF5A4F : acc(), 18 * dp));
            b.setPadding(18 * dp, 10 * dp, 18 * dp, 10 * dp);
            int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                    | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
                    | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED;
            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    WindowManager.LayoutParams.WRAP_CONTENT,
                    WindowManager.LayoutParams.WRAP_CONTENT,
                    WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                    flags,
                    PixelFormat.TRANSLUCENT);
            lp.gravity = Gravity.TOP | Gravity.CENTER_HORIZONTAL;
            lp.y = 26 * dp;
            lp.setTitle("ThorBannerRS");
            bannerWm.addView(b, lp);
            bannerView = b;
            ui.postDelayed(bannerHide, 2200);
        } catch (Throwable ignored) { }
    }

    private void hideBanner() {
        ui.removeCallbacks(bannerHide);
        if (bannerView != null && bannerWm != null) {
            try { bannerWm.removeViewImmediate(bannerView); } catch (Throwable ignored) { }
        }
        bannerView = null;
        maybeStopIdle();
    }

    private void updateOverlays(JSONObject st, JSONArray logs) {
        if (st != null) {
            lastStCache = st;
            JSONObject ocfg = st.optJSONObject("cfg");
            if (ocfg != null) ThemeAcc.setSurface(this, ocfg.optString("theme_surface", "oled"));
            ThemeAcc.set(this, st.optString("theme", ""));
            setFilterPattern(st.optString("filter", "off"));
            setCrosshair(st.optString("crosshair", "off"));
            setPauseOverlay(st.optBoolean("game_paused", false));
            if (gyroAim == null) {
                if (client == null) initClient();
                gyroAim = new GyroAim(this, io, client);
            }
            gyroAim.updateMode(st.optString("gyro", "off"));
        }
        if (tmView != null) tmView.update(st, logs);
        if (sbTopView != null) updateStandbyClock(st);
    }

    // ─── Right-Edge Draggable Grip Handle (v6.2.0 Deck Parity) ────────────────

    private final Runnable gripAutoClose = () -> {
        if (gripOpen) toggleGripBar(false);
    };

    private void showGrip() {
        if (gripView != null) return;
        try {
            Display bot = bottomDisplay();
            if (bot == null) return;
            Context bc = createDisplayContext(bot);
            gripWm = (WindowManager) bc.getSystemService(WINDOW_SERVICE);
            gripOpen = false;
            gripLp = new WindowManager.LayoutParams(
                    WindowManager.LayoutParams.WRAP_CONTENT,
                    WindowManager.LayoutParams.WRAP_CONTENT,
                    WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                    WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                            | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED,
                    PixelFormat.TRANSLUCENT);
            gripLp.gravity = Gravity.END | Gravity.CENTER_VERTICAL;
            gripLp.y = gripPillY;
            gripLp.setTitle("ThorGripRS");
            gripView = buildGripPill(bc);
            gripWm.addView(gripView, gripLp);
        } catch (Throwable ignored) { }
    }

    private void hideGrip() {
        ui.removeCallbacks(gripAutoClose);
        if (gripView != null && gripWm != null) {
            try { gripWm.removeViewImmediate(gripView); } catch (Throwable ignored) { }
        }
        gripView = null;
        gripOpen = false;
        maybeStopIdle();
    }

    private View buildGripPill(Context bc) {
        int dp = Math.max(1, Math.round(bc.getResources().getDisplayMetrics().density));
        View pill = new View(bc);
        pill.setBackground(pill(acc(), 0xFFFFFFFF, 8 * dp));
        LinearLayout.LayoutParams dummy = new LinearLayout.LayoutParams(10 * dp, 96 * dp);
        pill.setLayoutParams(dummy);
        pill.setMinimumWidth(12 * dp);
        pill.setMinimumHeight(96 * dp);
        final float[] sy = {0f};
        final int[] ly = {0};
        final boolean[] moved = {false};
        pill.setOnTouchListener((v, e) -> {
            switch (e.getActionMasked()) {
                case android.view.MotionEvent.ACTION_DOWN:
                    sy[0] = e.getRawY(); ly[0] = gripLp.y; moved[0] = false; return true;
                case android.view.MotionEvent.ACTION_MOVE:
                    float dy = e.getRawY() - sy[0];
                    if (Math.abs(dy) > 12 * dp) moved[0] = true;
                    if (moved[0] && gripWm != null) {
                        gripLp.y = Math.round(ly[0] + dy);
                        gripPillY = gripLp.y;
                        try { gripWm.updateViewLayout(gripView, gripLp); } catch (Throwable ignored) { }
                    }
                    return true;
                case android.view.MotionEvent.ACTION_UP:
                    if (!moved[0]) toggleGripBar(true);
                    return true;
            }
            return false;
        });
        return pill;
    }

    private void toggleGripBar(boolean open) {
        if (gripWm == null) return;
        ui.removeCallbacks(gripAutoClose);
        if (gripView != null) {
            try { gripWm.removeViewImmediate(gripView); } catch (Throwable ignored) { }
        }
        gripOpen = open;
        Display bot = bottomDisplay();
        if (bot == null) { gripView = null; return; }
        Context bc = createDisplayContext(bot);
        if (!open) {
            gripLp.gravity = Gravity.END | Gravity.CENTER_VERTICAL;
            gripLp.y = gripPillY;
            gripLp.width = WindowManager.LayoutParams.WRAP_CONTENT;
            gripView = buildGripPill(bc);
        } else {
            int dp = Math.max(1, Math.round(bc.getResources().getDisplayMetrics().density));
            LinearLayout bar = new LinearLayout(bc);
            bar.setOrientation(LinearLayout.HORIZONTAL);
            bar.setGravity(Gravity.CENTER);
            bar.setPadding(8 * dp, 8 * dp, 8 * dp, 8 * dp);
            bar.setBackground(pill(0xF0101016, 0xFF343442, 18 * dp));
            String[][] btns = {
                {"mgr", "Manager"}, {"apps", "Apps"}, {"guide", "Guide"},
                {"back", "Back"}, {"pad", gripPadApp ? "Pad: app" : "Pad: game"},
                {"hide", "Hide"}, {"close", "Close"}
            };
            for (int i = 0; i < btns.length; i++) {
                final String act = btns[i][0];
                boolean padAct = "pad".equals(act) && gripPadApp;
                int txtCol = "close".equals(act) ? 0xFFFF7A70 : (padAct ? ThemeAcc.onAccent() : TXT);
                TextView tv = tv(bc, btns[i][1], 11.5f, txtCol, true);
                tv.setPadding(10 * dp, 8 * dp, 10 * dp, 8 * dp);
                tv.setBackground(pill(padAct ? acc() : 0xFF1A1A24, 0xFF2E2E3A, 12 * dp));
                tv.setOnClickListener(v -> {
                    ui.removeCallbacks(gripAutoClose);
                    switch (act) {
                        case "mgr": hideGrip(); showHud(); break;
                        case "apps": hideGrip(); showHud(); if (tmView != null) tmView.selectTab("apps"); break;
                        case "guide": hideGrip(); showHud(); if (tmView != null) tmView.selectTab("guide"); break;
                        case "back": sendCmd("DECK_BACK", false); toggleGripBar(false); break;
                        case "pad":
                            gripPadApp = !gripPadApp;
                            sendCmd("DECK_PAD " + (gripPadApp ? "app" : "game"), true);
                            toggleGripBar(false);
                            break;
                        case "hide": sendCmd("DECK_HIDE", true); hideGrip(); break;
                        case "close": sendCmd("DECK_CLOSE", true); hideGrip(); break;
                    }
                });
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                if (i > 0) lp.leftMargin = 5 * dp;
                bar.addView(tv, lp);
            }
            gripLp.gravity = Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL;
            gripLp.y = 14 * dp;
            gripLp.width = WindowManager.LayoutParams.WRAP_CONTENT;
            gripView = bar;
            ui.postDelayed(gripAutoClose, 5000);
        }
        try { gripWm.addView(gripView, gripLp); } catch (Throwable ignored) { }
    }

    private void updateStandbyClock(JSONObject st) {
        if (sbClock == null) return;
        Date now = new Date();
        sbClock.setText(fmtTime.format(now));
        sbDate.setText(fmtDate.format(now));
        if (st != null) {
            sbBat.setText(String.format(Locale.US,
                    I18n.isEs() ? "%d%% · CPU %d°C · Toca para despertar" : "%d%% · CPU %d°C · Tap to wake",
                    st.optInt("bat_pct", 0), st.optInt("cpu_t", 0)));
        }
    }

    private static boolean isSliderDragCmd(String cmd) {
        return cmd.startsWith("SET_BRI ")
                || cmd.startsWith("SET_SAT ")
                || cmd.startsWith("SET_FAN_MANUAL ")
                || cmd.startsWith("SET_POWER_LIMIT ")
                || cmd.startsWith("SET led_bri ");
    }

    private void sendCmd(String cmd, boolean showBanner) {
        final long mySeq = cmdSeq.incrementAndGet();
        final boolean skipStatus = !showBanner && isSliderDragCmd(cmd);
        final boolean isNightToggle = cmd.startsWith("SYS_SET night ");
        cmdIo.execute(() -> {
            if (cmdClient == null) initCmdClient();
            JSONObject r = cmdClient.call(cmd);
            if (isNightToggle && r != null && r.optBoolean("ok")) {
                ui.post(() -> scheduleHudRecreate(450));
            }
            if (!skipStatus) {
                long revReq;
                synchronized (cfgLock) {
                    revReq = lastCfgRev;
                }
                String scmd = revReq >= 0 ? ("STATUS " + revReq) : "STATUS";
                JSONObject st = cmdClient.call(scmd);
                mergeStatus(st);
                if (st != null && st.optBoolean("ok") && cmdSeq.get() == mySeq) {
                    ui.post(() -> {
                        if (cmdSeq.get() == mySeq) updateOverlays(st, null);
                    });
                }
            }
            if (showBanner) {
                final String msg = r != null && r.optBoolean("ok")
                        ? r.optString("msg", "Done")
                        : "Error: " + (r != null ? r.optString("err") : "offline");
                ui.post(() -> showBannerView(msg));
            }
        });
    }

    private TextView tv(Context c, String s, float sp, int col, boolean bold) {
        TextView t = new TextView(c);
        t.setText(I18n.tr(s));
        t.setTextSize(sp);
        t.setTextColor(col);
        if (bold) t.getPaint().setFakeBoldText(true);
        return t;
    }

    private static GradientDrawable pill(int fill, int stroke, int rad) {
        return VoimaStyle.pill(fill, stroke, 2, rad);
    }
}
