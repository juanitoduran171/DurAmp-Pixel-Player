package com.skinplay;

import android.content.ContentUris;
import android.content.Context;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.MediaStore;
import android.text.TextUtils;

import java.io.File;
import java.text.Collator;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Biblioteca de música: lee de MediaStore solo los archivos dentro de la carpeta elegida
 * y los agrupa por artista, género y carpeta. Guarda también el historial de reproducción.
 */
public final class Library {
    public static final int ARTIST = 0, GENRE = 1, FOLDER = 2;

    private static final ExecutorService IO = Executors.newSingleThreadExecutor();
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final int MAX_HISTORY = 200;

    static final Collator COLLATOR = Collator.getInstance(new Locale("es"));
    static { COLLATOR.setStrength(Collator.PRIMARY); }

    private static volatile List<Track> tracks = Collections.emptyList();
    private static volatile Map<String, Track> byUri = Collections.emptyMap();
    private static boolean loaded, loading;
    private static volatile String loadedRoot;

    private Library() {}

    private static final java.util.regex.Pattern MARKS = java.util.regex.Pattern.compile("\\p{M}+");

    /** Minúsculas y sin tildes, para comparar al buscar. */
    public static String norm(String s) {
        if (s == null) return "";
        return MARKS.matcher(java.text.Normalizer.normalize(s.toLowerCase(), java.text.Normalizer.Form.NFD)).replaceAll("");
    }

    static SharedPreferences prefs(Context c) {
        return c.getApplicationContext().getSharedPreferences("skinplay", Context.MODE_PRIVATE);
    }

    public static String root(Context c) { return prefs(c).getString("root", null); }

    public static void setRoot(Context c, String path) { prefs(c).edit().putString("root", path).apply(); }

    public static boolean isLoaded() { return loaded; }

    public static boolean isLoading() { return loading; }

    public static List<Track> all() { return tracks; }

    public static Track get(String uri) { return uri == null ? null : byUri.get(uri); }

    /** Vuelve a leer la biblioteca en segundo plano; {@code done} corre en el hilo principal. */
    private static final List<Runnable> waiters = new ArrayList<>();

    /** Corre {@code r} (en el hilo principal) cuando la biblioteca esté cargada; si nadie la carga, la carga. */
    public static void whenLoaded(Context ctx, Runnable r) {
        if (loaded && !loading) {
            r.run();
            return;
        }
        waiters.add(r);
        if (!loading) reload(ctx, null);
    }

    public static void reload(Context ctx, Runnable done) {
        final Context app = ctx.getApplicationContext();
        final String root = root(app);
        loading = true;
        watch(app);
        IO.execute(() -> {
            List<Track> list;
            try {
                list = root == null ? new ArrayList<>() : scan(app, root);
            } catch (Exception e) {
                // no se pudo leer: queda la que estaba, si es de la misma carpeta
                list = new ArrayList<>(root != null && root.equals(loadedRoot) ? tracks : Collections.<Track>emptyList());
            }
            loadedRoot = root;
            final boolean changed = !sameAsLoaded(list);
            final Map<String, Track> map = index(list);
            final List<Track> fl = Collections.unmodifiableList(list);
            MAIN.post(() -> {
                boolean first = !loaded;
                tracks = fl;
                byUri = map;
                loaded = true;
                loading = false;
                if (done != null) done.run();
                List<Runnable> w = new ArrayList<>(waiters);
                waiters.clear();
                for (Runnable r : w) r.run();
                if (changed && !first) notifyChanged();
            });
        });
    }

    /** Ordena por título y prepara la búsqueda (fuera del hilo principal). */
    private static Map<String, Track> index(List<Track> list) {
        Collections.sort(list, (a, b) -> COLLATOR.compare(a.title, b.title));
        Map<String, Track> map = new HashMap<>();
        for (Track t : list) {
            if (t.nTitleArtist.isEmpty()) t.prepareSearch();
            map.put(t.uri, t);
        }
        return map;
    }

    /** Compara con lo cargado; de paso reutiliza en {@code list} las pistas que siguen iguales. */
    private static boolean sameAsLoaded(List<Track> list) {
        Map<String, Track> old = byUri;
        boolean same = list.size() == old.size();
        for (int i = 0; i < list.size(); i++) {
            Track o = old.get(list.get(i).uri);
            if (list.get(i).same(o) && list.get(i).folder.equals(o.folder)) list.set(i, o);
            else same = false;
        }
        return same;
    }

    // ------------------------------------------------------------------ cambios hechos por fuera

    /** Avisos (hilo principal) cuando aparecen, cambian o desaparecen canciones. */
    public static final List<Runnable> changeListeners = new ArrayList<>();
    private static final long QUIET_MS = 3000, MAX_WAIT_MS = 20_000;
    private static boolean watching;
    private static long firstChange;

    private static void notifyChanged() {
        for (Runnable r : new ArrayList<>(changeListeners)) r.run();
    }

    /** Escucha a Android: al copiar o borrar música espera a que termine y relee una sola vez. */
    private static void watch(Context app) {
        if (watching) return;
        watching = true;
        final Runnable run = () -> {
            firstChange = 0;
            sync(app);
        };
        app.getContentResolver().registerContentObserver(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, true,
                new android.database.ContentObserver(MAIN) {
                    @Override
                    public void onChange(boolean self) {
                        long now = android.os.SystemClock.uptimeMillis();
                        if (firstChange == 0) firstChange = now;
                        MAIN.removeCallbacks(run);
                        MAIN.postDelayed(run, Math.max(0, Math.min(QUIET_MS, firstChange + MAX_WAIT_MS - now)));
                    }
                });
    }

    /** Relee en segundo plano y, solo si algo cambió, reemplaza la biblioteca y avisa. */
    public static void sync(Context ctx) {
        final Context app = ctx.getApplicationContext();
        final String root = root(app);
        if (!loaded || root == null || !canRead(app)) return;
        IO.execute(() -> {
            List<Track> list;
            try {
                list = scan(app, root);
            } catch (Exception e) {
                return; // no se pudo leer: queda la que estaba
            }
            if (sameAsLoaded(list)) return;
            Map<String, Track> map = index(list);
            List<Track> fl = Collections.unmodifiableList(list);
            MAIN.post(() -> {
                if (!root.equals(root(app))) return; // eligió otra carpeta mientras tanto
                tracks = fl;
                byUri = map;
                notifyChanged();
            });
        });
    }

    private static final long CHECK_EVERY_MS = 5 * 60_000;
    private static long lastCheck;

    /**
     * Al abrir la app o conectar el auto: relee y además (cada 5 min como mucho) hace que Android revise
     * la carpeta en el disco, por si una app de sincronización copió o borró sin avisar (1,5 s con 4400 pistas).
     */
    public static void check(Context ctx) {
        final Context app = ctx.getApplicationContext();
        if (root(app) == null || !canRead(app)) return;
        sync(app); // enseguida: cambios ya registrados mientras Android tenía dormida la app
        long now = android.os.SystemClock.elapsedRealtime();
        if (lastCheck != 0 && now - lastCheck < CHECK_EVERY_MS) return;
        lastCheck = now;
        whenLoaded(app, () -> {
            String root = root(app);
            if (root != null && new File(root).isDirectory()) rescan(app, root, () -> sync(app)); // no sin la tarjeta SD
        });
    }

    private static boolean canRead(Context c) {
        return c.checkSelfPermission(Build.VERSION.SDK_INT >= 33 ? android.Manifest.permission.READ_MEDIA_AUDIO
                : android.Manifest.permission.READ_EXTERNAL_STORAGE) == android.content.pm.PackageManager.PERMISSION_GRANTED;
    }

    /**
     * Pide a Android que revise un archivo o carpeta en el disco, por si otra app copió o borró sin avisar.
     * {@code done} corre en el hilo principal al terminar (o a los 30 s si Android no contesta).
     */
    public static void rescan(Context ctx, String path, Runnable done) {
        final Runnable[] once = {done};
        final Runnable end = () -> {
            Runnable r = once[0];
            once[0] = null;
            if (r != null) r.run();
        };
        MAIN.postDelayed(end, 30_000);
        android.media.MediaScannerConnection.scanFile(ctx.getApplicationContext(), new String[]{path}, null,
                (p, uri) -> MAIN.post(end));
    }

    private static List<Track> scan(Context c, String root) {
        Uri base = MediaStore.Audio.Media.EXTERNAL_CONTENT_URI;
        boolean genreColumn = Build.VERSION.SDK_INT >= 30;
        List<String> proj = new ArrayList<>();
        Collections.addAll(proj, MediaStore.Audio.Media._ID, MediaStore.Audio.Media.TITLE,
                MediaStore.Audio.Media.ARTIST, MediaStore.Audio.Media.ALBUM, MediaStore.Audio.Media.ALBUM_ID,
                MediaStore.Audio.Media.DURATION, MediaStore.Audio.Media.DATE_ADDED, MediaStore.Audio.Media.DATA,
                MediaStore.Audio.Media.TRACK);
        if (genreColumn) proj.add(MediaStore.Audio.AudioColumns.GENRE);

        String rootSlash = root.endsWith("/") ? root : root + "/";
        List<Track> out = new ArrayList<>();
        try (Cursor cur = c.getContentResolver().query(base, proj.toArray(new String[0]),
                MediaStore.Audio.Media.DATA + " LIKE ?", new String[]{rootSlash + "%"}, null)) {
            if (cur == null) throw new IllegalStateException("MediaStore no responde");
            while (cur.moveToNext()) {
                long id = cur.getLong(0);
                String path = cur.getString(7);
                if (path == null || !path.startsWith(rootSlash)) continue;
                String file = path.substring(path.lastIndexOf('/') + 1);
                String title = cur.getString(1);
                if (title != null) title = fixMojibake(title.trim());
                if (TextUtils.isEmpty(title)) {
                    int dot = file.lastIndexOf('.');
                    title = dot > 0 ? file.substring(0, dot) : file;
                }
                String artist = clean(cur.getString(2), Tr.s("Artista desconocido", "Unknown artist"));
                String album = clean(cur.getString(3), Tr.s("Álbum desconocido", "Unknown album"));
                String parent = path.substring(0, path.lastIndexOf('/'));
                String folder = parent.length() > root.length() ? parent.substring(rootSlash.length()) : "";
                String genre = genreColumn ? clean(cur.getString(9), null) : null;
                out.add(new Track(id, ContentUris.withAppendedId(base, id).toString(), title, artist, album,
                        cur.getLong(4), cur.getLong(5), cur.getLong(6), cur.getInt(8), path, folder,
                        genre == null ? Tr.s("Sin género", "No genre") : genre));
            }
        }
        if (!genreColumn) fillGenresLegacy(c, out);
        return out;
    }

    /** Antes de Android 11 el género no viene en la tabla de audio: se busca en la tabla de géneros. */
    private static void fillGenresLegacy(Context c, List<Track> list) {
        Map<Long, Track> byId = new HashMap<>();
        for (Track t : list) byId.put(t.id, t);
        try (Cursor g = c.getContentResolver().query(MediaStore.Audio.Genres.EXTERNAL_CONTENT_URI,
                new String[]{MediaStore.Audio.Genres._ID, MediaStore.Audio.Genres.NAME}, null, null, null)) {
            if (g == null) return;
            while (g.moveToNext()) {
                String name = clean(g.getString(1), null);
                if (name == null) continue;
                Uri members = MediaStore.Audio.Genres.Members.getContentUri("external", g.getLong(0));
                try (Cursor m = c.getContentResolver().query(members,
                        new String[]{MediaStore.Audio.Genres.Members.AUDIO_ID}, null, null, null)) {
                    if (m == null) continue;
                    while (m.moveToNext()) {
                        Track t = byId.get(m.getLong(0));
                        if (t != null) t.genre = name;
                    }
                }
            }
        } catch (Exception ignored) {
        }
    }

    /**
     * Etiquetas UTF-8 leídas como Latin-1 ("ArcÃ¡ngel" → "Arcángel"): si todos los caracteres caben
     * en un byte y esos bytes son UTF-8 válido, se vuelven a decodificar.
     */
    static String fixMojibake(String s) {
        boolean suspicious = false;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c > 0xFF) return s;
            if (c == 0xC3 || c == 0xC2 || c == 0xC5 || c == 0xE2) suspicious = true;
        }
        if (!suspicious) return s;
        try {
            return java.nio.charset.StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(java.nio.charset.CodingErrorAction.REPORT)
                    .onUnmappableCharacter(java.nio.charset.CodingErrorAction.REPORT)
                    .decode(java.nio.ByteBuffer.wrap(s.getBytes(java.nio.charset.StandardCharsets.ISO_8859_1)))
                    .toString();
        } catch (java.nio.charset.CharacterCodingException e) {
            return s;
        }
    }

    private static String clean(String s, String def) {
        if (s == null) return def;
        s = fixMojibake(s.trim());
        if (s.isEmpty() || s.equals("<unknown>")) return def;
        return s;
    }

    /** Agrupa por artista, género o carpeta, con las claves en orden alfabético. */
    public static TreeMap<String, List<Track>> group(Context c, int kind) {
        TreeMap<String, List<Track>> map = new TreeMap<>(COLLATOR);
        String rootName = folderLabel(c, "");
        for (Track t : tracks) {
            String key = kind == ARTIST ? t.artist : kind == GENRE ? t.genre : folderLabel(rootName, t.folder);
            List<Track> l = map.get(key);
            if (l == null) map.put(key, l = new ArrayList<>());
            l.add(t);
        }
        Comparator<Track> order = kind == FOLDER
                ? (a, b) -> COLLATOR.compare(a.fileName(), b.fileName())
                : (a, b) -> {
                    int r = COLLATOR.compare(a.album, b.album);
                    if (r != 0) return r;
                    r = Integer.compare(a.trackNo, b.trackNo);
                    return r != 0 ? r : COLLATOR.compare(a.title, b.title);
                };
        for (List<Track> l : map.values()) Collections.sort(l, order);
        return map;
    }

    private static String folderLabel(String rootName, String folder) {
        return folder.isEmpty() ? rootName : folder;
    }

    public static String folderLabel(Context c, String folder) {
        if (!folder.isEmpty()) return folder;
        String r = root(c);
        return r == null ? Tr.s("Música", "Music") : new File(r).getName();
    }

    public static List<Track> recentlyAdded(int max) {
        List<Track> l = new ArrayList<>(tracks);
        Collections.sort(l, (a, b) -> Long.compare(b.dateAdded, a.dateAdded));
        return l.size() > max ? new ArrayList<>(l.subList(0, max)) : l;
    }

    // ---- Historial (lo escribe el servicio de reproducción) ----

    public static synchronized void addHistory(Context c, String uri) {
        if (TextUtils.isEmpty(uri)) return;
        SharedPreferences p = prefs(c);
        List<String> h = new ArrayList<>();
        h.add(uri);
        for (String s : p.getString("history", "").split("\n")) {
            if (!s.isEmpty() && !s.equals(uri) && h.size() < MAX_HISTORY) h.add(s);
        }
        p.edit().putString("history", TextUtils.join("\n", h)).apply();
    }

    // ------------------------------------------------------------------ favoritos

    /** Avisos (hilo principal) cuando cambian los favoritos, para el corazón de la app y del auto. */
    public static final List<Runnable> favoriteListeners = new ArrayList<>();
    private static java.util.LinkedHashSet<String> favs;

    private static java.util.LinkedHashSet<String> favs(Context c) {
        if (favs == null) {
            favs = new java.util.LinkedHashSet<>();
            for (String s : prefs(c).getString("favorites", "").split("\n")) if (!s.isEmpty()) favs.add(s);
        }
        return favs;
    }

    public static synchronized boolean isFavorite(Context c, String uri) {
        return uri != null && favs(c).contains(uri);
    }

    /** Marca o desmarca; devuelve el estado nuevo. */
    public static synchronized boolean toggleFavorite(Context c, String uri) {
        if (TextUtils.isEmpty(uri)) return false;
        java.util.LinkedHashSet<String> f = favs(c);
        boolean on;
        if (f.remove(uri)) {
            on = false;
        } else {
            // las nuevas primero
            java.util.LinkedHashSet<String> n = new java.util.LinkedHashSet<>();
            n.add(uri);
            n.addAll(f);
            favs = f = n;
            on = true;
        }
        prefs(c).edit().putString("favorites", TextUtils.join("\n", f)).apply();
        MAIN.post(() -> {
            for (Runnable r : new ArrayList<>(favoriteListeners)) r.run();
        });
        return on;
    }

    /** Favoritos, la última marcada primero. */
    public static synchronized List<Track> favorites(Context c) {
        List<Track> out = new ArrayList<>();
        for (String s : favs(c)) {
            Track t = byUri.get(s);
            if (t != null) out.add(t);
        }
        return out;
    }

    public static List<Track> recentlyPlayed(Context c) {
        List<Track> out = new ArrayList<>();
        for (String s : prefs(c).getString("history", "").split("\n")) {
            Track t = byUri.get(s);
            if (t != null) out.add(t);
        }
        return out;
    }
}
