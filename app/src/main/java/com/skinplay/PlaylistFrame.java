package com.skinplay;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;
import android.view.MotionEvent;
import android.widget.FrameLayout;
import android.widget.ListView;

import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.Player;

/**
 * Ventana de lista con el marco del skin (pledit.bmp): barra de título, bordes, barra de
 * desplazamiento propia, botones ADD/REM/SEL/MISC/LIST OPTS y mini controles con su tiempo.
 * Sin pledit.bmp no dibuja nada y la lista ocupa todo el espacio.
 */
public class PlaylistFrame extends FrameLayout {

    public interface Host {
        /** add, rem, sel, misc, list, o un botón de transporte (prev, play, pause, stop, next, eject). */
        void onPlaylistButton(String id);
        /** Se soltó la barra de desplazamiento del skin. */
        void onListDragged();
    }

    // Medidas del marco en px del skin
    private static final int TOP = 20, BOTTOM = 38, LEFT = 12, RIGHT = 20;
    private static final int HANDLE_W = 8, HANDLE_H = 18;

    // Botones de la esquina inferior izquierda (origen: esquina) y de la derecha (origen: su esquina)
    private static final String[] LEFT_IDS = {"add", "rem", "sel", "misc"};
    private static final int[][] LEFT_HIT = {{11, 6, 26, 22}, {40, 6, 26, 22}, {69, 6, 26, 22}, {98, 6, 26, 22}};
    private static final String[] RIGHT_IDS = {"list", "prev", "play", "pause", "stop", "next", "eject"};
    private static final int[][] RIGHT_HIT = {{102, 6, 26, 22}, {4, 20, 10, 14}, {14, 20, 10, 14}, {24, 20, 9, 14},
            {33, 20, 9, 14}, {42, 20, 9, 14}, {51, 20, 10, 14}};

    private final SkinView main;
    private Skin skin = Skin.builtIn();
    private Player player;
    private Host host;
    private ListView list;

    private final Paint px = new Paint();
    private final Rect src = new Rect();
    private final RectF dst = new RectF();

    private boolean framed;
    private float scale = 1;
    private float units; // ancho en px del skin
    private boolean dragging;
    private String pressed;
    private boolean ticking;

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            invalidate();
            if (ticking) postDelayed(this, 500);
        }
    };

    public PlaylistFrame(Context c, SkinView main) {
        super(c);
        this.main = main;
        px.setFilterBitmap(false);
        px.setAntiAlias(false);
        setWillNotDraw(false);
    }

    public void setHost(Host h) { host = h; }

    public void setList(ListView l) {
        list = l;
        applyListScrollbars();
    }

    /** Con marco, la barra del skin reemplaza a las de Android. */
    private void applyListScrollbars() {
        if (list == null) return;
        list.setVerticalScrollBarEnabled(!framed);
        list.setFastScrollEnabled(!framed);
    }

    public void setPlayer(Player p) {
        player = p;
        invalidate();
    }

    public void setSkin(Skin s) {
        skin = s;
        framed = s.has("pledit", 0, 0, 280, 110);
        applyListScrollbars();
        updatePadding();
        invalidate();
    }

    public void start() {
        if (ticking) return;
        ticking = true;
        post(tick);
    }

    public void stop() {
        ticking = false;
        removeCallbacks(tick);
    }

    @Override
    protected void onSizeChanged(int w, int h, int ow, int oh) {
        super.onSizeChanged(w, h, ow, oh);
        post(this::updatePadding);
    }

    private void updatePadding() {
        if (!framed || getWidth() == 0) {
            setPadding(0, 0, 0, 0);
            return;
        }
        scale = main.pixelScale();
        if (scale <= 0) scale = getWidth() / 275f;
        units = getWidth() / scale;
        int l = Math.round(LEFT * scale), t = Math.round(TOP * scale);
        int r = Math.round(RIGHT * scale), b = Math.round(BOTTOM * scale);
        if (getPaddingLeft() != l || getPaddingTop() != t || getPaddingRight() != r || getPaddingBottom() != b)
            setPadding(l, t, r, b);
    }

    // ------------------------------------------------------------------ dibujo

    private void blit(Canvas c, int sx, int sy, int w, int h, float dx, float dy) {
        Bitmap b = skin.get("pledit");
        if (b == null) return;
        src.set(sx, sy, sx + w, sy + h);
        dst.set(dx, dy, dx + w, dy + h);
        c.drawBitmap(b, src, dst, px);
    }

    /** Repite un trozo horizontalmente de x0 a x1 (recortando el último). */
    private void tileH(Canvas c, int sx, int sy, int w, int h, float x0, float x1, float y) {
        c.save();
        c.clipRect(x0, y, x1, y + h);
        for (float x = x0; x < x1; x += w) blit(c, sx, sy, w, h, x, y);
        c.restore();
    }

    private void tileV(Canvas c, int sx, int sy, int w, int h, float x, float y0, float y1) {
        c.save();
        c.clipRect(x, y0, x + w, y1);
        for (float y = y0; y < y1; y += h) blit(c, sx, sy, w, h, x, y);
        c.restore();
    }

    @Override
    protected void onDraw(Canvas c) {
        if (!framed) return;
        float W = units, H = getHeight() / scale;
        c.save();
        c.scale(scale, scale);

        // Arriba: esquina, relleno, título centrado, relleno, esquina
        float titleX = Math.round((W - 100) / 2f);
        tileH(c, 127, 0, 25, TOP, 25, titleX, 0);
        tileH(c, 127, 0, 25, TOP, titleX + 100, W - 25, 0);
        blit(c, 0, 0, 25, TOP, 0, 0);
        blit(c, 26, 0, 100, TOP, titleX, 0);
        blit(c, 153, 0, 25, TOP, W - 25, 0);

        // Lados
        tileV(c, 0, 42, LEFT, 29, 0, TOP, H - BOTTOM);
        tileV(c, 31, 42, RIGHT, 29, W - RIGHT, TOP, H - BOTTOM);

        // Abajo: esquina izquierda (125), relleno, esquina derecha (150)
        tileH(c, 179, 0, 25, BOTTOM, 125, W - 150, H - BOTTOM);
        blit(c, 0, 72, 125, BOTTOM, 0, H - BOTTOM);
        blit(c, 126, 72, 150, BOTTOM, W - 150, H - BOTTOM);

        // Tirador de la barra de desplazamiento
        float frac = scrollFraction();
        float trackTop = TOP, trackBottom = H - BOTTOM - HANDLE_H;
        if (trackBottom > trackTop) {
            blit(c, dragging ? 61 : 52, 53, HANDLE_W, HANDLE_H, W - RIGHT + 5, trackTop + frac * (trackBottom - trackTop));
        }

        // Tiempo total de la lista y tiempo de la canción actual
        float bx = W - 150, by = H - BOTTOM;
        drawText(c, runningTime(), bx + 7, by + 10, 18);
        if (player != null && player.getMediaItemCount() > 0 && player.getPlaybackState() != Player.STATE_IDLE) {
            long s = Math.max(0, player.getCurrentPosition()) / 1000;
            String t = String.valueOf(s / 60);
            if (s / 60 > 99) t = "99";
            String mini = t + ":" + (s % 60 < 10 ? "0" : "") + (s % 60);
            while (mini.length() < 5) mini = " " + mini;
            drawText(c, mini, bx + 66, by + 23, 5);
        }
        c.restore();
    }

    private void drawText(Canvas c, String s, float x, float y, int maxChars) {
        Bitmap t = skin.get("text");
        if (t == null) return;
        if (s.length() > maxChars) s = s.substring(s.length() - maxChars);
        for (int i = 0; i < s.length(); i++) {
            int[] g = SkinView.glyph(s.charAt(i));
            int sx = g == null ? 150 : g[0] * 5, sy = g == null ? 0 : g[1] * 6;
            if (sx + 5 > t.getWidth() || sy + 6 > t.getHeight()) continue;
            src.set(sx, sy, sx + 5, sy + 6);
            dst.set(x + i * 5, y, x + i * 5 + 5, y + 6);
            c.drawBitmap(t, src, dst, px);
        }
    }

    /** "3:45/1:02:13": duración de la canción actual / de toda la lista. */
    private String runningTime() {
        if (player == null || player.getMediaItemCount() == 0) return "";
        long total = 0;
        boolean unknown = false;
        for (int i = 0; i < player.getMediaItemCount(); i++) {
            MediaItem mi = player.getMediaItemAt(i);
            Track t = Library.get(mi.mediaId);
            if (t != null && t.durationMs > 0) total += t.durationMs;
            else unknown = true;
        }
        long cur = player.getDuration();
        String a = cur == C.TIME_UNSET ? "" : clock(cur);
        return a + "/" + clock(total) + (unknown ? "+" : "");
    }

    private static String clock(long ms) {
        long s = ms / 1000, h = s / 3600, m = (s / 60) % 60, sec = s % 60;
        String mm = (h > 0 && m < 10 ? "0" : "") + m;
        return (h > 0 ? h + ":" : "") + mm + ":" + (sec < 10 ? "0" : "") + sec;
    }

    private float scrollFraction() {
        if (list == null || list.getCount() == 0) return 0;
        int visible = list.getLastVisiblePosition() - list.getFirstVisiblePosition() + 1;
        int max = list.getCount() - visible;
        if (max <= 0) return 0;
        return Math.min(1f, list.getFirstVisiblePosition() / (float) max);
    }

    // ------------------------------------------------------------------ toques

    @Override
    public boolean onInterceptTouchEvent(MotionEvent e) {
        if (!framed) return false;
        if (e.getActionMasked() != MotionEvent.ACTION_DOWN) return dragging;
        return zone(e.getX() / scale, e.getY() / scale) != null;
    }

    private String zone(float x, float y) {
        float W = units, H = getHeight() / scale;
        if (x >= W - RIGHT - 4 && y >= TOP && y < H - BOTTOM) return "scroll";
        if (y >= H - BOTTOM) {
            float ry = y - (H - BOTTOM);
            for (int i = 0; i < LEFT_IDS.length; i++) {
                int[] r = LEFT_HIT[i];
                if (x >= r[0] && x < r[0] + r[2] && ry >= r[1] && ry < r[1] + r[3]) return LEFT_IDS[i];
            }
            float rx = x - (W - 150);
            for (int i = 0; i < RIGHT_IDS.length; i++) {
                int[] r = RIGHT_HIT[i];
                if (rx >= r[0] && rx < r[0] + r[2] && ry >= r[1] && ry < r[1] + r[3]) return RIGHT_IDS[i];
            }
            return "bottom";
        }
        if (y < TOP) return "top";
        return null;
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        if (!framed) return false;
        float x = e.getX() / scale, y = e.getY() / scale;
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                pressed = zone(x, y);
                if (pressed == null) return false;
                if (pressed.equals("scroll")) {
                    dragging = true;
                    scrollTo(y);
                    getParent().requestDisallowInterceptTouchEvent(true);
                }
                invalidate();
                return true;
            case MotionEvent.ACTION_MOVE:
                if (dragging) scrollTo(y);
                return true;
            case MotionEvent.ACTION_UP:
                if (!dragging && pressed != null && pressed.equals(zone(x, y)) && host != null
                        && !pressed.equals("top") && !pressed.equals("bottom")) {
                    host.onPlaylistButton(pressed);
                }
                // fallthrough
            case MotionEvent.ACTION_CANCEL:
                if (dragging && host != null) host.onListDragged();
                dragging = false;
                pressed = null;
                invalidate();
                return true;
        }
        return true;
    }

    private void scrollTo(float y) {
        if (list == null || list.getCount() == 0) return;
        float H = getHeight() / scale;
        float top = TOP + HANDLE_H / 2f, bottom = H - BOTTOM - HANDLE_H / 2f;
        float f = bottom > top ? (y - top) / (bottom - top) : 0;
        f = f < 0 ? 0 : f > 1 ? 1 : f;
        int visible = list.getLastVisiblePosition() - list.getFirstVisiblePosition() + 1;
        int max = Math.max(0, list.getCount() - visible);
        list.setSelection(Math.round(f * max));
        invalidate();
    }
}
