package com.skinplay;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioManager;
import android.os.Build;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.os.SystemClock;
import android.view.MotionEvent;
import android.view.View;

import androidx.media3.common.C;
import androidx.media3.common.Format;
import androidx.media3.common.MediaMetadata;
import androidx.media3.common.Player;
import androidx.media3.common.Tracks;

import java.text.Normalizer;
import java.util.HashMap;
import java.util.Map;

/**
 * Ventana principal (275x116 px del skin clásico) escalada al ancho de la pantalla.
 * Cada parte se toma de la hoja del skin; si el skin no la trae, se dibuja con el estilo propio.
 */
public class SkinView extends View {

    public interface Host {
        void onMenu();
        void onTogglePlaylist();
        boolean isPlaylistShown();
        void onEqualizer();          // toque: ventana EQ del skin
        void onSystemEqualizer();    // mantener presionado: EQ del sistema
        boolean isEqShown();
        void onBalanceChanged();
        void onMinimize();
        void onClose();
        void onVisModeChanged(int mode);
        void onAnalyzer();           // mantener presionado el visualizador: analizador (modo oculto)
    }

    static final int W = 275, H = 116;
    private static final int STOP = 0, PLAY = 1, PAUSE = 2;

    // Zonas táctiles (coordenadas del skin)
    private static final String[] IDS = {"prev", "play", "pause", "stop", "next", "eject", "shuffle", "repeat",
            "eq", "pl", "pos", "vol", "bal", "time", "vis", "options", "minimize", "close"};
    private static final int[][] HIT = {
            {16, 88, 23, 18}, {39, 88, 23, 18}, {62, 88, 23, 18}, {85, 88, 23, 18}, {108, 88, 22, 18},
            {136, 88, 22, 18}, {164, 88, 47, 17}, {211, 88, 28, 17},
            {219, 56, 23, 14}, {242, 56, 23, 14}, {16, 67, 248, 20}, {105, 54, 72, 18}, {177, 54, 40, 18}, {36, 24, 66, 17}, {22, 42, 80, 20},
            {2, 0, 16, 14}, {241, 0, 12, 14}, {262, 0, 13, 14}};

    private static final Map<Character, int[]> GLYPHS = new HashMap<>();

    static {
        String r0 = "abcdefghijklmnopqrstuvwxyz\"@";
        for (int i = 0; i < r0.length(); i++) GLYPHS.put(r0.charAt(i), new int[]{i, 0});
        String r1 = "0123456789….:()-'!_+\\/[]^&%,=$#";
        for (int i = 0; i < r1.length(); i++) GLYPHS.put(r1.charAt(i), new int[]{i, 1});
        String r2 = "åöä?*";
        for (int i = 0; i < r2.length(); i++) GLYPHS.put(r2.charAt(i), new int[]{i, 2});
        GLYPHS.put('<', new int[]{13, 1});
        GLYPHS.put('>', new int[]{14, 1});
        GLYPHS.put('{', new int[]{22, 1});
        GLYPHS.put('}', new int[]{23, 1});
        GLYPHS.put(';', new int[]{12, 1});
        GLYPHS.put('|', new int[]{21, 1});
        GLYPHS.put('~', new int[]{15, 1});
        GLYPHS.put('`', new int[]{16, 1});
    }

    private Skin skin = Skin.builtIn();
    private Player player;
    private Host host;

    private final Paint px = new Paint();                       // bitmaps sin suavizado (pixel art)
    private final Paint fp = new Paint(Paint.ANTI_ALIAS_FLAG);  // dibujo propio
    private final Paint tp = new Paint(Paint.ANTI_ALIAS_FLAG);  // texto propio
    private final Rect src = new Rect();
    private final RectF dst = new RectF();
    private final Path path = new Path();

    private float scale = 1, offX = 0;
    private String pressed;
    private boolean dragPos, dragVol, dragBal, remaining;
    private boolean longFired;
    private long lastBalTap;

    private String seekText(long dur) {
        return Tr.s("Ir a: ", "Seek to: ") + Track.time((long) (posFrac * dur)) + "/" + Track.time(dur) + " (" + pct(posFrac) + ")";
    }
    private final Runnable longEq = () -> {
        if (!"eq".equals(pressed) || host == null) return;
        longFired = true;
        pressed = null;
        performHapticFeedback(android.view.HapticFeedbackConstants.LONG_PRESS);
        invalidate();
        host.onSystemEqualizer();
    };
    private final Runnable longVis = () -> {
        if (!"vis".equals(pressed) || host == null) return;
        longFired = true;
        pressed = null;
        performHapticFeedback(android.view.HapticFeedbackConstants.LONG_PRESS);
        invalidate();
        host.onAnalyzer();
    };
    private float posFrac, volFrac;
    private int marquee;
    private long lastStep;
    private boolean ticking;

    private final Vis vis = new Vis();
    private int visMode = Vis.SPECTRUM;
    private boolean visShown;

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            long now = SystemClock.uptimeMillis();
            if (now - lastStep >= 220) {
                marquee += 5;
                lastStep = now;
            }
            invalidate();
            // ~30 cuadros/s mientras el visualizador se mueve; si no, lo justo para el título y el tiempo
            if (ticking) postDelayed(this, visMode != Vis.OFF && (visShown || mode() == PLAY) ? 33 : 110);
        }
    };

    // Volumen = volumen multimedia del sistema (el mismo de los botones del teléfono)
    private final AudioManager audio;
    private float sysVol = 1;
    private final BroadcastReceiver volumeReceiver = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            readSystemVolume();
            invalidate();
        }
    };

    public SkinView(Context c) {
        super(c);
        audio = (AudioManager) c.getSystemService(Context.AUDIO_SERVICE);
        px.setFilterBitmap(false);
        px.setAntiAlias(false);
        px.setDither(false);
        tp.setTypeface(Typeface.MONOSPACE);
    }

    public void setSkin(Skin s) {
        skin = s;
        marquee = 0;
        invalidate();
    }

    public void setPlayer(Player p) {
        player = p;
        invalidate();
    }

    public void setHost(Host h) {
        host = h;
    }

    public void setVisMode(int m) {
        visMode = m;
        VisTap.INSTANCE.enabled = ticking && m != Vis.OFF;
        invalidate();
    }

    public int visMode() {
        return visMode;
    }

    public void start() {
        if (ticking) return;
        ticking = true;
        VisTap.INSTANCE.enabled = visMode != Vis.OFF;
        readSystemVolume();
        IntentFilter f = new IntentFilter("android.media.VOLUME_CHANGED_ACTION");
        if (Build.VERSION.SDK_INT >= 33) getContext().registerReceiver(volumeReceiver, f, Context.RECEIVER_NOT_EXPORTED);
        else getContext().registerReceiver(volumeReceiver, f);
        post(tick);
    }

    private void readSystemVolume() {
        int max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC);
        sysVol = max > 0 ? audio.getStreamVolume(AudioManager.STREAM_MUSIC) / (float) max : 1;
    }

    private void setSystemVolume(float f) {
        int max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC);
        int idx = Math.round(f * max);
        if (idx == audio.getStreamVolume(AudioManager.STREAM_MUSIC)) return;
        try {
            audio.setStreamVolume(AudioManager.STREAM_MUSIC, idx, 0);
        } catch (SecurityException ignored) {
            // p. ej. "No molestar" puede impedirlo
        }
        readSystemVolume();
    }

    public void stop() {
        ticking = false;
        VisTap.INSTANCE.enabled = false;
        removeCallbacks(tick);
        try {
            getContext().unregisterReceiver(volumeReceiver);
        } catch (IllegalArgumentException ignored) {
        }
    }

    /** Pantalla px por px del skin (igual para la ventana principal y la lista). */
    public float pixelScale() {
        if (getWidth() == 0 || getHeight() == 0) return 1;
        return Math.min(getWidth() / (float) W, getHeight() / (float) H);
    }

    @Override
    protected void onMeasure(int wSpec, int hSpec) {
        int w = MeasureSpec.getSize(wSpec);
        int h = Math.round(w * (float) H / W);
        int maxH = Math.round(getResources().getDisplayMetrics().heightPixels * 0.42f);
        if (h > maxH) h = maxH;
        setMeasuredDimension(w, h);
    }

    // ------------------------------------------------------------------ dibujo

    @Override
    protected void onDraw(Canvas c) {
        scale = pixelScale();
        offX = (getWidth() - W * scale) / 2f;
        c.save();
        c.translate(offX, 0);
        c.scale(scale, scale);

        int mode = mode();
        long pos = player == null ? 0 : Math.max(0, player.getCurrentPosition());
        long dur = player == null ? C.TIME_UNSET : player.getDuration();

        if (!blit(c, "main", 0, 0, 275, 116, 0, 0)) fbMain(c);
        if (!blit(c, "titlebar", 27, 0, 275, 14, 0, 0)) fbTitle(c);
        smallButton(c, "options", 0, "options".equals(pressed) ? 9 : 0, 6, 3);
        smallButton(c, "minimize", 9, "minimize".equals(pressed) ? 9 : 0, 244, 3);
        smallButton(c, "shade", 0, 18, 254, 3);
        smallButton(c, "close", 18, "close".equals(pressed) ? 9 : 0, 264, 3);
        blit(c, "titlebar", 304, 0, 8, 43, 10, 22); // clutterbar

        visShown = visMode != Vis.OFF && vis.update(visMode, mode == PLAY, skin.visColors);
        if (visShown) {
            src.set(0, 0, Vis.W, Vis.H);
            dst.set(24, 43, 24 + Vis.W, 43 + Vis.H);
            c.drawBitmap(vis.bitmap, src, dst, px);
        }
        drawPlayState(c, mode);
        if (mode != STOP) drawTime(c, mode, pos, dur);
        drawMarquee(c, mode, dur);
        drawInfo(c, mode);

        // Volumen
        float vol = dragVol ? volFrac : sysVol;
        int vi = Math.round(vol * 27);
        if (!blit(c, "volume", 0, vi * 15, 68, 13, 107, 57)) fbSlider(c, 107, 68, vol, 0xFF3FD46E);
        if (!blit(c, "volume", dragVol ? 0 : 15, 422, 14, 11, 107 + vol * 54, 58) && skin.get("volume") == null)
            fbThumb(c, 107 + vol * 54, 58, 14, 11, dragVol);
        // Balance: el fondo pasa de verde (centro) a rojo (extremos), como en el original
        float bal = EqProcessor.balance;
        int bi = Math.round(Math.abs(bal) * 27);
        float bx = 177 + (bal + 1) / 2f * 24;
        if (!blit(c, "balance", 9, bi * 15, 38, 13, 177, 57)) fbBalance(c, bal);
        if (!blit(c, "balance", dragBal ? 0 : 15, 422, 14, 11, bx, 58) && skin.get("balance") == null)
            fbThumb(c, bx, 58, 14, 11, dragBal);

        // EQ / PL
        boolean pl = host != null && host.isPlaylistShown();
        boolean eqShown = host != null && host.isEqShown();
        toggleButton(c, "shufrep", "eq", eqShown, 0, 61, 46, 61, 23, 12, 219, 58, "EQ");
        toggleButton(c, "shufrep", "pl", pl, 23, 61, 69, 61, 23, 12, 242, 58, "PL");

        // Barra de avance
        if (!blit(c, "posbar", 0, 0, 248, 10, 16, 72)) fbGroove(c, 16, 75, 248);
        if (mode != STOP && dur != C.TIME_UNSET && dur > 0) {
            float f = dragPos ? posFrac : Math.min(1f, pos / (float) dur);
            float x = 16 + f * (248 - 29);
            if (!blit(c, "posbar", dragPos ? 278 : 248, 0, 29, 10, x, 72) && skin.get("posbar") == null)
                fbThumb(c, x, 72, 29, 10, dragPos);
        }

        // Botones de transporte
        cbutton(c, "prev", 0, 23, 18, 16, 88);
        cbutton(c, "play", 23, 23, 18, 39, 88);
        cbutton(c, "pause", 46, 23, 18, 62, 88);
        cbutton(c, "stop", 69, 23, 18, 85, 88);
        cbutton(c, "next", 92, 22, 18, 108, 88);
        cbutton(c, "eject", 114, 22, 16, 136, 89);

        boolean sh = player != null && player.getShuffleModeEnabled();
        boolean rp = player != null && player.getRepeatMode() != Player.REPEAT_MODE_OFF;
        int shY = (sh ? 30 : 0) + ("shuffle".equals(pressed) ? 15 : 0);
        if (!blit(c, "shufrep", 28, shY, 47, 15, 164, 89)) fbToggle(c, 164, 89, 47, 15, "SHUFFLE", sh);
        int rpY = (rp ? 30 : 0) + ("repeat".equals(pressed) ? 15 : 0);
        if (!blit(c, "shufrep", 0, rpY, 28, 15, 210, 89)) fbToggle(c, 210, 89, 28, 15, "REPEAT", rp);

        c.restore();
    }

    private boolean blit(Canvas c, String sheet, int sx, int sy, int w, int h, float dx, float dy) {
        Bitmap b = skin.get(sheet);
        if (b == null || sx + w > b.getWidth() || sy + h > b.getHeight()) return false;
        src.set(sx, sy, sx + w, sy + h);
        dst.set(dx, dy, dx + w, dy + h);
        c.drawBitmap(b, src, dst, px);
        return true;
    }

    private int mode() {
        if (player == null || player.getMediaItemCount() == 0) return STOP;
        int st = player.getPlaybackState();
        if (st == Player.STATE_IDLE || st == Player.STATE_ENDED) return STOP;
        return player.getPlayWhenReady() ? PLAY : PAUSE;
    }

    private void drawPlayState(Canvas c, int mode) {
        if (skin.get("playpaus") != null) {
            if (mode == PLAY) {
                blit(c, "playpaus", 36, 0, 3, 9, 24, 28);
                blit(c, "playpaus", 0, 0, 9, 9, 26, 28);
            } else {
                blit(c, "playpaus", mode == PAUSE ? 9 : 18, 0, 9, 9, 26, 28);
            }
            return;
        }
        fp.setStyle(Paint.Style.FILL);
        fp.setShader(null);
        fp.setColor(mode == PLAY ? 0xFF3FD46E : 0xFFB8C2D8);
        if (mode == PLAY) {
            path.reset();
            path.moveTo(27, 29);
            path.lineTo(33, 32.5f);
            path.lineTo(27, 36);
            path.close();
            c.drawPath(path, fp);
        } else if (mode == PAUSE) {
            c.drawRect(27, 29, 29, 36, fp);
            c.drawRect(31, 29, 33, 36, fp);
        } else {
            c.drawRect(27, 29.5f, 33, 35.5f, fp);
        }
    }

    private void drawTime(Canvas c, int mode, long pos, long dur) {
        if (mode == PAUSE && (SystemClock.uptimeMillis() / 500) % 2 == 1) return; // parpadea en pausa
        boolean rem = remaining && dur != C.TIME_UNSET && dur > 0;
        long t = rem ? Math.max(0, dur - pos) : pos;
        int secs = (int) (t / 1000);
        int m = (secs / 60) % 100, s = secs % 60;
        digit(c, m / 10, 48);
        digit(c, m % 10, 60);
        digit(c, s / 10, 78);
        digit(c, s % 10, 90);
        if (rem) {
            if (!blit(c, "nums_ex", 99, 0, 9, 13, 36, 26) && !blit(c, "numbers", 20, 6, 5, 1, 38, 32)) {
                fp.setShader(null);
                fp.setStyle(Paint.Style.FILL);
                fp.setColor(0xFF3FD46E);
                c.drawRect(38, 32, 44, 33.4f, fp);
            }
        }
    }

    private void digit(Canvas c, int d, float x) {
        String sheet = skin.get("nums_ex") != null ? "nums_ex" : "numbers";
        if (blit(c, sheet, d * 9, 0, 9, 13, x, 26)) return;
        tp.setColor(0xFF3FD46E);
        tp.setTextSize(13.5f);
        tp.setFakeBoldText(true);
        c.drawText(String.valueOf(d), x + 0.8f, 38.3f, tp);
        tp.setFakeBoldText(false);
    }

    // Texto temporal en el marcador mientras se mueve un control ("Volumen: 52%"), como el original
    private String status;
    private long statusUntil;

    /** Muestra {@code s} en lugar del título por un momento (se renueva en cada llamada). */
    public void showStatus(String s) {
        status = s;
        statusUntil = SystemClock.uptimeMillis() + 1000;
        invalidate();
    }

    private static String pct(float f) {
        return Math.round(f * 100) + "%";
    }

    private static String balanceText(float b) {
        return Math.abs(b) < 0.005f ? Tr.s("Balance: centro", "Balance: center")
                : "Balance: " + pct(Math.abs(b)) + (b < 0 ? Tr.s(" izquierda", " left") : Tr.s(" derecha", " right"));
    }

    private void drawMarquee(Canvas c, int mode, long dur) {
        if (status != null && SystemClock.uptimeMillis() < statusUntil) {
            c.save();
            c.clipRect(111, 27, 265, 33);
            drawText(c, status, 111, 27);
            c.restore();
            return;
        }
        status = null;
        String text = "DurAmp";
        if (player != null && player.getMediaItemCount() > 0) {
            MediaMetadata md = player.getMediaMetadata();
            String title = md.title == null ? "" : md.title.toString();
            String artist = md.artist == null ? "" : md.artist.toString();
            StringBuilder sb = new StringBuilder();
            sb.append(player.getCurrentMediaItemIndex() + 1).append(". ");
            if (!artist.isEmpty()) sb.append(artist).append(" - ");
            sb.append(title);
            if (dur != C.TIME_UNSET && dur > 0) sb.append(" (").append(Track.time(dur)).append(")");
            text = sb.toString();
        }
        c.save();
        c.clipRect(111, 27, 265, 33);
        float w = textWidth(text);
        if (w <= 154) {
            drawText(c, text, 111, 27);
        } else {
            String full = text + "  ***  ";
            float loop = textWidth(full);
            float o = marquee % loop;
            drawText(c, full, 111 - o, 27);
            drawText(c, full, 111 - o + loop, 27);
        }
        c.restore();
    }

    private String rateId;
    private volatile int rateValue;

    /** FLAC y otros no declaran su bitrate: se calcula el promedio (tamaño del audio / duración), una vez por canción. */
    private int averageBitrate() {
        androidx.media3.common.MediaItem mi = player.getCurrentMediaItem();
        Track t = mi == null ? null : Library.get(mi.mediaId);
        if (t == null || t.durationMs <= 0) return 0;
        if (!t.uri.equals(rateId)) {
            rateId = t.uri;
            rateValue = 0;
            new Thread(() -> {
                long bytes = audioBytes(new java.io.File(t.path));
                post(() -> {
                    if (!t.uri.equals(rateId)) return;
                    rateValue = (int) Math.min(Integer.MAX_VALUE, bytes * 8000 / t.durationMs);
                    invalidate();
                });
            }).start();
        }
        return rateValue;
    }

    /** Tamaño del archivo; en FLAC, sin los metadatos del principio (la carátula puede pesar varios MB). */
    private static long audioBytes(java.io.File f) {
        long size = f.length();
        try (java.io.RandomAccessFile r = new java.io.RandomAccessFile(f, "r")) {
            if (r.readInt() != 0x664C6143) return size; // "fLaC"
            long pos = 4;
            int head;
            do {
                r.seek(pos);
                head = r.readInt(); // 1 bit "último", 7 de tipo, 24 de largo
                pos += 4 + (head & 0xFFFFFF);
            } while (head >= 0 && pos < size);
            return pos < size ? size - pos : size;
        } catch (java.io.IOException e) {
            return size;
        }
    }

    private void drawInfo(Canvas c, int mode) {
        int channels = Format.NO_VALUE, rate = Format.NO_VALUE, bitrate = Format.NO_VALUE;
        if (player != null && mode != STOP) {
            for (Tracks.Group g : player.getCurrentTracks().getGroups()) {
                if (g.getType() != C.TRACK_TYPE_AUDIO) continue;
                for (int i = 0; i < g.length; i++) {
                    if (!g.isTrackSelected(i)) continue;
                    Format f = g.getTrackFormat(i);
                    channels = f.channelCount;
                    rate = f.sampleRate;
                    bitrate = f.averageBitrate != Format.NO_VALUE ? f.averageBitrate : f.bitrate;
                }
            }
        }
        if (bitrate <= 0 && channels != Format.NO_VALUE) bitrate = averageBitrate();
        if (bitrate > 0) {
            String k = String.valueOf(Math.min(9999, Math.round(bitrate / 1000f)));
            if (k.length() <= 3) {
                drawText(c, k, 111 + (3 - k.length()) * 5, 43);
            } else { // sin pérdida: 4 cifras, ocupando el recuadro entero (el clásico solo previó 3)
                c.save();
                c.clipRect(108, 40, 127, 52);
                drawText(c, k, 108, 43);
                c.restore();
            }
        }
        if (rate > 0) {
            String k = String.valueOf(Math.min(99, Math.round(rate / 1000f)));
            drawText(c, k, 156 + (2 - k.length()) * 5, 43);
        }
        boolean stereo = channels >= 2, mono = channels == 1;
        if (skin.get("monoster") != null) {
            blit(c, "monoster", 29, mono ? 0 : 12, 27, 12, 212, 41);
            blit(c, "monoster", 0, stereo ? 0 : 12, 29, 12, 239, 41);
        } else {
            tp.setTextSize(5.5f);
            tp.setColor(mono ? 0xFF3FD46E : 0xFF26352E);
            c.drawText("MONO", 215, 49, tp);
            tp.setColor(stereo ? 0xFF3FD46E : 0xFF26352E);
            c.drawText("STEREO", 240, 49, tp);
        }
    }

    // ------------------------------------------------------------------ texto

    private float textWidth(String s) {
        if (skin.get("text") != null) return s.length() * 5;
        tp.setTextSize(6.6f);
        return tp.measureText(s);
    }

    private void drawText(Canvas c, String s, float x, float y) {
        if (skin.get("text") == null) {
            tp.setTextSize(6.6f);
            tp.setColor(0xFF3FD46E);
            c.drawText(s, x, y + 5.6f, tp);
            return;
        }
        for (int i = 0; i < s.length(); i++) {
            int[] g = glyph(s.charAt(i));
            float gx = x + i * 5;
            if (gx > 280 || gx < -10) continue;
            if (g == null || !blit(c, "text", g[0] * 5, g[1] * 6, 5, 6, gx, y)) blit(c, "text", 150, 0, 5, 6, gx, y);
        }
    }

    static int[] glyph(char ch) {
        char l = Character.toLowerCase(ch);
        int[] g = GLYPHS.get(l);
        if (g != null) return g;
        String n = Normalizer.normalize(String.valueOf(l), Normalizer.Form.NFD);
        return n.isEmpty() ? null : GLYPHS.get(n.charAt(0));
    }

    // ------------------------------------------------------------------ botones

    private void cbutton(Canvas c, String id, int sx, int w, int h, int x, int y) {
        boolean down = id.equals(pressed);
        if (blit(c, "cbuttons", sx, down ? h : 0, w, h, x, y)) return;
        fbButton(c, x, y, w, h, down);
        float cx = x + w / 2f, cy = y + h / 2f;
        fp.setShader(null);
        fp.setStyle(Paint.Style.FILL);
        fp.setColor(0xFFD8E0F0);
        path.reset();
        switch (id) {
            case "prev":
                c.drawRect(cx - 6, cy - 3, cx - 5, cy + 3, fp);
                tri(cx - 5, cy, cx, cy - 3, cx, cy + 3);
                tri(cx, cy, cx + 5, cy - 3, cx + 5, cy + 3);
                break;
            case "next":
                c.drawRect(cx + 5, cy - 3, cx + 6, cy + 3, fp);
                tri(cx + 5, cy, cx, cy - 3, cx, cy + 3);
                tri(cx, cy, cx - 5, cy - 3, cx - 5, cy + 3);
                break;
            case "play":
                tri(cx - 3, cy - 4, cx - 3, cy + 4, cx + 4, cy);
                break;
            case "pause":
                c.drawRect(cx - 3.5f, cy - 4, cx - 1.5f, cy + 4, fp);
                c.drawRect(cx + 1.5f, cy - 4, cx + 3.5f, cy + 4, fp);
                break;
            case "stop":
                c.drawRect(cx - 3.5f, cy - 3.5f, cx + 3.5f, cy + 3.5f, fp);
                break;
            case "eject":
                tri(cx - 4, cy + 0.5f, cx + 4, cy + 0.5f, cx, cy - 4);
                c.drawRect(cx - 4, cy + 2, cx + 4, cy + 3.5f, fp);
                break;
        }
        c.drawPath(path, fp);
    }

    private void tri(float x1, float y1, float x2, float y2, float x3, float y3) {
        path.moveTo(x1, y1);
        path.lineTo(x2, y2);
        path.lineTo(x3, y3);
        path.close();
    }

    private void smallButton(Canvas c, String id, int sx, int sy, int x, int y) {
        if (blit(c, "titlebar", sx, sy, 9, 9, x, y)) return;
        if (skin.get("titlebar") != null) return;
        fbButton(c, x, y, 9, 9, id.equals(pressed));
        fp.setShader(null);
        fp.setStyle(Paint.Style.STROKE);
        fp.setStrokeWidth(1f);
        fp.setColor(0xFFD8E0F0);
        switch (id) {
            case "close":
                c.drawLine(x + 2.5f, y + 2.5f, x + 6.5f, y + 6.5f, fp);
                c.drawLine(x + 6.5f, y + 2.5f, x + 2.5f, y + 6.5f, fp);
                break;
            case "minimize":
                c.drawLine(x + 2.5f, y + 6.5f, x + 6.5f, y + 6.5f, fp);
                break;
            case "options":
                c.drawLine(x + 2.5f, y + 3f, x + 6.5f, y + 3f, fp);
                c.drawLine(x + 2.5f, y + 4.75f, x + 6.5f, y + 4.75f, fp);
                c.drawLine(x + 2.5f, y + 6.5f, x + 6.5f, y + 6.5f, fp);
                break;
            case "shade":
                c.drawRect(x + 2.5f, y + 2.5f, x + 6.5f, y + 5f, fp);
                break;
        }
    }

    private void toggleButton(Canvas c, String sheet, String id, boolean on, int sx, int sy, int pressedX,
                              int pressedY, int w, int h, int x, int y, String label) {
        boolean down = id.equals(pressed);
        int bx = down ? pressedX : sx;
        int by = (down ? pressedY : sy) + (on ? 12 : 0);
        if (blit(c, sheet, bx, by, w, h, x, y)) return;
        if (blit(c, sheet, sx, sy + (on ? 12 : 0), w, h, x, y)) return; // skin sin estado "presionado"
        fbToggle(c, x, y, w, h, label, on);
    }

    // ------------------------------------------------------------------ estilo propio

    private void fbMain(Canvas c) {
        fp.setStyle(Paint.Style.FILL);
        fp.setShader(new LinearGradient(0, 0, 0, H, 0xFF2A3147, 0xFF151A28, Shader.TileMode.CLAMP));
        c.drawRect(0, 0, W, H, fp);
        fp.setShader(null);
        fp.setColor(0xFF06080D);
        c.drawRoundRect(20, 22, 104, 62, 2, 2, fp);    // tiempo
        c.drawRoundRect(108, 23, 268, 36, 2, 2, fp);   // título
        c.drawRoundRect(108, 40, 130, 51, 1.5f, 1.5f, fp); // kbps
        c.drawRoundRect(153, 40, 169, 51, 1.5f, 1.5f, fp); // khz
        c.drawRoundRect(211, 40, 268, 53, 1.5f, 1.5f, fp); // mono/estéreo
        fp.setColor(0xFF3FD46E);
        c.drawRect(71, 30, 73, 32, fp);
        c.drawRect(71, 34, 73, 36, fp);
        tp.setTextSize(5f);
        tp.setColor(0xFF8892AC);
        c.drawText("kbps", 132, 49, tp);
        c.drawText("khz", 171, 49, tp);
        fp.setColor(0xFF39425C);
        c.drawRect(0, 115, W, 116, fp);
    }

    private void fbTitle(Canvas c) {
        fp.setStyle(Paint.Style.FILL);
        fp.setShader(new LinearGradient(0, 0, 0, 14, 0xFF3D4A73, 0xFF1C2236, Shader.TileMode.CLAMP));
        c.drawRect(0, 0, W, 14, fp);
        fp.setShader(null);
        tp.setTextSize(7f);
        tp.setColor(0xFFE6ECF8);
        tp.setFakeBoldText(true);
        String t = "D U R A M P";
        c.drawText(t, (W - tp.measureText(t)) / 2f, 9.6f, tp);
        tp.setFakeBoldText(false);
    }

    private void fbButton(Canvas c, float x, float y, float w, float h, boolean down) {
        fp.setStyle(Paint.Style.FILL);
        fp.setShader(new LinearGradient(0, y, 0, y + h, down ? 0xFF1B2030 : 0xFF46506E,
                down ? 0xFF2A3147 : 0xFF262C40, Shader.TileMode.CLAMP));
        c.drawRoundRect(x + 0.5f, y + 0.5f, x + w - 0.5f, y + h - 0.5f, 1.5f, 1.5f, fp);
        fp.setShader(null);
        fp.setStyle(Paint.Style.STROKE);
        fp.setStrokeWidth(0.6f);
        fp.setColor(0xFF0B0E16);
        c.drawRoundRect(x + 0.5f, y + 0.5f, x + w - 0.5f, y + h - 0.5f, 1.5f, 1.5f, fp);
        fp.setStyle(Paint.Style.FILL);
    }

    private void fbToggle(Canvas c, float x, float y, float w, float h, String label, boolean on) {
        fbButton(c, x, y, w, h, label.equalsIgnoreCase(pressed));
        tp.setTextSize(5.2f);
        tp.setColor(on ? 0xFF3FD46E : 0xFF8892AC);
        c.drawText(label, x + (w - tp.measureText(label)) / 2f, y + h / 2f + 1.9f, tp);
    }

    private void fbGroove(Canvas c, float x, float y, float w) {
        fp.setShader(null);
        fp.setStyle(Paint.Style.FILL);
        fp.setColor(0xFF06080D);
        c.drawRoundRect(x, y, x + w, y + 4, 2, 2, fp);
    }

    private void fbSlider(Canvas c, float x, float w, float value, int color) {
        fbGroove(c, x, 61.5f, w);
        if (color != 0 && value > 0) {
            fp.setColor(color);
            c.drawRoundRect(x, 61.5f, x + w * value, 65.5f, 2, 2, fp);
        }
    }

    private void fbBalance(Canvas c, float bal) {
        fbGroove(c, 177, 61.5f, 38);
        if (Math.abs(bal) > 0.01f) {
            fp.setColor(0xFF3FD46E);
            float mid = 177 + 19, end = 177 + (bal + 1) / 2f * 38;
            c.drawRect(Math.min(mid, end), 61.5f, Math.max(mid, end), 65.5f, fp);
        }
        fp.setColor(0xFF8892AC);
        c.drawRect(177 + 18.75f, 60.5f, 177 + 19.25f, 66.5f, fp);
    }

    private void fbThumb(Canvas c, float x, float y, float w, float h, boolean down) {
        fp.setStyle(Paint.Style.FILL);
        fp.setShader(new LinearGradient(0, y, 0, y + h, down ? 0xFFA8B8E6 : 0xFF8494C2, 0xFF4E5A80,
                Shader.TileMode.CLAMP));
        c.drawRoundRect(x, y, x + w, y + h, 2, 2, fp);
        fp.setShader(null);
    }

    // ------------------------------------------------------------------ toques

    private String hit(float x, float y) {
        for (int i = 0; i < IDS.length; i++) {
            int[] r = HIT[i];
            if (x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]) return IDS[i];
        }
        return null;
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        float x = (e.getX() - offX) / scale, y = e.getY() / scale;
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                pressed = hit(x, y);
                longFired = false; // si no, tras mantener presionado EQ o el visualizador los demás botones no responden
                if (pressed == null) return false;
                if (pressed.equals("pos")) {
                    long dur = player == null ? C.TIME_UNSET : player.getDuration();
                    if (mode() == STOP || dur == C.TIME_UNSET || dur <= 0) {
                        pressed = null;
                        return false;
                    }
                    dragPos = true;
                    posFrac = posAt(x);
                    showStatus(seekText(dur));
                } else if (pressed.equals("vol")) {
                    dragVol = true;
                    volFrac = volAt(x);
                    setSystemVolume(volFrac);
                    showStatus(Tr.s("Volumen: ", "Volume: ") + pct(volFrac));
                } else if (pressed.equals("bal")) {
                    long now = SystemClock.uptimeMillis();
                    if (now - lastBalTap < android.view.ViewConfiguration.getDoubleTapTimeout()) {
                        // Doble toque: al centro
                        lastBalTap = 0;
                        setBalance(0);
                        showStatus(balanceText(0));
                        if (host != null) host.onBalanceChanged();
                    } else {
                        lastBalTap = now;
                        dragBal = true;
                        setBalance(balAt(x));
                        showStatus(balanceText(EqProcessor.balance));
                    }
                } else if (pressed.equals("eq")) {
                    longFired = false;
                    postDelayed(longEq, android.view.ViewConfiguration.getLongPressTimeout());
                } else if (pressed.equals("vis")) {
                    longFired = false;
                    postDelayed(longVis, android.view.ViewConfiguration.getLongPressTimeout());
                }
                getParent().requestDisallowInterceptTouchEvent(true);
                invalidate();
                return true;
            case MotionEvent.ACTION_MOVE:
                if (dragPos) {
                    posFrac = posAt(x);
                    if (player != null) showStatus(seekText(player.getDuration()));
                }
                if (dragVol) {
                    volFrac = volAt(x);
                    setSystemVolume(volFrac);
                    showStatus(Tr.s("Volumen: ", "Volume: ") + pct(volFrac));
                }
                if (dragBal) {
                    setBalance(balAt(x));
                    showStatus(balanceText(EqProcessor.balance));
                }
                invalidate();
                return true;
            case MotionEvent.ACTION_UP:
                if (dragPos && player != null) player.seekTo((long) (posFrac * player.getDuration()));
                else if (dragBal) { if (host != null) host.onBalanceChanged(); }
                else if (pressed != null && !dragVol && !longFired && pressed.equals(hit(x, y))) action(pressed);
                // fallthrough
            case MotionEvent.ACTION_CANCEL:
                removeCallbacks(longEq);
                removeCallbacks(longVis);
                pressed = null;
                dragPos = dragVol = dragBal = false;
                invalidate();
                return true;
        }
        return true;
    }

    private static float clamp(float v) {
        return v < 0 ? 0 : v > 1 ? 1 : v;
    }

    private float posAt(float x) {
        return clamp((x - 16 - 14.5f) / (248 - 29));
    }

    /** -1..1; cerca del centro se pega al centro. */
    private float balAt(float x) {
        float b = clamp((x - 177 - 7) / 24f) * 2 - 1;
        return Math.abs(b) < 0.12f ? 0 : b;
    }

    private void setBalance(float b) {
        EqProcessor.balance = b;
        EqProcessor.changed();
    }

    private float volAt(float x) {
        return clamp((x - 107 - 7) / 54f);
    }

    /** Acción de un botón ("play", "next", ...), también para los botones mini de la lista. */
    public void action(String id) {
        Player p = player;
        switch (id) {
            case "eject":
            case "options":
                if (host != null) host.onMenu();
                return;
            case "minimize":
                if (host != null) host.onMinimize();
                return;
            case "close":
                if (host != null) host.onClose();
                return;
            case "eq":
                if (host != null) host.onEqualizer();
                return;
            case "pl":
                if (host != null) host.onTogglePlaylist();
                return;
            case "time":
                remaining = !remaining;
                return;
            case "vis":
                setVisMode((visMode + 1) % 3);
                if (host != null) host.onVisModeChanged(visMode);
                return;
        }
        if (p == null) return;
        int mode = mode();
        switch (id) {
            case "play":
                if (p.getMediaItemCount() == 0) {
                    if (host != null) host.onTogglePlaylist();
                    return;
                }
                if (mode == PLAY) {
                    p.seekTo(0);
                } else {
                    if (p.getPlaybackState() == Player.STATE_IDLE) p.prepare();
                    if (p.getPlaybackState() == Player.STATE_ENDED) p.seekToDefaultPosition();
                    p.play();
                }
                break;
            case "pause":
                if (mode == PLAY) p.pause();
                else if (mode == PAUSE) p.play();
                break;
            case "stop":
                p.stop();
                p.seekTo(p.getCurrentMediaItemIndex(), 0);
                break;
            case "prev":
                if (p.hasPreviousMediaItem()) p.seekToPreviousMediaItem();
                else p.seekTo(0);
                break;
            case "next":
                if (p.hasNextMediaItem()) p.seekToNextMediaItem();
                break;
            case "shuffle":
                p.setShuffleModeEnabled(!p.getShuffleModeEnabled());
                break;
            case "repeat":
                p.setRepeatMode(p.getRepeatMode() == Player.REPEAT_MODE_OFF
                        ? Player.REPEAT_MODE_ALL : Player.REPEAT_MODE_OFF);
                break;
        }
        invalidate();
    }
}
