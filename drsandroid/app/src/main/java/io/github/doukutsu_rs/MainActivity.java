package io.github.doukutsu_rs;

import android.app.AlertDialog;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;

import androidx.appcompat.app.AppCompatActivity;

import java.io.BufferedInputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

public class MainActivity extends AppCompatActivity {
    private static final String TAG = "DoukutsuBundle";
    private static final String BUNDLE_ASSET = "game_bundle.zip";
    private static final String BUNDLE_MARKER = ".bundle_zh_step25_v1";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);

        ActivityUtils.hideSystemBars(this);

        File filesDir = getFilesDir();
        File dataDir = new File(filesDir, "data");
        File headTsc = new File(dataDir, "Head.tsc");
        File marker = new File(filesDir, BUNDLE_MARKER);

        if (marker.exists() && headTsc.exists()) {
            launchGame();
            return;
        }

        TextView statusView = new TextView(this);
        statusView.setText("正在初始化简体中文游戏资源，请稍候...");
        statusView.setTextColor(0xFFFFFFFF);
        statusView.setTextSize(16f);
        statusView.setPadding(48, 48, 48, 48);
        setContentView(statusView);

        new Thread(() -> {
            try {
                extractBundledAssets(filesDir);
                if (!marker.exists()) {
                    try (FileOutputStream fos = new FileOutputStream(marker)) {
                        fos.write('1');
                    }
                }
                runOnUiThread(this::launchGame);
            } catch (IOException e) {
                Log.e(TAG, "Failed to extract bundled game assets", e);
                runOnUiThread(() -> showErrorAndFallback(e.getMessage()));
            }
        }).start();
    }

    private void extractBundledAssets(File destDir) throws IOException {
        String destCanonical = destDir.getCanonicalPath() + File.separator;
        byte[] buffer = new byte[16384];
        try (InputStream assetIn = getAssets().open(BUNDLE_ASSET);
             ZipInputStream zis = new ZipInputStream(new BufferedInputStream(assetIn))) {
            ZipEntry entry;
            while ((entry = zis.getNextEntry()) != null) {
                File outFile = new File(destDir, entry.getName());
                String outCanonical = outFile.getCanonicalPath();
                if (!outCanonical.startsWith(destCanonical)) {
                    throw new IOException("Unsafe zip entry: " + entry.getName());
                }
                if (entry.isDirectory()) {
                    if (!outFile.isDirectory() && !outFile.mkdirs()) {
                        throw new IOException("Failed to create directory: " + outFile);
                    }
                } else {
                    File parent = outFile.getParentFile();
                    if (parent != null && !parent.isDirectory() && !parent.mkdirs()) {
                        throw new IOException("Failed to create parent directory: " + parent);
                    }
                    try (FileOutputStream fos = new FileOutputStream(outFile)) {
                        int count;
                        while ((count = zis.read(buffer)) != -1) {
                            fos.write(buffer, 0, count);
                        }
                    }
                }
                zis.closeEntry();
            }
        }
    }

    private void showErrorAndFallback(String errorMsg) {
        var alert = new AlertDialog.Builder(this);
        alert.setTitle("资源初始化失败");
        alert.setMessage("自动释放内置游戏资源失败：" + errorMsg + "\n是否仍尝试启动游戏？");
        alert.setPositiveButton(android.R.string.yes, (dialog, whichButton) -> launchGame());
        alert.setNegativeButton(android.R.string.no, (dialog, whichButton) -> finish());
        alert.setCancelable(false);
        alert.show();
    }

    private void launchGame() {
        var intent = new Intent(this, GameActivity.class);
        intent.setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        startActivity(intent);
        this.finish();
    }
}
