package io.github.doukutsu_rs;

import static android.os.Build.VERSION.SDK_INT;

import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.os.VibratorManager;
import android.provider.DocumentsContract;
import android.view.DisplayCutout;
import android.view.HapticFeedbackConstants;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.Toast;

import java.io.File;
import java.util.Arrays;

public class GameActivity extends org.libsdl.app.SDLActivity {
    private int[] displayInsets = new int[]{0, 0, 0, 0};
    public float displayDensity = 1f;

    @Override
    protected String[] getLibraries() {
        return new String[] {
            "SDL2",
            "drsandroid"
        };
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        if (SDK_INT >= Build.VERSION_CODES.P && getWindow() != null) {
            WindowManager.LayoutParams lp = getWindow().getAttributes();
            lp.layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            getWindow().setAttributes(lp);
        }
        ActivityUtils.hideSystemBars(this);
    }

    @Override
    public void onAttachedToWindow() {
        super.onAttachedToWindow();
        ActivityUtils.hideSystemBars(this);
        this.updateCutouts();
        this.applyGestureExclusion();
    }

    @Override
    public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        ActivityUtils.hideSystemBars(this);
        this.updateCutouts();
        this.applyGestureExclusion();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            ActivityUtils.hideSystemBars(this);
            this.updateCutouts();
            this.applyGestureExclusion();
        }
    }

    public void triggerHaptic(final int durationMs) {
        try {
            final int clampedMs = Math.max(5, Math.min(durationMs, 40));
            final View decor = getWindow() != null ? getWindow().getDecorView() : null;
            if (decor != null) {
                decor.post(() -> {
                    try {
                        boolean ok = decor.performHapticFeedback(
                                HapticFeedbackConstants.KEYBOARD_TAP,
                                HapticFeedbackConstants.FLAG_IGNORE_GLOBAL_SETTING
                        );
                        if (!ok) {
                            vibrateFallback(clampedMs);
                        }
                    } catch (Throwable ignored) {
                        vibrateFallback(clampedMs);
                    }
                });
            } else {
                vibrateFallback(clampedMs);
            }
        } catch (Throwable ignored) {
            // Never crash if haptic service or permission is unavailable.
        }
    }

    private void vibrateFallback(int durationMs) {
        try {
            Vibrator vibrator = null;
            if (SDK_INT >= Build.VERSION_CODES.S) {
                VibratorManager vm = (VibratorManager) getSystemService(Context.VIBRATOR_MANAGER_SERVICE);
                if (vm != null) {
                    vibrator = vm.getDefaultVibrator();
                }
            } else {
                vibrator = (Vibrator) getSystemService(Context.VIBRATOR_SERVICE);
            }
            if (vibrator == null || !vibrator.hasVibrator()) {
                return;
            }
            if (SDK_INT >= Build.VERSION_CODES.O) {
                vibrator.vibrate(VibrationEffect.createOneShot(durationMs, VibrationEffect.DEFAULT_AMPLITUDE));
            } else {
                vibrator.vibrate(durationMs);
            }
        } catch (Throwable ignored) {
            // Ignore missing permission or hardware vibrator errors.
        }
    }

    private void applyGestureExclusion() {
        if (SDK_INT < Build.VERSION_CODES.Q) {
            return;
        }
        final View decor = getWindow().getDecorView();
        decor.post(() -> {
            int w = decor.getWidth();
            int h = decor.getHeight();
            if (w <= 0 || h <= 0) {
                return;
            }
            float density = getResources().getDisplayMetrics().density;
            int band = Math.min(h, Math.round(200f * density));
            int edge = Math.round(48f * density);
            int top = Math.max(0, h - band);
            java.util.ArrayList<Rect> rects = new java.util.ArrayList<>();
            rects.add(new Rect(0, top, edge, h));
            rects.add(new Rect(Math.max(0, w - edge), top, w, h));
            decor.setSystemGestureExclusionRects(rects);
        });
    }

    private void updateCutouts() {
        Arrays.fill(this.displayInsets, 0);
        this.displayDensity = getResources().getDisplayMetrics().density;

        WindowInsets insets = getWindow().getDecorView().getRootWindowInsets();
        if (insets != null) {
            this.displayInsets[0] = Math.max(this.displayInsets[0], insets.getStableInsetLeft());
            this.displayInsets[1] = Math.max(this.displayInsets[1], insets.getStableInsetTop());
            this.displayInsets[2] = Math.max(this.displayInsets[2], insets.getStableInsetRight());
            this.displayInsets[3] = Math.max(this.displayInsets[3], insets.getStableInsetBottom());

            if (SDK_INT >= Build.VERSION_CODES.P) {
                DisplayCutout cutout = insets.getDisplayCutout();
                if (cutout != null) {
                    this.displayInsets[0] = Math.max(this.displayInsets[0], cutout.getSafeInsetLeft());
                    this.displayInsets[1] = Math.max(this.displayInsets[1], cutout.getSafeInsetTop());
                    this.displayInsets[2] = Math.max(this.displayInsets[2], cutout.getSafeInsetRight());
                    this.displayInsets[3] = Math.max(this.displayInsets[3], cutout.getSafeInsetBottom());
                }
            }
        }
    }

    public void openDir(String path) {
        var uri = DocumentsContract.buildDocumentUri(BuildConfig.DOCUMENTS_AUTHORITY, path);

        var file = new File(path);
        if (!file.isDirectory()) {
            Toast.makeText(getApplicationContext(), R.string.dir_not_found, Toast.LENGTH_LONG).show();
            return;
        }

        var intent = new Intent(Intent.ACTION_VIEW);
        intent.addCategory(Intent.CATEGORY_DEFAULT);
        intent.setDataAndType(uri, DocumentsContract.Document.MIME_TYPE_DIR);
        intent.setFlags(Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);

        try {
            startActivity(intent);
        } catch (ActivityNotFoundException e) {
            Toast.makeText(getApplicationContext(), R.string.no_app_found_to_open_dir, Toast.LENGTH_LONG).show();
        }
    }
}
