package com.skinplay;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.media.MediaMetadataRetriever;
import android.net.Uri;
import android.os.Build;
import android.os.SystemClock;
import android.util.Size;
import android.view.MotionEvent;
import android.view.View;

import androidx.media3.common.MediaItem;
import androidx.media3.common.Player;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Ventana del tamaño del ecualizador con el marco de la lista (pledit.bmp): carátula a la izquierda y la
 * letra a la derecha; si la letra está sincronizada, resalta la línea que suena y se desplaza sola.
 */
public class LyricsView extends View {

    public interface Host {
        void onLyricsClose();
    }

    static final int W = 275, H = 116;
    private static final int TOP = 20, BOTTOM = 14, LEFT = 12, RIGHT = 20;
    // Contenido
    private static final float ART_X = 14, ART_Y = 22, ART = 78;
    private static final float LX = 98, LY = 22, LH = 78;
    private float LW = 154; // más ancho con el marco gen.bmp (su borde derecho es más delgado)
    private static final float TEXT = 6.4f, ROW = 8.6f, GAP = 2.2f;

    private final SkinView main;
    private Skin skin = Skin.builtIn();
    private Host host;
    private Player player;

    private final Paint px = new Paint();
    private final Paint art = new Paint(Paint.FILTER_BITMAP_FLAG | Paint.ANTI_ALIAS_FLAG);
    private final Paint fp = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint tp = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG);
    private final Rect src = new Rect();
    private final RectF dst = new RectF();

    private float scale = 1, offX;
    private String pressed;

    // Canción actual
    private final ExecutorService loader = Executors.newSingleThreadExecutor();
    private String loadedId;
    private int gen;
    private boolean loading;
    private Bitmap cover;
    private Lyrics lyrics;
    private String title = "", artist = "", album = "";

    // Filas ya cortadas al ancho (una línea de la letra puede ocupar varias)
    private final List<String> rows = new ArrayList<>();
    private final List<Integer> rowLine = new ArrayList<>(); // fila → índice de línea
    private float[] lineTop = new float[0], lineHeight = new float[0];
    private float contentH;

    // Desplazamiento
    private float scrollY;
    private long lastFrame;
    private long userUntil; // hasta cuándo manda el dedo (ms de uptime)
    private float downY, downScroll;
    private boolean moved;

    public LyricsView(Context c, SkinView main) {
        super(c);
        this.main = main;
        px.setFilterBitmap(false);
        px.setAntiAlias(false);
    }

    public void setHost(Host h) { host = h; }

    public void setSkin(Skin s) {
        skin = s;
        setupGen();
        layoutRows();
        invalidate();
    }

    // ------------------------------------------------------------------ gen.bmp / genex.bmp

    // Marco "genérico" de Winamp 5 (ventanas como Album Art). Piezas de 25×20 arriba (y=0 activa),
    // lados de 11/8 px, abajo 14 px; alfabeto en y=88 (activa), 7 px de alto, letras separadas por el color
    // de fondo de la columna 0.
    private static final int GEN_LEFT = 11, GEN_RIGHT = 8, GEN_BOTTOM = 14, GEN_LETTERS_Y = 88;
    private boolean useGen;
    private final int[] genX = new int[26], genW = new int[26];
    private int cBg, cNormal, cCurrent, cArtBg;

    private void setupGen() {
        cBg = skin.normalBg;
        cNormal = skin.normal;
        cCurrent = skin.current;
        cArtBg = skin.selectedBg;
        useGen = false;
        LW = 154;
        Bitmap g = skin.get("gen");
        if (g == null || g.getWidth() < 180 || g.getHeight() < GEN_LETTERS_Y + 7) return;
        // ¿Trae el marco? (algunos skins solo traen el alfabeto y el resto en un solo color)
        java.util.HashSet<Integer> colors = new java.util.HashSet<>();
        for (int y = 0; y < 20; y += 2) for (int x = 0; x < 155; x += 3) colors.add(g.getPixel(x, y));
        for (int y = 42; y < 71; y += 2) for (int x = 0; x < 178; x += 3) colors.add(g.getPixel(x, y));
        if (colors.size() < 6) return;
        // Alfabeto
        int bg = g.getPixel(0, GEN_LETTERS_Y), x = 1;
        for (int i = 0; i < 26; i++) {
            int e = x;
            while (e < g.getWidth() && g.getPixel(e, GEN_LETTERS_Y) != bg) e++;
            if (e == x) return; // no hay letras donde deberían
            genX[i] = x;
            genW[i] = e - x;
            x = e + 1;
            trimGlyph(g, i);
        }
        useGen = true;
        LW = W - GEN_RIGHT - 3 - LX;
        Bitmap ex = skin.get("genex");
        if (ex != null && ex.getWidth() >= 86) {
            cBg = 0xFF000000 | ex.getPixel(48, 0);      // fondo de los elementos
            cNormal = 0xFF000000 | ex.getPixel(50, 0);  // texto de los elementos
            cArtBg = 0xFF000000 | ex.getPixel(52, 0);   // fondo de la ventana
            int hi = 0xFF000000 | ex.getPixel(84, 0);   // texto resaltado
            cCurrent = hi != cBg && hi != cNormal ? hi : 0xFF000000 | ex.getPixel(56, 0);
        }
    }

    private boolean gblit(Canvas c, int sx, int sy, int w, int h, float dx, float dy) {
        Bitmap b = skin.get("gen");
        if (b == null || sx + w > b.getWidth() || sy + h > b.getHeight()) return false;
        src.set(sx, sy, sx + w, sy + h);
        dst.set(dx, dy, dx + w, dy + h);
        c.drawBitmap(b, src, dst, px);
        return true;
    }

    private void gtileH(Canvas c, int sx, int sy, int w, int h, float x0, float x1, float y) {
        c.save();
        c.clipRect(x0, y, x1, y + h);
        for (float x = x0; x < x1; x += w) gblit(c, sx, sy, w, h, x, y);
        c.restore();
    }

    private void gtileV(Canvas c, int sx, int sy, int w, int h, float x, float y0, float y1) {
        c.save();
        c.clipRect(x, y0, x + w, y1);
        for (float y = y0; y < y1; y += h) gblit(c, sx, sy, w, h, x, y);
        c.restore();
    }

    /**
     * Quita las columnas vacías a los lados de una letra del alfabeto de gen.bmp: el skin las trae con
     * márgenes y el título quedaba más espaciado que los de la lista y el ecualizador.
     */
    private void trimGlyph(Bitmap g, int i) {
        int x0 = genX[i], w = genW[i];
        // el color de fondo de la celda es el que más se repite
        java.util.HashMap<Integer, Integer> n = new java.util.HashMap<>();
        int fill = 0, best = -1;
        for (int x = x0; x < x0 + w; x++)
            for (int y = GEN_LETTERS_Y; y < GEN_LETTERS_Y + 7; y++) {
                int c = g.getPixel(x, y), k = n.merge(c, 1, Integer::sum);
                if (k > best) { best = k; fill = c; }
            }
        int l = x0, r = x0 + w - 1;
        while (l < r && blankColumn(g, l, fill)) l++;
        while (r > l && blankColumn(g, r, fill)) r--;
        genX[i] = l;
        genW[i] = r - l + 1;
    }

    private static boolean blankColumn(Bitmap g, int x, int fill) {
        for (int y = GEN_LETTERS_Y; y < GEN_LETTERS_Y + 7; y++) if (g.getPixel(x, y) != fill) return false;
        return true;
    }

    private int genTextWidth(String t) {
        int w = 0;
        for (int i = 0; i < t.length(); i++) {
            int k = letter(t.charAt(i));
            w += (k < 0 ? 3 : genW[k]) + 1;
        }
        return Math.max(0, w - 1);
    }

    private static int letter(char ch) {
        String n = java.text.Normalizer.normalize(String.valueOf(Character.toUpperCase(ch)), java.text.Normalizer.Form.NFD);
        char c = n.isEmpty() ? ' ' : n.charAt(0);
        return c >= 'A' && c <= 'Z' ? c - 'A' : -1;
    }

    private void drawGenFrame(Canvas c) {
        String t = Tr.s("CARATULA Y LETRA", "COVER AND LYRICS");
        int tw = genTextWidth(t);
        int centerW = tw + 6;                                  // relleno bajo el título: 3 px a cada lado, como la lista
        float cx = Math.round((W - centerW) / 2f);
        // Arriba: esquina | relleno | fin izq. | centro (título) | fin der. | relleno | esquina
        gtileH(c, 104, 0, 25, 20, 25, cx - 25, 0);
        gtileH(c, 104, 0, 25, 20, cx + centerW + 25, W - 25, 0);
        gtileH(c, 52, 0, 25, 20, cx, cx + centerW, 0);
        gblit(c, 26, 0, 25, 20, cx - 25, 0);
        gblit(c, 78, 0, 25, 20, cx + centerW, 0);
        gblit(c, 0, 0, 25, 20, 0, 0);
        gblit(c, 130, 0, 25, 20, W - 25, 0);
        if ("close".equals(pressed)) gblit(c, 148, 42, 9, 9, W - 11, 3);
        // Título con el alfabeto del skin
        Bitmap g = skin.get("gen");
        float x = cx + (centerW - tw) / 2f;
        for (int i = 0; i < t.length(); i++) {
            int k = letter(t.charAt(i));
            if (k < 0) { x += 4; continue; }
            src.set(genX[k], GEN_LETTERS_Y, genX[k] + genW[k], GEN_LETTERS_Y + 7);
            dst.set(x, 4, x + genW[k], 11);
            c.drawBitmap(g, src, dst, px);
            x += genW[k] + 1;
        }
        // Lados: relleno y la pieza de abajo
        float sideEnd = H - GEN_BOTTOM - 24;
        gtileV(c, 127, 42, GEN_LEFT, 29, 0, 20, sideEnd);
        gtileV(c, 139, 42, GEN_RIGHT, 29, W - GEN_RIGHT, 20, sideEnd);
        gblit(c, 158, 42, GEN_LEFT, 24, 0, sideEnd);
        gblit(c, 170, 42, GEN_RIGHT, 24, W - GEN_RIGHT, sideEnd);
        // Abajo: esquina izquierda (125), relleno, esquina derecha (125)
        gtileH(c, 127, 72, 25, GEN_BOTTOM, 125, W - 125, H - GEN_BOTTOM);
        gblit(c, 0, 42, 125, GEN_BOTTOM, 0, H - GEN_BOTTOM);
        gblit(c, 0, 57, 125, GEN_BOTTOM, W - 125, H - GEN_BOTTOM);
    }

    public void setPlayer(Player p) {
        player = p;
        invalidate();
    }

    @Override
    protected void onMeasure(int wSpec, int hSpec) {
        int w = MeasureSpec.getSize(wSpec);
        float s = main.pixelScale();
        if (s <= 0 || main.getWidth() == 0) s = w / (float) W;
        setMeasuredDimension(w, Math.round(H * s));
    }

    // ------------------------------------------------------------------ ciclo

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            checkTrack();
            invalidate();
            boolean playing = player != null && player.isPlaying();
            postDelayed(this, playing || animating() ? 33 : 250);
        }
    };

    private boolean animating() {
        return Math.abs(targetScroll() - scrollY) > 0.3f;
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        restartTick();
    }

    @Override
    protected void onDetachedFromWindow() {
        removeCallbacks(tick);
        super.onDetachedFromWindow();
    }

    @Override
    protected void onVisibilityChanged(View changed, int visibility) {
        super.onVisibilityChanged(changed, visibility);
        restartTick();
    }

    private void restartTick() {
        removeCallbacks(tick);
        if (isAttachedToWindow() && isShown()) post(tick);
    }

    private void checkTrack() {
        MediaItem mi = player == null ? null : player.getCurrentMediaItem();
        String id = mi == null ? null : mi.mediaId;
        if (id == null ? loadedId == null : id.equals(loadedId)) return;
        Track t = Library.get(id);
        if (id != null && t == null && !Library.isLoaded()) return; // la biblioteca aún carga
        loadedId = id;
        final int g = ++gen;
        cover = null;
        lyrics = null;
        scrollY = 0;
        userUntil = 0;
        if (t != null) {
            title = t.title;
            artist = t.artist;
            album = t.album;
        } else if (mi != null) {
            title = mi.mediaMetadata.title == null ? "" : mi.mediaMetadata.title.toString();
            artist = mi.mediaMetadata.artist == null ? "" : mi.mediaMetadata.artist.toString();
            album = "";
        } else {
            title = artist = album = "";
        }
        layoutRows();
        if (t == null) {
            loading = false;
            return;
        }
        loading = true;
        final Context ctx = getContext().getApplicationContext();
        loader.execute(() -> {
            Lyrics l = Lyrics.load(t.path);
            post(() -> {
                if (g != gen) return;
                lyrics = l;
                loading = false;
                layoutRows();
                scrollY = targetScroll();
                invalidate();
            });
            Bitmap b = loadCover(ctx, t);
            post(() -> {
                if (g != gen) return;
                cover = b;
                invalidate();
            });
        });
    }

    // ------------------------------------------------------------------ carátula

    private static Bitmap loadCover(Context ctx, Track t) {
        try {
            MediaMetadataRetriever r = new MediaMetadataRetriever();
            try {
                r.setDataSource(t.path);
                byte[] pic = r.getEmbeddedPicture();
                if (pic != null) {
                    Bitmap b = decode(pic, null);
                    if (b != null) return b;
                }
            } finally {
                r.release();
            }
        } catch (Exception ignored) {
        }
        File dir = t.path == null ? null : new File(t.path).getParentFile();
        String[] names = dir == null ? null : dir.list();
        if (names != null) {
            String[] wanted = {"cover", "folder", "front", "album", "albumart"};
            for (String w : wanted) for (String n : names) {
                String l = n.toLowerCase(Locale.ROOT);
                if ((l.equals(w + ".jpg") || l.equals(w + ".jpeg") || l.equals(w + ".png"))) {
                    Bitmap b = decode(null, new File(dir, n).getPath());
                    if (b != null) return b;
                }
            }
        }
        if (Build.VERSION.SDK_INT >= 29) {
            try {
                return ctx.getContentResolver().loadThumbnail(Uri.parse(t.uri), new Size(512, 512), null);
            } catch (Exception ignored) {
            }
        }
        return null;
    }

    private static Bitmap decode(byte[] data, String file) {
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        if (data != null) BitmapFactory.decodeByteArray(data, 0, data.length, o);
        else BitmapFactory.decodeFile(file, o);
        int s = 1;
        while (Math.max(o.outWidth, o.outHeight) / (s * 2) >= 400) s *= 2;
        o = new BitmapFactory.Options();
        o.inSampleSize = s;
        return data != null ? BitmapFactory.decodeByteArray(data, 0, data.length, o) : BitmapFactory.decodeFile(file, o);
    }

    // ------------------------------------------------------------------ texto

    private void layoutRows() {
        rows.clear();
        rowLine.clear();
        List<String> lines = new ArrayList<>();
        if (lyrics != null) {
            for (Lyrics.Line l : lyrics.lines) lines.add(l.text.isEmpty() && lyrics.synced ? "♪" : l.text);
        }
        lineTop = new float[lines.size()];
        lineHeight = new float[lines.size()];
        float y = 0;
        for (int i = 0; i < lines.size(); i++) {
            boolean bold = lyrics.synced;
            tp.setTextSize(TEXT);
            tp.setTypeface(bold ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT); // se mide en negrita: no cambia al resaltarse
            List<String> wrapped = wrap(lines.get(i), LW - 4);
            lineTop[i] = y;
            for (String w : wrapped) {
                rows.add(w);
                rowLine.add(i);
            }
            lineHeight[i] = wrapped.size() * ROW;
            y += lineHeight[i] + (lyrics.synced ? GAP : 0);
        }
        contentH = y;
    }

    private List<String> wrap(String s, float width) {
        List<String> out = new ArrayList<>();
        if (s.isEmpty()) {
            out.add("");
            return out;
        }
        String[] words = s.split(" ");
        StringBuilder line = new StringBuilder();
        for (String w : words) {
            String tryLine = line.length() == 0 ? w : line + " " + w;
            if (tp.measureText(tryLine) <= width || line.length() == 0) {
                line.setLength(0);
                line.append(tryLine);
                // palabra sola más ancha que la columna: se corta
                while (tp.measureText(line.toString()) > width && line.length() > 1) {
                    int n = tp.breakText(line.toString(), true, width, null);
                    out.add(line.substring(0, Math.max(1, n)));
                    line.delete(0, Math.max(1, n));
                }
            } else {
                out.add(line.toString());
                line.setLength(0);
                line.append(w);
            }
        }
        if (line.length() > 0) out.add(line.toString());
        return out;
    }

    private int currentLine() {
        if (lyrics == null || !lyrics.synced || player == null) return -1;
        return lyrics.indexAt(player.getCurrentPosition() + 150);
    }

    private float targetScroll() {
        if (lyrics == null || lineTop.length == 0) return 0;
        if (SystemClock.uptimeMillis() < userUntil) return scrollY;
        if (!lyrics.synced) return clampScroll(scrollY);
        int i = Math.max(0, currentLine());
        return lineTop[i] + lineHeight[i] / 2f - LH / 2f;
    }

    private float clampScroll(float y) {
        float max = Math.max(0, contentH - LH + 4);
        return Math.max(-2, Math.min(max, y));
    }

    // ------------------------------------------------------------------ dibujo

    private boolean blit(Canvas c, int sx, int sy, int w, int h, float dx, float dy) {
        Bitmap b = skin.get("pledit");
        if (b == null || sx + w > b.getWidth() || sy + h > b.getHeight()) return false;
        src.set(sx, sy, sx + w, sy + h);
        dst.set(dx, dy, dx + w, dy + h);
        c.drawBitmap(b, src, dst, px);
        return true;
    }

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
        scale = Math.min(getWidth() / (float) W, getHeight() / (float) H);
        offX = (getWidth() - W * scale) / 2f;
        long now = SystemClock.uptimeMillis();
        float dt = lastFrame == 0 ? 0 : Math.min(0.1f, (now - lastFrame) / 1000f);
        lastFrame = now;
        float target = targetScroll();
        scrollY += (target - scrollY) * Math.min(1, dt * 7);

        c.save();
        c.translate(offX, 0);
        c.scale(scale, scale);
        if (useGen) drawGenFrame(c);
        else if (skin.has("pledit", 0, 0, 276, 110)) drawFrame(c);
        else drawOwnFrame(c);
        drawContent(c);
        c.restore();
    }

    private void drawFrame(Canvas c) {
        // Arriba: esquinas y relleno (sin el rótulo "PLAYLIST"; el título va con la letra del skin)
        tileH(c, 127, 0, 25, TOP, 25, W - 25, 0);
        blit(c, 0, 0, 25, TOP, 0, 0);
        blit(c, 153, 0, 25, TOP, W - 25, 0);
        if ("close".equals(pressed)) blit(c, 52, 42, 9, 9, W - 11, 3);
        drawTitle(c, Tr.s("CARÁTULA Y LETRA", "COVER & LYRICS"));
        // Lados
        tileV(c, 0, 42, LEFT, 29, 0, TOP, H - BOTTOM);
        tileV(c, 31, 42, RIGHT, 29, W - RIGHT, TOP, H - BOTTOM);
        // Abajo: solo el borde de las piezas de abajo de la lista (sin sus botones)
        tileH(c, 179, 38 - BOTTOM, 25, BOTTOM, 12, W - 20, H - BOTTOM);
        blit(c, 0, 72 + 38 - BOTTOM, 12, BOTTOM, 0, H - BOTTOM);
        blit(c, 256, 72 + 38 - BOTTOM, 20, BOTTOM, W - 20, H - BOTTOM);
    }

    /**
     * Título como el de la lista: el rótulo de pledit.bmp (26,0,100,20) tiene las rayas que terminan a cada
     * lado y un fondo liso al medio; se toman esos extremos, se estira el fondo y encima va el texto.
     */
    private void drawTitle(Canvas c, String t) {
        Bitmap b = skin.get("pledit");
        int plainL = -1, plainR = -1;
        for (int x = 26; x < 76 && plainL < 0; x++) if (b.getPixel(x, 6) == b.getPixel(x, 2)) plainL = x;
        for (int x = 125; x > 76 && plainR < 0; x--) if (b.getPixel(x, 6) == b.getPixel(x, 2)) plainR = x;
        if (plainL < 0 || plainR < 0) plainL = plainR = 76;
        int text = 0xFFFFFFFF, best = -1;
        for (int x = plainL; x <= plainR; x++) for (int y = 4; y < 12; y++) {
            int p = b.getPixel(x, y), l = (p >> 16 & 0xFF) + (p >> 8 & 0xFF) + (p & 0xFF);
            if (l > best) { best = l; text = p; }
        }
        tp.setTypeface(Typeface.DEFAULT_BOLD);
        tp.setTextSize(7.4f);
        tp.setLetterSpacing(0.08f);
        float tw = tp.measureText(t);
        int capL = plainL - 26, capR = 125 - plainR;
        float mid = Math.round(tw + 6);
        float x0 = Math.round((W - mid) / 2f) - capL;
        blit(c, 26, 0, capL, TOP, x0, 0);
        src.set(plainL, 0, plainL + 1, TOP);
        dst.set(x0 + capL, 0, x0 + capL + mid, TOP);
        c.drawBitmap(b, src, dst, px);
        blit(c, plainR + 1, 0, capR, TOP, x0 + capL + mid, 0);
        tp.setColor(text);
        c.drawText(t, x0 + capL + 3, 9.6f, tp);
        tp.setLetterSpacing(0);
    }

    private void drawOwnFrame(Canvas c) {
        fp.setStyle(Paint.Style.FILL);
        fp.setShader(new LinearGradient(0, 0, 0, H, 0xFF2A3147, 0xFF151A28, Shader.TileMode.CLAMP));
        c.drawRect(0, 0, W, H, fp);
        fp.setShader(new LinearGradient(0, 0, 0, 14, 0xFF3D4A73, 0xFF1C2236, Shader.TileMode.CLAMP));
        c.drawRect(0, 0, W, 14, fp);
        fp.setShader(null);
        tp.setTypeface(Typeface.DEFAULT_BOLD);
        tp.setTextSize(7f);
        tp.setColor(0xFFE6ECF8);
        String t = Tr.s("C A R Á T U L A   Y   L E T R A", "C O V E R   &   L Y R I C S");
        c.drawText(t, (W - tp.measureText(t)) / 2f, 9.6f, tp);
        fp.setColor("close".equals(pressed) ? 0xFF1B2030 : 0xFF343B52);
        c.drawRoundRect(W - 11, 3, W - 2, 12, 1.5f, 1.5f, fp);
        tp.setTypeface(Typeface.DEFAULT);
        tp.setColor(0xFFB8C2D8);
        c.drawText("×", W - 6.5f - tp.measureText("×") / 2f, 10.3f, tp);
    }

    private void drawContent(Canvas c) {
        fp.setShader(null);
        fp.setStyle(Paint.Style.FILL);
        fp.setColor(cBg);
        if (useGen) {
            // Con gen.bmp: fondo de ventana alrededor y la letra sobre el fondo de los elementos
            fp.setColor(cArtBg);
            c.drawRect(GEN_LEFT, 20, W - GEN_RIGHT, H - GEN_BOTTOM, fp);
            fp.setColor(cBg);
            c.drawRect(LX - 2, LY - 1, LX + LW + 1, LY + LH + 1, fp);
        } else {
            c.drawRect(LEFT, TOP, W - RIGHT, H - BOTTOM, fp);
        }

        // Carátula
        if (cover != null) {
            float bw = cover.getWidth(), bh = cover.getHeight(), k = Math.min(ART / bw, ART / bh);
            float w = bw * k, h = bh * k;
            dst.set(ART_X + (ART - w) / 2f, ART_Y + (ART - h) / 2f, ART_X + (ART + w) / 2f, ART_Y + (ART + h) / 2f);
            c.drawBitmap(cover, null, dst, art);
        } else {
            fp.setColor(cArtBg);
            c.drawRect(ART_X, ART_Y, ART_X + ART, ART_Y + ART, fp);
            tp.setTypeface(Typeface.DEFAULT);
            tp.setTextSize(30);
            tp.setColor(cNormal & 0x60FFFFFF);
            c.drawText("♪", ART_X + ART / 2f - tp.measureText("♪") / 2f, ART_Y + ART / 2f + 11, tp);
        }
        fp.setColor(0x40000000 | (cNormal & 0xFFFFFF));
        fp.setStyle(Paint.Style.STROKE);
        fp.setStrokeWidth(0.5f);
        c.drawRect(ART_X, ART_Y, ART_X + ART, ART_Y + ART, fp);
        fp.setStyle(Paint.Style.FILL);

        // Letra
        c.save();
        c.clipRect(LX, LY, LX + LW, LY + LH);
        if (lyrics == null) drawInfo(c);
        else drawLyrics(c);
        // Desvanecido arriba y abajo
        int bg = cBg & 0xFFFFFF;
        fp.setShader(new LinearGradient(0, LY, 0, LY + 8, 0xFF000000 | bg, bg, Shader.TileMode.CLAMP));
        c.drawRect(LX, LY, LX + LW, LY + 8, fp);
        fp.setShader(new LinearGradient(0, LY + LH - 8, 0, LY + LH, bg, 0xFF000000 | bg, Shader.TileMode.CLAMP));
        c.drawRect(LX, LY + LH - 8, LX + LW, LY + LH, fp);
        fp.setShader(null);
        c.restore();
    }

    private void drawLyrics(Canvas c) {
        int cur = currentLine();
        tp.setTextSize(TEXT);
        float y0 = LY - scrollY;
        int prevLine = -1;
        float y = 0;
        for (int r = 0; r < rows.size(); r++) {
            int li = rowLine.get(r);
            if (li != prevLine) {
                y = lineTop[li];
                prevLine = li;
            } else {
                y += ROW;
            }
            float top = y0 + y;
            if (top > LY + LH || top + ROW < LY) continue;
            int color;
            if (!lyrics.synced) {
                tp.setTypeface(Typeface.DEFAULT);
                color = cNormal;
            } else if (li == cur) {
                tp.setTypeface(Typeface.DEFAULT_BOLD);
                color = cCurrent;
            } else {
                tp.setTypeface(Typeface.DEFAULT_BOLD);
                int dist = cur < 0 ? li + 1 : Math.abs(li - cur);
                int alpha = Math.max(90, 230 - dist * 45);
                color = (alpha << 24) | (cNormal & 0xFFFFFF);
            }
            tp.setColor(color);
            String s = rows.get(r);
            c.drawText(s, LX + 2, top + ROW - 2.2f, tp);
        }
    }

    private void drawInfo(Canvas c) {
        float y = LY + 12;
        tp.setTextSize(7.2f);
        tp.setTypeface(Typeface.DEFAULT_BOLD);
        tp.setColor(cCurrent);
        for (String s : limit(wrap(title, LW - 4), 3)) {
            c.drawText(s, LX + 2, y, tp);
            y += 9;
        }
        tp.setTextSize(TEXT);
        tp.setTypeface(Typeface.DEFAULT);
        tp.setColor(cNormal);
        if (!artist.isEmpty()) {
            c.drawText(ellipsize(artist), LX + 2, y + 1, tp);
            y += 8.5f;
        }
        if (!album.isEmpty()) {
            tp.setColor((0xB0 << 24) | (cNormal & 0xFFFFFF));
            c.drawText(ellipsize(album), LX + 2, y + 1, tp);
            y += 8.5f;
        }
        if (loadedId == null) return;
        tp.setColor((0x90 << 24) | (cNormal & 0xFFFFFF));
        c.drawText(loading ? Tr.s("Buscando letra…", "Looking for lyrics…") : Tr.s("Sin letra en el archivo", "No lyrics in this file"), LX + 2, y + 9, tp);
    }

    private static List<String> limit(List<String> l, int n) {
        return l.size() <= n ? l : l.subList(0, n);
    }

    private String ellipsize(String s) {
        if (tp.measureText(s) <= LW - 4) return s;
        int n = tp.breakText(s, true, LW - 4 - tp.measureText("…"), null);
        return s.substring(0, Math.max(0, n)) + "…";
    }

    // ------------------------------------------------------------------ toques

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        float x = (e.getX() - offX) / scale, y = e.getY() / scale;
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                pressed = null;
                if (y < 15 && x >= W - 14) pressed = "close";
                else if (x >= LX - 2 && y >= LY && y < LY + LH && lyrics != null) pressed = "lyrics";
                if (pressed == null) return false;
                downY = y;
                downScroll = scrollY;
                moved = false;
                getParent().requestDisallowInterceptTouchEvent(true);
                invalidate();
                return true;
            case MotionEvent.ACTION_MOVE:
                if ("lyrics".equals(pressed)) {
                    if (Math.abs(y - downY) > 3) moved = true;
                    if (moved) {
                        scrollY = clampScroll(downScroll - (y - downY));
                        userUntil = SystemClock.uptimeMillis() + 60_000;
                        invalidate();
                    }
                }
                return true;
            case MotionEvent.ACTION_UP:
                if ("close".equals(pressed) && y < 15 && x >= W - 14) {
                    if (host != null) host.onLyricsClose();
                } else if ("lyrics".equals(pressed)) {
                    if (moved) {
                        userUntil = SystemClock.uptimeMillis() + (lyrics.synced ? 3000 : Long.MAX_VALUE / 2);
                    } else if (lyrics.synced && player != null) {
                        // Tocar una línea salta a ese momento
                        float cy = y - LY + scrollY;
                        for (int i = lineTop.length - 1; i >= 0; i--) {
                            if (cy >= lineTop[i]) {
                                if (cy <= lineTop[i] + lineHeight[i] + GAP) {
                                    player.seekTo(lyrics.lines.get(i).timeMs);
                                    userUntil = 0;
                                }
                                break;
                            }
                        }
                    }
                }
                // fallthrough
            case MotionEvent.ACTION_CANCEL:
                pressed = null;
                invalidate();
                restartTick();
                return true;
        }
        return true;
    }
}
