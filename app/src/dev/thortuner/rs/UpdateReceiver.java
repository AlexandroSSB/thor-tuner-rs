package dev.thortuner.rs;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

// Restores Display 4 Thor Manager RS overlay after an in-place APK update if it was open before.
public final class UpdateReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context ctx, Intent intent) {
        if (!Intent.ACTION_MY_PACKAGE_REPLACED.equals(intent.getAction())) return;
        boolean wasOpen = ctx.getSharedPreferences("rs_prefs", Context.MODE_PRIVATE)
                .getBoolean("hud_open", false);
        if (wasOpen) {
            OverlayService.toggleHud(ctx);
        }
    }
}
