package dev.thortuner.rs;

import android.content.ComponentName;
import android.content.Context;
import android.media.MediaMetadata;
import android.media.session.MediaController;
import android.media.session.MediaSessionManager;
import android.media.session.PlaybackState;
import android.service.notification.NotificationListenerService;
import android.service.notification.StatusBarNotification;
import java.util.List;

// Optional Media Island backend (#21): exposes active MediaSession metadata & transport
// controls to Display 4 ThorManagerView when Notification Listener access is granted.
public class MediaService extends NotificationListenerService {
    public static final class Snapshot {
        public final String title;
        public final String artist;
        public final boolean playing;
        public final boolean active;

        Snapshot(String title, String artist, boolean playing, boolean active) {
            this.title = title;
            this.artist = artist;
            this.playing = playing;
            this.active = active;
        }
    }

    public static volatile Snapshot latest = new Snapshot("", "", false, false);
    private static volatile MediaController activeCtrl = null;
    private static volatile MediaService instance = null;

    @Override
    public void onListenerConnected() {
        super.onListenerConnected();
        instance = this;
        refresh(this);
    }

    @Override
    public void onListenerDisconnected() {
        activeCtrl = null;
        latest = new Snapshot("", "", false, false);
        instance = null;
        super.onListenerDisconnected();
    }

    @Override
    public void onNotificationPosted(StatusBarNotification sbn) {
        refresh(this);
    }

    @Override
    public void onNotificationRemoved(StatusBarNotification sbn) {
        refresh(this);
    }

    public static void refresh(Context ctx) {
        if (ctx == null || instance == null) return;
        try {
            MediaSessionManager mgr = (MediaSessionManager) ctx.getSystemService(Context.MEDIA_SESSION_SERVICE);
            if (mgr == null) return;
            ComponentName cn = new ComponentName(ctx, MediaService.class);
            List<MediaController> list = mgr.getActiveSessions(cn);
            MediaController pick = null;
            for (MediaController mc : list) {
                PlaybackState ps = mc.getPlaybackState();
                if (ps != null && ps.getState() == PlaybackState.STATE_PLAYING) {
                    pick = mc;
                    break;
                }
                if (pick == null) pick = mc;
            }
            activeCtrl = pick;
            if (pick == null) {
                latest = new Snapshot("", "", false, false);
                return;
            }
            MediaMetadata md = pick.getMetadata();
            String title = "";
            String artist = "";
            if (md != null) {
                title = str(md.getString(MediaMetadata.METADATA_KEY_TITLE));
                if (title.isEmpty()) {
                    title = str(md.getString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE));
                }
                artist = str(md.getString(MediaMetadata.METADATA_KEY_ARTIST));
            }
            PlaybackState ps = pick.getPlaybackState();
            boolean playing = ps != null && ps.getState() == PlaybackState.STATE_PLAYING;
            latest = new Snapshot(title, artist, playing, !title.isEmpty());
        } catch (Throwable ignored) {
            activeCtrl = null;
            latest = new Snapshot("", "", false, false);
        }
    }

    public static void playPause() {
        MediaController mc = activeCtrl;
        if (mc == null) return;
        try {
            PlaybackState ps = mc.getPlaybackState();
            if (ps != null && ps.getState() == PlaybackState.STATE_PLAYING) {
                mc.getTransportControls().pause();
            } else {
                mc.getTransportControls().play();
            }
        } catch (Throwable ignored) { }
    }

    public static void next() {
        MediaController mc = activeCtrl;
        if (mc == null) return;
        try { mc.getTransportControls().skipToNext(); } catch (Throwable ignored) { }
    }

    public static void prev() {
        MediaController mc = activeCtrl;
        if (mc == null) return;
        try { mc.getTransportControls().skipToPrevious(); } catch (Throwable ignored) { }
    }

    private static String str(String s) {
        return s == null ? "" : s.trim();
    }
}
