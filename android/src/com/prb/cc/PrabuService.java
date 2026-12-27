package com.prb.cc;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.net.ConnectivityManager;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;
import android.system.Os;
import android.util.Log;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileReader;
import java.io.FileWriter;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.net.URL;
import java.security.SecureRandom;
import java.util.Map;

/**
 * Foreground Android service supervising the native ARM64 Bionic prabu-daemon process.
 */
public class PrabuService extends Service {
    public static final int DAEMON_PORT = 45207;
    public static final String DAEMON_HOST = "127.0.0.1";
    private static final String TAG = "PrabuService";
    private static final String CHANNEL_DAEMON = "prabu_daemon";
    private static final String CHANNEL_ATTENTION = "prabu_attention";
    private static final int NOTIF_ID_DAEMON = 1001;
    private static final int NOTIF_ID_ATTENTION = 1002;
    private static final int MAX_RESTARTS = 3;

    private volatile boolean running = false;
    private Process daemonProcess;
    private PowerManager.WakeLock wakeLock;
    private Thread supervisorThread;
    private ConnectivityManager.NetworkCallback networkCallback;

    public static File tokenFile(Context ctx) {
        return new File(RuntimeInstaller.dataDir(ctx), ".host_token");
    }

    public static synchronized String readOrCreateToken(Context ctx) {
        File tf = tokenFile(ctx);
        File parent = tf.getParentFile();
        if (parent != null && !parent.exists()) {
            parent.mkdirs();
        }
        if (tf.exists()) {
            try (BufferedReader br = new BufferedReader(new FileReader(tf))) {
                String line = br.readLine();
                if (line != null && line.trim().length() >= 32) {
                    return line.trim();
                }
            } catch (Exception ignored) {
            }
        }
        byte[] rnd = new byte[32];
        new SecureRandom().nextBytes(rnd);
        StringBuilder sb = new StringBuilder(64);
        for (byte b : rnd) {
            sb.append(String.format("%02x", b));
        }
        String token = sb.toString();
        try (FileWriter fw = new FileWriter(tf)) {
            fw.write(token);
        } catch (Exception e) {
            Log.e(TAG, "Failed writing host token", e);
        }
        try {
            Os.chmod(tf.getAbsolutePath(), 0600);
        } catch (Exception ignored) {
        }
        return token;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        createChannels();
        NetworkConfigWriter.write(this);
        networkCallback = NetworkConfigWriter.registerCallback(this);
        startForeground(NOTIF_ID_DAEMON, buildDaemonNotification("Starting Prabu engine…"));
        PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
        if (pm != null) {
            wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "prabu:daemon");
            wakeLock.setReferenceCounted(false);
            wakeLock.acquire();
        }
        running = true;
        supervisorThread = new Thread(this::superviseDaemon, "prabu-daemon-supervisor");
        supervisorThread.start();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        running = false;
        NetworkConfigWriter.unregisterCallback(this, networkCallback);
        networkCallback = null;
        if (daemonProcess != null) {
            daemonProcess.destroy();
            daemonProcess = null;
        }
        if (wakeLock != null && wakeLock.isHeld()) {
            wakeLock.release();
        }
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    private void superviseDaemon() {
        try {
            RuntimeInstaller.ensureInstalled(this);
        } catch (Exception e) {
            Log.e(TAG, "Runtime install failed", e);
            return;
        }

        File daemonBin = new File(getApplicationInfo().nativeLibraryDir, "libprabu_daemon.so");
        File dataDir = RuntimeInstaller.dataDir(this);
        File prefixDir = RuntimeInstaller.prefixDir(this);
        File webDir = RuntimeInstaller.webDir(this);
        File tokFile = tokenFile(this);
        String token = readOrCreateToken(this);
        SecretVault vault = new SecretVault(this);

        int restarts = 0;
        while (running && restarts <= MAX_RESTARTS) {
            try {
                ProcessBuilder pb = new ProcessBuilder(
                        daemonBin.getAbsolutePath(),
                        "--host", DAEMON_HOST,
                        "--port", String.valueOf(DAEMON_PORT),
                        "--data-dir", dataDir.getAbsolutePath(),
                        "--prefix-dir", prefixDir.getAbsolutePath(),
                        "--web-dir", webDir.getAbsolutePath(),
                        "--token-file", tokFile.getAbsolutePath(),
                        "--pkg-id", getPackageName()
                );
                Map<String, String> env = pb.environment();
                File homeDir = new File(prefixDir, "home");
                File tmpDir = new File(prefixDir, "tmp");
                env.put("PREFIX", prefixDir.getAbsolutePath());
                env.put("HOME", homeDir.getAbsolutePath());
                env.put("TMPDIR", tmpDir.getAbsolutePath());
                env.put("CLAUDE_CODE_TMPDIR", tmpDir.getAbsolutePath());
                env.put("PATH", new File(prefixDir, "bin").getAbsolutePath() + ":" + System.getenv("PATH"));
                env.put("LD_LIBRARY_PATH", new File(prefixDir, "lib").getAbsolutePath());
                env.put("XDG_CONFIG_HOME", new File(homeDir, ".config").getAbsolutePath());
                env.put("XDG_DATA_HOME", new File(homeDir, ".local/share").getAbsolutePath());
                env.put("XDG_CACHE_HOME", new File(homeDir, ".cache").getAbsolutePath());
                File certFile = new File(prefixDir, "etc/tls/cert.pem");
                if (certFile.exists()) {
                    env.put("SSL_CERT_FILE", certFile.getAbsolutePath());
                    env.put("NODE_EXTRA_CA_CERTS", certFile.getAbsolutePath());
                }
                File openUrlBin = new File(prefixDir, "bin/prabu-open-url");
                File xdgOpen = new File(prefixDir, "bin/xdg-open");
                if (openUrlBin.exists()) {
                    env.put("BROWSER", openUrlBin.getAbsolutePath());
                } else if (xdgOpen.exists()) {
                    env.put("BROWSER", xdgOpen.getAbsolutePath());
                }
                env.put("PRABU_HOST_TOKEN", token);
                env.put("PRABU_PKG_ID", getPackageName());
                for (Map.Entry<String, String> s : vault.loadAll().entrySet()) {
                    if (s.getValue() != null && !s.getValue().isEmpty()) {
                        env.put(s.getKey(), s.getValue());
                    }
                }
                pb.redirectErrorStream(true);
                daemonProcess = pb.start();
                updateNotification("Running locally on 127.0.0.1:" + DAEMON_PORT);

                try (BufferedReader br = new BufferedReader(
                        new InputStreamReader(daemonProcess.getInputStream()))) {
                    String line;
                    while ((line = br.readLine()) != null) {
                        Log.i("prabu-daemon", line);
                    }
                }
                int code = daemonProcess.waitFor();
                Log.w(TAG, "prabu-daemon exited with code " + code);
            } catch (Exception e) {
                Log.e(TAG, "Failed launching prabu-daemon", e);
            }
            if (!running) break;
            restarts++;
            try {
                Thread.sleep(1500L);
            } catch (InterruptedException ignored) {
                break;
            }
        }
    }

    public static boolean isDaemonHealthy(String token) {
        try {
            URL url = new URL("http://" + DAEMON_HOST + ":" + DAEMON_PORT + "/api/info");
            HttpURLConnection conn = (HttpURLConnection) url.openConnection();
            conn.setConnectTimeout(600);
            conn.setReadTimeout(600);
            conn.setRequestProperty("Authorization", "Bearer " + token);
            int code = conn.getResponseCode();
            conn.disconnect();
            return code == 200;
        } catch (Exception e) {
            return false;
        }
    }

    public static void showAttentionNotification(Context ctx, String title, String body) {
        NotificationManager nm = (NotificationManager) ctx.getSystemService(NOTIFICATION_SERVICE);
        if (nm == null) return;
        Intent open = new Intent(ctx, MainActivity.class);
        PendingIntent pi = PendingIntent.getActivity(ctx, 0, open, PendingIntent.FLAG_UPDATE_CURRENT);
        Notification n = new Notification.Builder(ctx, CHANNEL_ATTENTION)
                .setSmallIcon(android.R.drawable.ic_dialog_info)
                .setContentTitle(title)
                .setContentText(body)
                .setContentIntent(pi)
                .setAutoCancel(true)
                .build();
        nm.notify(NOTIF_ID_ATTENTION, n);
    }

    private void createChannels() {
        NotificationManager nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        if (nm == null) return;
        NotificationChannel chDaemon = new NotificationChannel(
                CHANNEL_DAEMON,
                getString(R.string.notif_channel_daemon),
                NotificationManager.IMPORTANCE_LOW
        );
        NotificationChannel chAttention = new NotificationChannel(
                CHANNEL_ATTENTION,
                getString(R.string.notif_channel_attention),
                NotificationManager.IMPORTANCE_DEFAULT
        );
        nm.createNotificationChannel(chDaemon);
        nm.createNotificationChannel(chAttention);
    }

    private void updateNotification(String text) {
        NotificationManager nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        if (nm != null) {
            nm.notify(NOTIF_ID_DAEMON, buildDaemonNotification(text));
        }
    }

    private Notification buildDaemonNotification(String text) {
        Intent open = new Intent(this, MainActivity.class);
        PendingIntent pi = PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_UPDATE_CURRENT);
        Notification.Builder b = Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
                ? new Notification.Builder(this, CHANNEL_DAEMON)
                : new Notification.Builder(this);
        return b.setSmallIcon(android.R.drawable.stat_notify_sync_noanim)
                .setContentTitle(getString(R.string.app_name))
                .setContentText(text)
                .setContentIntent(pi)
                .setOngoing(true)
                .build();
    }
}
