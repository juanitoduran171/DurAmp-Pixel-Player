package com.skinplay;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Color;
import android.graphics.Typeface;
import android.media.audiofx.AudioEffect;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.provider.DocumentsContract;
import android.provider.OpenableColumns;
import android.content.res.ColorStateList;
import android.text.Editable;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.AbsListView;
import android.widget.AdapterView;
import android.widget.FrameLayout;
import android.widget.BaseAdapter;
import android.widget.EditText;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.TextView;
import android.widget.Toast;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

import androidx.annotation.NonNull;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MediaMetadata;
import androidx.media3.common.Player;
import androidx.media3.session.MediaController;
import androidx.media3.session.SessionToken;

import com.google.common.util.concurrent.ListenableFuture;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.util.Random;

public class MainActivity extends Activity implements SkinView.Host, PlaylistFrame.Host, EqView.Host, LyricsView.Host {
    private static final int REQ_FOLDER = 1, REQ_SKIN = 2, REQ_PERM = 3;

    /** Clave, español, inglés. */
    private static final String[][] TABS = {
            {"artistas", "Artistas", "Artists"}, {"generos", "Géneros", "Genres"}, {"pistas", "Pistas", "Tracks"},
            {"recientes", "Recientes", "Recent"}, {"favoritos", "Favoritos", "Favorites"}, {"anadidos", "Añadidos", "Added"},
            {"carpetas", "Carpetas", "Folders"}, {"lista", "Lista", "Playlist"}};

    private Skin skin;
    private LinearLayout root, tabBar;
    private SkinView skinView;
    private PlaylistFrame frame;
    private TextView header;
    private ListView listView;
    private final RowAdapter adapter = new RowAdapter();

    private ListenableFuture<MediaController> controllerFuture;
    private MediaController ctl;

    private String tab = "artistas";
    private String group;       // artista / género / carpeta abierta (null = lista de grupos)
    private int groupScroll;
    private List<Track> groupTracks; // grupo abierto desde la búsqueda (artista o álbum)
    private EditText searchBox;
    private String query = "";
    // Al teclear solo se lanza la búsqueda (en segundo plano); la lista se arma una vez, con el resultado
    private final Runnable runSearch = () -> {
        if (Library.norm(query).trim().isEmpty() || !Library.isLoaded()) refresh();
        else startSearch(query, false);
    };
    private List<Track> viewTracks = new ArrayList<>(); // pistas reproducibles de la vista actual
    private Object backCallback;

    // ------------------------------------------------------------------ ciclo de vida

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        tab = Library.prefs(this).getString("tab", "artistas");
        setVolumeControlStream(android.media.AudioManager.STREAM_MUSIC); // botones de volumen = multimedia
        installBundledSkins();
        skin = loadSavedSkin();
        buildUi();
        applySkin();
        updateSearchBox(false);
        if (!hasAudioPermission()) requestAudioPermission();
        else if (Library.root(this) != null && !Library.isLoaded()) reloadLibrary(false);
        refresh();
        Library.changeListeners.add(libChanged);
        if (state == null) openSkinFrom(getIntent()); // si se recrea la pantalla no se importa otra vez
    }

    @Override
    protected void onDestroy() {
        Library.changeListeners.remove(libChanged);
        super.onDestroy();
    }

    @Override
    protected void onStart() {
        super.onStart();
        Library.check(this); // música que entró o salió mientras tanto
        Library.favoriteListeners.add(favChanged);
        skinView.start();
        frame.start();
        SessionToken token = new SessionToken(this, new ComponentName(this, PlaybackService.class));
        controllerFuture = new MediaController.Builder(this, token).buildAsync();
        controllerFuture.addListener(() -> {
            try {
                ctl = controllerFuture.get();
            } catch (Exception e) {
                return;
            }
            ctl.addListener(new Player.Listener() {
                @Override
                public void onEvents(@NonNull Player player, @NonNull Player.Events events) {
                    if (events.contains(Player.EVENT_MEDIA_ITEM_TRANSITION)) {
                        updateHeart();
                        // justo antes de dibujar: si llega otro notifyDataSetChanged entre medio, se pierde el salto
                        listView.postOnAnimation(MainActivity.this::followCurrent);
                        abButton.post(MainActivity.this::updateAb); // el servicio borra el A-B al cambiar de canción
                    }
                    skinView.invalidate();
                    frame.invalidate();
                    if (events.contains(Player.EVENT_TIMELINE_CHANGED) && "lista".equals(tab)) refresh();
                    else adapter.notifyDataSetChanged();
                }
            });
            updateHeart();
            updateAb();
            ctl.setVolume(1f); // el volumen lo maneja el sistema (barra del skin = volumen multimedia)
            skinView.setPlayer(ctl);
            frame.setPlayer(ctl);
            lyricsView.setPlayer(ctl);
            analyzerView.setPlayer(ctl);
            refresh();
        }, getMainExecutor());
    }

    @Override
    protected void onStop() {
        Library.favoriteListeners.remove(favChanged);
        skinView.stop();
        skinView.setPlayer(null);
        lyricsView.setPlayer(null);
        analyzerView.setPlayer(null);
        frame.stop();
        frame.setPlayer(null);
        if (controllerFuture != null) MediaController.releaseFuture(controllerFuture);
        controllerFuture = null;
        ctl = null;
        super.onStop();
    }

    // ------------------------------------------------------------------ interfaz

    private int dp(float v) {
        return Math.round(TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, getResources().getDisplayMetrics()));
    }

    private EqView eqView;
    private LyricsView lyricsView;
    private AnalyzerView analyzerView;
    private String panel = "lyrics"; // debajo de la ventana principal: "eq", "lyrics", "analyzer" o "none"

    private void buildUi() {
        root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setOnApplyWindowInsetsListener((v, ins) -> {
            v.setPadding(ins.getSystemWindowInsetLeft(), ins.getSystemWindowInsetTop(),
                    ins.getSystemWindowInsetRight(), ins.getSystemWindowInsetBottom());
            return ins.consumeSystemWindowInsets();
        });

        skinView = new SkinView(this);
        skinView.setHost(this);
        skinView.setVisMode(Library.prefs(this).getInt("vis", Vis.SPECTRUM));
        root.addView(skinView, new LinearLayout.LayoutParams(-1, -2));

        EqProcessor.load(this);
        eqView = new EqView(this, skinView);
        eqView.setHost(this);
        root.addView(eqView, new LinearLayout.LayoutParams(-1, -2));
        lyricsView = new LyricsView(this, skinView);
        lyricsView.setHost(this);
        root.addView(lyricsView, new LinearLayout.LayoutParams(-1, -2));
        analyzerView = new AnalyzerView(this, skinView);
        root.addView(analyzerView, new LinearLayout.LayoutParams(-1, -2));
        android.content.SharedPreferences pr = Library.prefs(this);
        setPanel(pr.getString("panel", pr.getBoolean("eq_shown", false) ? "eq" : "lyrics"));

        LinearLayout bar = new LinearLayout(this);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        HorizontalScrollView hs = new HorizontalScrollView(this);
        hs.setHorizontalScrollBarEnabled(false);
        tabBar = new LinearLayout(this);
        tabBar.setOrientation(LinearLayout.HORIZONTAL);
        ImageView lupa = new ImageView(this);
        lupa.setImageResource(R.drawable.ic_search);
        lupa.setTag("buscar");
        lupa.setContentDescription(Tr.s("Buscar", "Search"));
        lupa.setScaleType(ImageView.ScaleType.CENTER);
        lupa.setPadding(dp(16), 0, dp(6), 0);
        lupa.setOnClickListener(v -> selectTab("buscar"));
        for (String[] t : TABS) {
            TextView tv = new TextView(this);
            tv.setText(Tr.s(t[1], t[2]));
            tv.setTag(t[0]);
            tv.setTextSize(15);
            tv.setPadding(dp(14), dp(11), dp(14), dp(11));
            tv.setOnClickListener(v -> selectTab((String) v.getTag()));
            tabBar.addView(tv);
        }
        // A/B al final de todo: repetir un tramo (inicio, final y repite, borrar)
        abButton = new TextView(this);
        abButton.setText("A/B");
        abButton.setTag("ab");
        abButton.setTextSize(15);
        abButton.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        abButton.setPadding(dp(16), dp(11), dp(16), dp(11));
        abButton.setOnClickListener(v -> onAbPress());
        tabBar.addView(abButton);
        hs.addView(tabBar);
        // corazón junto a la lupa: favorita la canción que suena
        heart = new ImageView(this);
        heart.setImageResource(R.drawable.ic_heart_outline);
        heart.setTag("heart");
        heart.setContentDescription(Tr.s("Favorito", "Favorite"));
        heart.setScaleType(ImageView.ScaleType.CENTER);
        heart.setPadding(dp(6), 0, dp(12), 0); // pegado a la lupa
        heart.setOnClickListener(v -> onHeart());
        bar.addView(lupa, new LinearLayout.LayoutParams(-2, -1)); // fija a la izquierda
        bar.addView(heart, new LinearLayout.LayoutParams(-2, -1));
        bar.addView(hs, new LinearLayout.LayoutParams(0, -2, 1));
        TextView more = new TextView(this);
        more.setText("⋮");
        more.setTextSize(22);
        more.setGravity(Gravity.CENTER);
        more.setPadding(dp(14), 0, dp(14), 0);
        more.setTag("more");
        more.setOnClickListener(v -> onMenu());
        bar.addView(more, new LinearLayout.LayoutParams(-2, -1));

        header = new TextView(this);
        header.setTextSize(13);
        header.setPadding(dp(14), dp(6), dp(14), dp(6));
        header.setSingleLine(true);
        header.setEllipsize(TextUtils.TruncateAt.END);
        header.setOnClickListener(v -> { if (group != null) closeGroup(); });
        LinearLayout content = new LinearLayout(this);
        content.setOrientation(LinearLayout.VERTICAL);

        searchBox = new EditText(this);
        searchBox.setHint(Tr.s("Buscar artistas, álbumes o pistas", "Search artists, albums or tracks"));
        searchBox.setSingleLine(true);
        searchBox.setTextSize(16);
        searchBox.setImeOptions(EditorInfo.IME_ACTION_SEARCH);
        searchBox.setPadding(dp(14), dp(10), dp(14), dp(10));
        searchBox.setVisibility(View.GONE);
        searchBox.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int a, int b, int c) {}
            @Override public void onTextChanged(CharSequence s, int a, int b, int c) {}
            @Override public void afterTextChanged(Editable e) {
                query = e.toString();
                group = null;
                groupTracks = null;
                listView.removeCallbacks(runSearch);
                listView.postDelayed(runSearch, 250);
            }
        });
        searchBox.setOnEditorActionListener((v, id, ev) -> {
            hideKeyboard();
            return true;
        });
        content.addView(searchBox, new LinearLayout.LayoutParams(-1, -2));
        content.addView(header, new LinearLayout.LayoutParams(-1, -2));

        listView = new ListView(this);
        listView.setAdapter(adapter);
        listView.setDivider(null);
        listView.setFastScrollEnabled(true);
        listView.setOnItemClickListener(this::onRowClick);
        listView.setOnItemLongClickListener(this::onRowLongClick);
        // El dedo se mira aquí: al deslizar hasta el tope, ListView a veces no avisa SCROLL_STATE_IDLE
        listView.setOnTouchListener((v, e) -> {
            int a = e.getActionMasked();
            if (a == MotionEvent.ACTION_DOWN) {
                listTouched = true;
                listScrolled = false;
            } else if (a == MotionEvent.ACTION_UP || a == MotionEvent.ACTION_CANCEL) {
                listTouched = false;
                if (listScrolled) onListDragged();
            }
            return false;
        });
        listView.setOnScrollListener(new AbsListView.OnScrollListener() {
            @Override public void onScrollStateChanged(AbsListView v, int state) {
                if (state == SCROLL_STATE_TOUCH_SCROLL) listScrolled = true;
                // tras moverla a mano, sigue de nuevo solo si dejó la canción actual a la vista
                if (state == SCROLL_STATE_IDLE) onListDragged();
            }
            @Override public void onScroll(AbsListView v, int first, int visible, int total) {
                if (frame != null) frame.invalidate();
            }
        });
        content.addView(listView, new LinearLayout.LayoutParams(-1, 0, 1));

        frame = new PlaylistFrame(this, skinView);
        frame.setHost(this);
        frame.setList(listView);
        frame.addView(content, new FrameLayout.LayoutParams(-1, -1));
        root.addView(frame, new LinearLayout.LayoutParams(-1, 0, 1));
        // Pestañas abajo: arriba quedan juntas la ventana principal y la lista, como en el reproductor clásico
        root.addView(bar, new LinearLayout.LayoutParams(-1, -2));

        setContentView(root);
    }

    private void applySkin() {
        skinView.setSkin(skin);
        if (eqView != null) eqView.setSkin(skin);
        if (lyricsView != null) lyricsView.setSkin(skin);
        frame.setSkin(skin);
        frame.setBackgroundColor(skin.normalBg);
        root.setBackgroundColor(skin.normalBg);
        listView.setBackgroundColor(skin.normalBg);
        listView.setCacheColorHint(skin.normalBg);
        header.setTextColor(blend(skin.normal, skin.normalBg, 0.65f));
        searchBox.setTextColor(skin.current);
        searchBox.setHintTextColor(blend(skin.normal, skin.normalBg, 0.5f));
        searchBox.setBackgroundColor(blend(skin.selectedBg, skin.normalBg, 0.55f));
        header.setBackgroundColor(blend(skin.selectedBg, skin.normalBg, 0.35f));
        getWindow().setStatusBarColor(skin.normalBg);
        getWindow().setNavigationBarColor(skin.normalBg);
        updateTabs();
        adapter.notifyDataSetChanged();
    }

    private static int blend(int a, int b, float f) {
        return Color.rgb(
                Math.round(Color.red(a) * f + Color.red(b) * (1 - f)),
                Math.round(Color.green(a) * f + Color.green(b) * (1 - f)),
                Math.round(Color.blue(a) * f + Color.blue(b) * (1 - f)));
    }

    private void updateTabs() {
        for (int i = 0; i < tabBar.getChildCount(); i++) {
            View tv = tabBar.getChildAt(i);
            boolean sel = tv.getTag().equals(tab);
            if (tv instanceof TextView) {
                ((TextView) tv).setTextColor(sel ? skin.current : skin.normal);
                ((TextView) tv).setTypeface(null, sel ? Typeface.BOLD : Typeface.NORMAL);
            } else if (tv instanceof ImageView) {
                ((ImageView) tv).setImageTintList(ColorStateList.valueOf(sel ? skin.current : skin.normal));
            }
            tv.setBackgroundColor(sel ? skin.selectedBg : Color.TRANSPARENT);
            if (sel) {
                HorizontalScrollView hs = (HorizontalScrollView) tabBar.getParent();
                hs.post(() -> hs.smoothScrollTo(Math.max(0, tv.getLeft() - (hs.getWidth() - tv.getWidth()) / 2), 0));
            }
        }
        ViewGroup bar = (ViewGroup) tabBar.getParent().getParent();
        View more = bar.findViewWithTag("more");
        if (more instanceof TextView) ((TextView) more).setTextColor(skin.normal);
        updateHeart();
        updateAb();
        View lupa = bar.findViewWithTag("buscar");
        if (lupa instanceof ImageView) {
            boolean sel = tab.equals("buscar");
            ((ImageView) lupa).setImageTintList(ColorStateList.valueOf(sel ? skin.current : skin.normal));
            lupa.setBackgroundColor(sel ? skin.selectedBg : Color.TRANSPARENT);
        }
    }

    private String markedArtist; // resaltado en la pestaña Artistas ("Más de …")

    /** Va a la pestaña Artistas con ese artista marcado y a la vista, sin abrirlo. */
    private void showArtist(String artist) {
        hideKeyboard();
        selectTab("artistas");
        for (int i = 0; i < adapter.rows.size(); i++) {
            Row r = adapter.rows.get(i);
            // los grupos se juntan con COLLATOR: el nombre puede diferir en mayúsculas o tildes
            if (r.kind != GROUP || Library.COLLATOR.compare(r.title, artist) != 0) continue;
            markedArtist = r.title;
            adapter.notifyDataSetChanged();
            int pos = i;
            listView.postOnAnimation(() -> listView.setSelectionFromTop(pos, listView.getHeight() / 3));
            return;
        }
    }

    private void selectTab(String t) {
        tab = t;
        markedArtist = null;
        userAway = false;
        group = null;
        groupTracks = null;
        Library.prefs(this).edit().putString("tab", t).apply();
        updateTabs();
        updateSearchBox(true);
        refresh();
        listView.setSelection(0);
    }

    private void updateSearchBox(boolean focus) {
        boolean on = tab.equals("buscar");
        searchBox.setVisibility(on ? View.VISIBLE : View.GONE);
        if (on && focus) {
            searchBox.requestFocus();
            searchBox.post(() -> ((InputMethodManager) getSystemService(INPUT_METHOD_SERVICE))
                    .showSoftInput(searchBox, InputMethodManager.SHOW_IMPLICIT));
        } else if (!on) {
            hideKeyboard();
        }
    }

    private void hideKeyboard() {
        ((InputMethodManager) getSystemService(INPUT_METHOD_SERVICE)).hideSoftInputFromWindow(searchBox.getWindowToken(), 0);
        searchBox.clearFocus();
    }

    private void openGroup(String name) {
        groupScroll = listView.getFirstVisiblePosition();
        group = name;
        userAway = false;
        refresh();
        listView.setSelection(0);
    }

    private void closeGroup() {
        group = null;
        groupTracks = null;
        refresh();
        listView.setSelection(groupScroll);
    }

    // ------------------------------------------------------------------ contenido de la lista

    private static final int GROUP = 0, TRACK = 1, ACTION = 2, SECTION = 3;

    private static final class Row {
        int kind;
        String title, detail, right, action;
        Track track;
        List<Track> tracks;
        int queueIndex = -1;
        String mediaId;
    }

    private Row action(String key, String title, List<Track> tracks) {
        Row r = new Row();
        r.kind = ACTION;
        r.action = key;
        r.title = title;
        r.tracks = tracks;
        return r;
    }

    private Row trackRow(Track t) {
        Row r = new Row();
        r.kind = TRACK;
        r.track = t;
        r.mediaId = t.uri;
        r.title = t.title;
        r.detail = t.artist + " · " + t.album;
        r.right = Track.time(t.durationMs);
        return r;
    }

    private void refresh() {
        List<Row> rows = new ArrayList<>();
        viewTracks = new ArrayList<>();
        String head;
        String tabName = tabName(tab);

        if (!hasAudioPermission()) {
            head = Tr.s("Sin permiso", "No permission");
            rows.add(action("perm", Tr.s("Permitir acceso a la música", "Allow access to your music"), null));
        } else if (Library.root(this) == null) {
            head = Tr.s("Biblioteca vacía", "Empty library");
            rows.add(action("pick", Tr.s("Elegir la carpeta de música", "Choose your music folder"), null));
        } else if (!Library.isLoaded()) {
            head = Tr.s("Cargando biblioteca…", "Loading library…");
        } else if (tab.equals("buscar")) {
            head = buildSearch(rows);
        } else if (tab.equals("lista")) {
            int n = ctl == null ? 0 : ctl.getMediaItemCount();
            head = Tr.s("Lista de reproducción · ", "Playlist · ") + count(n);
            for (int i = 0; i < n; i++) {
                MediaItem mi = ctl.getMediaItemAt(i);
                Track t = Library.get(mi.mediaId);
                Row r;
                if (t != null) {
                    r = trackRow(t);
                } else {
                    r = new Row();
                    r.kind = TRACK;
                    MediaMetadata md = mi.mediaMetadata;
                    r.title = md.title == null ? mi.mediaId : md.title.toString();
                    r.detail = md.artist == null ? "" : md.artist.toString();
                    r.mediaId = mi.mediaId;
                }
                r.title = (i + 1) + ". " + r.title;
                r.queueIndex = i;
                rows.add(r);
            }
            if (n == 0) rows.add(action("none", Tr.s("La lista está vacía: toca una canción para empezar", "The playlist is empty: tap a song to start"), null));
        } else if (tab.equals("artistas") || tab.equals("generos") || tab.equals("carpetas")) {
            int kind = tab.equals("artistas") ? Library.ARTIST : tab.equals("generos") ? Library.GENRE : Library.FOLDER;
            Map<String, List<Track>> groups = Library.group(this, kind);
            if (group != null && groups.containsKey(group)) {
                List<Track> ts = groups.get(group);
                head = "‹  " + group + " · " + count(ts.size());
                rows.add(action("playall", Tr.s("▶  Reproducir todo", "▶  Play all"), ts));
                rows.add(action("shuffle", Tr.s("⤨  Aleatorio", "⤨  Shuffle"), ts));
                for (Track t : ts) {
                    Row r = trackRow(t);
                    if (kind == Library.ARTIST) r.detail = t.album;
                    if (kind == Library.FOLDER) r.detail = t.artist;
                    rows.add(r);
                    viewTracks.add(t);
                }
            } else {
                group = null;
                head = tabName + " · " + groups.size();
                for (Map.Entry<String, List<Track>> e : groups.entrySet()) {
                    Row r = new Row();
                    r.kind = GROUP;
                    r.title = e.getKey();
                    r.tracks = e.getValue();
                    r.detail = count(e.getValue().size());
                    r.right = "›";
                    rows.add(r);
                }
            }
        } else {
            List<Track> ts = tab.equals("pistas") ? Library.all()
                    : tab.equals("recientes") ? Library.recentlyPlayed(this)
                    : tab.equals("favoritos") ? Library.favorites(this)
                    : Library.recentlyAdded(300);
            head = tabName + " · " + count(ts.size());
            if (!ts.isEmpty()) {
                rows.add(action("playall", Tr.s("▶  Reproducir todo", "▶  Play all"), ts));
                rows.add(action("shuffle", Tr.s("⤨  Aleatorio", "⤨  Shuffle"), ts));
            } else if (tab.equals("recientes")) {
                rows.add(action("none", Tr.s("Aún no has escuchado nada", "You haven't played anything yet"), null));
            } else if (tab.equals("favoritos")) {
                rows.add(action("none", Tr.s("Toca el corazón mientras suena una canción para agregarla", "Tap the heart while a song is playing to add it"), null));
            }
            for (Track t : ts) {
                rows.add(trackRow(t));
                viewTracks.add(t);
            }
        }
        if (Library.isLoaded() && Library.root(this) != null && Library.all().isEmpty() && !tab.equals("lista")) {
            rows.clear();
            rows.add(action("none", Tr.s("No hay música en ", "No music in ") + Library.root(this), null));
            rows.add(action("pick", Tr.s("Elegir otra carpeta", "Choose another folder"), null));
        }
        header.setText(head);
        adapter.rows = rows;
        adapter.notifyDataSetChanged();
        updateBack();
    }

    // ------------------------------------------------------------------ búsqueda

    private static boolean matches(String text, String[] words) {
        for (String w : words) if (!text.contains(w)) return false;
        return true;
    }

    /** Resultado de una búsqueda, calculado en segundo plano. */
    private static final class SearchResult {
        final String query;
        final List<String> artistNames = new ArrayList<>();
        final Map<String, List<Track>> artists = new LinkedHashMap<>();
        final List<List<Track>> albums = new ArrayList<>();
        int artistCount, albumCount;
        final List<Track> tracks = new ArrayList<>();
        // Filas ya armadas (también en segundo plano), listas para mostrar
        final List<Row> rows = new ArrayList<>();
        String head;
        SearchResult(String q) { query = q; }
    }

    private static final int MAX_GROUPS = 30, MAX_TRACKS = 300;
    private final java.util.concurrent.ExecutorService searchExec = java.util.concurrent.Executors.newSingleThreadExecutor();
    private volatile int searchGen;
    private SearchResult searchResult;
    private String searchRunning;

    private void startSearch(String q, boolean keepPlace) {
        if (q.equals(searchRunning)) return;
        searchRunning = q;
        final int gen = ++searchGen;
        final List<Track> all = Library.all();
        searchExec.execute(() -> {
            SearchResult r = computeSearch(q, all, gen);
            if (r == null) return; // la reemplazó otra búsqueda
            runOnUiThread(() -> {
                if (gen != searchGen) return;
                searchResult = r;
                searchRunning = null;
                if (tab.equals("buscar") && groupTracks == null) {
                    if (keepPlace) {
                        refreshInPlace();
                        return;
                    }
                    refresh();
                    listView.setSelection(0);
                }
            });
        });
    }

    /** Corre fuera del hilo de la pantalla; devuelve null si ya no hace falta. */
    private SearchResult computeSearch(String query, List<Track> all, int gen) {
        String q = Library.norm(query).trim();
        String[] words = q.split("\\s+");
        String[] first = {words[0]};
        SearchResult r = new SearchResult(query);
        Map<Long, List<Track>> albums = new LinkedHashMap<>();
        int i = 0;
        for (Track t : all) {
            if ((++i & 511) == 0 && gen != searchGen) return null;
            if (matches(t.nArtist, words)) {
                List<Track> l = r.artists.get(t.artist);
                if (l == null) r.artists.put(t.artist, l = new ArrayList<>());
                l.add(t);
            }
            if (matches(t.nAlbum, first) && matches(t.nAlbumArtist, words)) {
                List<Track> l = albums.get(t.albumId);
                if (l == null) albums.put(t.albumId, l = new ArrayList<>());
                l.add(t);
            }
            if (r.tracks.size() < MAX_TRACKS && matches(t.nTitleArtist, words)) r.tracks.add(t);
        }
        Comparator<Track> albumOrder = (x, y) -> {
            int c = Integer.compare(x.trackNo, y.trackNo);
            return c != 0 ? c : Library.COLLATOR.compare(x.title, y.title);
        };
        r.artistCount = r.artists.size();
        r.artistNames.addAll(r.artists.keySet());
        Collections.sort(r.artistNames, Library.COLLATOR);
        if (r.artistNames.size() > MAX_GROUPS) r.artistNames.subList(MAX_GROUPS, r.artistNames.size()).clear();
        for (String n : r.artistNames) {
            Collections.sort(r.artists.get(n), (x, y) -> {
                int c = Library.COLLATOR.compare(x.album, y.album);
                return c != 0 ? c : albumOrder.compare(x, y);
            });
        }
        r.albumCount = albums.size();
        r.albums.addAll(albums.values());
        Collections.sort(r.albums, (x, y) -> Library.COLLATOR.compare(x.get(0).album, y.get(0).album));
        if (r.albums.size() > MAX_GROUPS) r.albums.subList(MAX_GROUPS, r.albums.size()).clear();
        for (List<Track> l : r.albums) Collections.sort(l, albumOrder);
        if (gen != searchGen) return null;

        if (!r.artistNames.isEmpty()) {
            r.rows.add(section(Tr.s("ARTISTAS · ", "ARTISTS · ") + r.artistCount));
            for (String n : r.artistNames) {
                List<Track> l = r.artists.get(n);
                r.rows.add(groupRow(n, count(l.size()), l));
            }
        }
        if (!r.albums.isEmpty()) {
            r.rows.add(section(Tr.s("ÁLBUMES · ", "ALBUMS · ") + r.albumCount));
            for (List<Track> l : r.albums)
                r.rows.add(groupRow(l.get(0).album, l.get(0).artist + " · " + count(l.size()), l));
        }
        if (!r.tracks.isEmpty()) {
            r.rows.add(section(Tr.s("PISTAS · ", "TRACKS · ") + r.tracks.size() + (r.tracks.size() >= MAX_TRACKS ? "+" : "")));
            for (Track t : r.tracks) r.rows.add(trackRow(t));
        }
        if (r.rows.isEmpty()) r.rows.add(section(Tr.s("Sin resultados para \"", "No results for \"") + query.trim() + "\""));
        int total = r.artistCount + r.albumCount + r.tracks.size();
        r.head = Tr.s("Buscar · ", "Search · ") + total + (total == 1 ? Tr.s(" resultado", " result") : Tr.s(" resultados", " results"));
        return gen == searchGen ? r : null;
    }

    /** Llena la lista con artistas, álbumes y pistas que coinciden; devuelve el encabezado. */
    private String buildSearch(List<Row> rows) {
        if (group != null && groupTracks != null) {
            rows.add(action("playall", Tr.s("▶  Reproducir todo", "▶  Play all"), groupTracks));
            rows.add(action("shuffle", Tr.s("⤨  Aleatorio", "⤨  Shuffle"), groupTracks));
            for (Track t : groupTracks) {
                rows.add(trackRow(t));
                viewTracks.add(t);
            }
            return "‹  " + group + " · " + count(groupTracks.size());
        }
        String q = query.trim();
        if (Library.norm(q).isEmpty()) {
            rows.add(section(Tr.s("Escribe el nombre de un artista, álbum o canción", "Type an artist, album or song name")));
            return Tr.s("Buscar", "Search");
        }
        SearchResult r = searchResult;
        if (r == null || !r.query.equals(query)) {
            startSearch(query, false);
            if (r == null) return Tr.s("Buscando…", "Searching…"); // mientras tanto se queda vacía la primera vez
        }
        rows.addAll(r.rows);
        viewTracks.addAll(r.tracks);
        String head = r.head;
        return r.query.equals(query) ? head : Tr.s("Buscando…", "Searching…");
    }

    private Row section(String title) {
        Row r = new Row();
        r.kind = SECTION;
        r.title = title;
        return r;
    }

    private Row groupRow(String title, String detail, List<Track> tracks) {
        Row r = new Row();
        r.kind = GROUP;
        r.title = title;
        r.detail = detail;
        r.tracks = tracks;
        r.right = "›";
        return r;
    }

    private static String count(int n) {
        return Tr.tracks(n);
    }

    private static String tabName(String key) {
        for (String[] t : TABS) if (t[0].equals(key)) return Tr.s(t[1], t[2]);
        return key;
    }

    /** Fila de la canción que suena en la lista visible; -1 si no está. */
    private int playingRow() {
        String id = currentId();
        if (id == null) return -1;
        int qi = ctl.getCurrentMediaItemIndex();
        List<Row> rows = adapter.rows;
        for (int i = 0; i < rows.size(); i++) {
            Row r = rows.get(i);
            if (id.equals(r.mediaId) && (r.queueIndex < 0 || r.queueIndex == qi)) return i;
        }
        return -1;
    }

    private boolean listTouched;    // el dedo está sobre la lista
    private boolean listScrolled;   // con ese toque la desplazó
    private boolean userAway;       // la movió a mano y dejó la canción actual fuera de la vista

    private boolean rowVisible(int pos) {
        int first = listView.getFirstVisiblePosition(), last = listView.getLastVisiblePosition();
        View v = pos < first || pos > last ? null : listView.getChildAt(pos - first);
        return v != null && v.getTop() >= 0 && v.getBottom() <= listView.getHeight();
    }

    /** El usuario terminó de mover la lista (con el dedo o con la barra del skin). */
    @Override
    public void onListDragged() {
        listView.post(() -> {
            int pos = playingRow();
            userAway = pos >= 0 && (pos < listView.getFirstVisiblePosition() || pos > listView.getLastVisiblePosition());
        });
    }

    /**
     * Al cambiar de canción la lista la sigue (como la lista del reproductor clásico), salvo que el
     * usuario la haya movido a mano para mirar otra parte.
     */
    private void followCurrent() {
        int pos = playingRow();
        if (pos < 0 || listTouched) return;
        if (rowVisible(pos)) {
            userAway = false;
            return;
        }
        if (userAway) return;
        // directo, sin animación: en listas de miles de pistas tardaba en recorrerlas
        listView.setSelectionFromTop(pos, listView.getHeight() / 3);
    }

    private String currentId() {
        if (ctl == null || ctl.getMediaItemCount() == 0) return null;
        MediaItem mi = ctl.getCurrentMediaItem();
        return mi == null ? null : mi.mediaId;
    }

    private final class RowAdapter extends BaseAdapter {
        List<Row> rows = Collections.emptyList();

        @Override public int getCount() { return rows.size(); }
        @Override public Object getItem(int i) { return rows.get(i); }
        @Override public long getItemId(int i) { return i; }

        @Override
        public View getView(int i, View v, ViewGroup parent) {
            Holder h;
            if (v == null) {
                h = new Holder();
                LinearLayout row = new LinearLayout(MainActivity.this);
                row.setOrientation(LinearLayout.HORIZONTAL);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setPadding(dp(14), dp(9), dp(14), dp(9));
                row.setMinimumHeight(dp(52));
                LinearLayout texts = new LinearLayout(MainActivity.this);
                texts.setOrientation(LinearLayout.VERTICAL);
                h.title = new TextView(MainActivity.this);
                h.title.setTextSize(16);
                h.title.setSingleLine(true);
                h.title.setEllipsize(TextUtils.TruncateAt.END);
                h.detail = new TextView(MainActivity.this);
                h.detail.setTextSize(12.5f);
                h.detail.setSingleLine(true);
                h.detail.setEllipsize(TextUtils.TruncateAt.END);
                texts.addView(h.title);
                texts.addView(h.detail);
                row.addView(texts, new LinearLayout.LayoutParams(0, -2, 1));
                h.right = new TextView(MainActivity.this);
                h.right.setTextSize(13);
                h.right.setPadding(dp(10), 0, 0, 0);
                row.addView(h.right);
                row.setTag(h);
                v = row;
            } else {
                h = (Holder) v.getTag();
            }
            Row r = rows.get(i);
            boolean playing = r.mediaId != null && r.mediaId.equals(currentId())
                    && (r.queueIndex < 0 || (ctl != null && r.queueIndex == ctl.getCurrentMediaItemIndex()));
            boolean marked = r.kind == GROUP && markedArtist != null && tab.equals("artistas")
                    && markedArtist.equals(r.title);
            h.title.setText(r.title);
            h.title.setTextColor(r.kind == ACTION || r.kind == SECTION || playing || marked ? skin.current : skin.normal);
            h.title.setTypeface(null, playing || marked || r.kind == SECTION ? Typeface.BOLD : Typeface.NORMAL);
            h.title.setTextSize(r.kind == SECTION ? 13 : 16);
            v.setMinimumHeight(r.kind == SECTION ? dp(36) : dp(52));
            h.detail.setText(r.detail == null ? "" : r.detail);
            h.detail.setVisibility(TextUtils.isEmpty(r.detail) ? View.GONE : View.VISIBLE);
            h.detail.setTextColor(blend(skin.normal, skin.normalBg, 0.6f));
            h.right.setText(r.right == null ? "" : r.right);
            h.right.setTextColor(blend(skin.normal, skin.normalBg, 0.7f));
            v.setBackgroundColor(playing || marked ? skin.selectedBg : Color.TRANSPARENT);
            return v;
        }
    }

    private static final class Holder {
        TextView title, detail, right;
    }

    // ------------------------------------------------------------------ toques en la lista

    private void onRowClick(AdapterView<?> p, View v, int pos, long id) {
        Row r = adapter.rows.get(pos);
        switch (r.kind) {
            case ACTION:
                switch (r.action) {
                    case "perm": requestAudioPermission(); break;
                    case "pick": pickFolder(); break;
                    case "playall": play(r.tracks, 0, false); break;
                    case "shuffle": play(r.tracks, new Random().nextInt(r.tracks.size()), true); break;
                }
                break;
            case GROUP:
                if (tab.equals("buscar")) {
                    hideKeyboard();
                    groupScroll = listView.getFirstVisiblePosition();
                    group = r.title;
                    groupTracks = r.tracks;
                    refresh();
                    listView.setSelection(0);
                } else {
                    openGroup(r.title);
                }
                break;
            case TRACK:
                if (r.queueIndex >= 0) {
                    if (ctl == null) return;
                    ctl.seekTo(r.queueIndex, 0);
                    if (ctl.getPlaybackState() == Player.STATE_IDLE) ctl.prepare();
                    ctl.play();
                } else if (r.track != null) {
                    int idx = viewTracks.indexOf(r.track);
                    play(viewTracks, Math.max(0, idx), false);
                }
                break;
        }
    }

    private boolean onRowLongClick(AdapterView<?> p, View v, int pos, long id) {
        Row r = adapter.rows.get(pos);
        if (r.kind == GROUP) {
            dialog(r.title, new String[]{Tr.s("Reproducir", "Play"), Tr.s("Aleatorio", "Shuffle"), Tr.s("Añadir a la lista", "Add to playlist")}, w -> {
                if (w == 0) play(r.tracks, 0, false);
                else if (w == 1) play(r.tracks, new Random().nextInt(r.tracks.size()), true);
                else enqueue(r.tracks, false);
            });
            return true;
        }
        if (r.kind == TRACK && r.queueIndex >= 0) {
            String[] items = r.track == null ? new String[]{Tr.s("Quitar de la lista", "Remove from playlist")}
                    : new String[]{Tr.s("Quitar de la lista", "Remove from playlist"), Tr.s("Más de ", "More from ") + r.track.artist};
            dialog(r.title, items, w -> {
                if (w == 1) showArtist(r.track.artist);
                else if (ctl != null) ctl.removeMediaItem(r.queueIndex);
            });
            return true;
        }
        if (r.kind == TRACK && r.track != null) {
            List<Track> one = Collections.singletonList(r.track);
            boolean fav = Library.isFavorite(this, r.track.uri);
            dialog(r.title, new String[]{Tr.s("Reproducir a continuación", "Play next"), Tr.s("Añadir a la lista", "Add to playlist"),
                            fav ? Tr.s("Quitar de favoritos", "Remove from favorites") : Tr.s("Agregar a favoritos", "Add to favorites"), Tr.s("Más de ", "More from ") + r.track.artist},
                    w -> {
                        if (w == 3) showArtist(r.track.artist);
                        else if (w == 2) Library.toggleFavorite(this, r.track.uri);
                        else enqueue(one, w == 0);
                    });
            return true;
        }
        return false;
    }

    // ------------------------------------------------------------------ favoritos y A/B

    private ImageView heart;
    private TextView abButton;
    private List<Track> shownLibrary; // la carga con la que se armó la pantalla

    /** Entró o salió música por fuera de la app: se actualiza lo que se ve sin mover la lista. */
    private final Runnable libChanged = new Runnable() {
        @Override
        public void run() {
            if (listTouched) { // no cambiarle las filas debajo del dedo
                listView.removeCallbacks(this);
                listView.postDelayed(this, 700);
                return;
            }
            if (shownLibrary == Library.all()) return; // ya está al día
            shownLibrary = Library.all();
            if (groupTracks != null) {
                List<Track> l = new ArrayList<>();
                for (Track t : groupTracks) if (Library.get(t.uri) != null) l.add(Library.get(t.uri));
                groupTracks = l.isEmpty() ? null : l;
                if (l.isEmpty()) group = null;
            }
            refreshInPlace();
            if (searchResult != null || searchRunning != null) { // buscar de nuevo; mientras, queda lo anterior
                boolean keep = searchResult != null && searchResult.query.equals(query);
                searchRunning = null;
                startSearch(query, keep);
            }
        }
    };

    private static String rowKey(Row r) {
        return r.kind + "|" + (r.track != null ? r.track.uri : r.mediaId != null ? r.mediaId : r.title) + "|" + r.queueIndex;
    }

    /** refresh() dejando a la vista las mismas filas, en el mismo lugar. */
    private void refreshInPlace() {
        List<Row> old = adapter.rows;
        int first = listView.getFirstVisiblePosition(), n = listView.getChildCount();
        int[] tops = new int[n];
        for (int i = 0; i < n; i++) tops[i] = listView.getChildAt(i).getTop() - listView.getListPaddingTop();
        refresh();
        Map<String, Integer> pos = new java.util.HashMap<>();
        for (int i = 0; i < adapter.rows.size(); i++) pos.put(rowKey(adapter.rows.get(i)), i);
        for (int i = 0; i < n && first + i < old.size(); i++) {
            Integer p = pos.get(rowKey(old.get(first + i)));
            if (p == null) continue; // esa fila ya no está: se toma la siguiente como referencia
            listView.setSelectionFromTop(p, tops[i]);
            return;
        }
    }

    private final Runnable favChanged = () -> {
        updateHeart();
        if ("favoritos".equals(tab)) refresh();
        else adapter.notifyDataSetChanged();
    };

    @androidx.annotation.Nullable
    private String currentUri() {
        MediaItem mi = ctl == null ? null : ctl.getCurrentMediaItem();
        return mi == null ? null : mi.mediaId;
    }

    private void onHeart() {
        String uri = currentUri();
        if (uri == null) {
            Toast.makeText(this, Tr.s("No hay ninguna canción sonando", "No song is playing"), Toast.LENGTH_SHORT).show();
            return;
        }
        boolean on = Library.toggleFavorite(this, uri);
        heart.performHapticFeedback(android.view.HapticFeedbackConstants.CONFIRM);
        skinView.showStatus(on ? Tr.s("Agregada a favoritos", "Added to favorites") : Tr.s("Quitada de favoritos", "Removed from favorites"));
    }

    private void updateHeart() {
        if (heart == null || skin == null) return;
        String uri = currentUri();
        boolean on = uri != null && Library.isFavorite(this, uri);
        heart.setImageResource(on ? R.drawable.ic_heart : R.drawable.ic_heart_outline);
        // mismo color que la lupa (verde en el skin base): relleno o vacío ya dice si es favorita
        heart.setImageTintList(ColorStateList.valueOf(skin.normal));
        heart.setAlpha(uri == null ? 0.45f : 1f);
    }

    private void onAbPress() {
        PlaybackService s = PlaybackService.instance;
        if (s == null || currentUri() == null) {
            Toast.makeText(this, Tr.s("Primero reproduce una canción", "Play a song first"), Toast.LENGTH_SHORT).show();
            return;
        }
        int st = s.abPress();
        abButton.performHapticFeedback(android.view.HapticFeedbackConstants.CONFIRM);
        if (st == -1) skinView.showStatus(Tr.s("A-B: el final debe ir después de A", "A-B: end must be after A"));
        else if (st == 1) skinView.showStatus(Tr.s("A-B: inicio ", "A-B: start ") + Track.time(s.abStart()));
        else if (st == 2) skinView.showStatus("A-B: " + Track.time(s.abStart()) + Tr.s(" a ", " to ") + Track.time(s.abEnd()) + Tr.s(", repitiendo", ", repeating"));
        else skinView.showStatus(Tr.s("A-B: borrado", "A-B: cleared"));
        updateAb();
    }

    private void updateAb() {
        if (abButton == null || skin == null) return;
        PlaybackService s = PlaybackService.instance;
        int st = s == null ? 0 : s.abState();
        abButton.setText(st == 0 ? "A/B" : st == 1 ? "A-…" : "A-B");
        abButton.setTextColor(st == 0 ? skin.normal : skin.current);
        abButton.setBackgroundColor(st == 2 ? skin.selectedBg : st == 1 ? blend(skin.selectedBg, skin.normalBg, 0.5f) : Color.TRANSPARENT);
    }

    private interface Choice { void on(int which); }

    private void dialog(String title, String[] items, Choice c) {
        new AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                .setTitle(title)
                .setItems(items, (d, w) -> c.on(w))
                .show();
    }

    // ------------------------------------------------------------------ reproducción

    private static MediaItem toItem(Track t) {
        return PlaybackService.toItem(t);
    }

    private void play(List<Track> tracks, int start, boolean shuffle) {
        if (ctl == null || tracks == null || tracks.isEmpty()) return;
        List<MediaItem> items = new ArrayList<>(tracks.size());
        for (Track t : tracks) items.add(toItem(t));
        userAway = false; // eligió qué sonar: la lista va a esa canción aunque la hubiera movido a mano
        if (shuffle) ctl.setShuffleModeEnabled(true);
        ctl.setMediaItems(items, start, C.TIME_UNSET);
        ctl.prepare();
        ctl.play();
    }

    private void enqueue(List<Track> tracks, boolean next) {
        if (ctl == null) return;
        List<MediaItem> items = new ArrayList<>();
        for (Track t : tracks) items.add(toItem(t));
        boolean empty = ctl.getMediaItemCount() == 0;
        if (next && !empty) ctl.addMediaItems(ctl.getCurrentMediaItemIndex() + 1, items);
        else ctl.addMediaItems(items);
        if (empty) {
            ctl.prepare();
            ctl.play();
        }
        Toast.makeText(this, next ? Tr.s("Sonará a continuación", "Playing next") : Tr.s("Añadido a la lista", "Added to playlist"), Toast.LENGTH_SHORT).show();
    }

    // ------------------------------------------------------------------ SkinView.Host

    @Override
    public void onMenu() {
        boolean stop = PlaybackService.stopOnClose(this);
        dialog("DurAmp", new String[]{Tr.s("Elegir carpeta de música", "Choose music folder"), Tr.s("Actualizar biblioteca", "Update library"), "Skins…",
                Tr.s("Detener al cerrar la app: ", "Stop when the app is closed: ") + (stop ? Tr.s("sí", "yes") : Tr.s("no", "no")), Tr.s("Acerca de", "About")}, w -> {
            if (w == 0) pickFolder();
            else if (w == 1) updateLibrary();
            else if (w == 2) chooseSkin();
            else if (w == 3) {
                Library.prefs(this).edit().putBoolean("stopOnClose", !stop).apply();
                Toast.makeText(this, stop ? Tr.s("Al cerrar la app la música sigue sonando", "Music keeps playing when you close the app")
                        : Tr.s("Al cerrar la app se detiene la música (salvo en el auto)", "Music stops when you close the app (except in the car)"), Toast.LENGTH_LONG).show();
            } else about();
        });
    }

    @Override
    public void onTogglePlaylist() {
        if (tab.equals("lista")) selectTab(Library.prefs(this).getString("lastTab", "artistas"));
        else {
            Library.prefs(this).edit().putString("lastTab", tab).apply();
            selectTab("lista");
        }
        skinView.invalidate();
    }

    @Override
    public boolean isPlaylistShown() {
        return "lista".equals(tab);
    }

    @Override
    public void onEqualizer() {
        // EQ encendido → ventana del ecualizador; apagado → carátula y letra
        setPanel("eq".equals(panel) ? "lyrics" : "eq");
    }

    @Override
    public boolean isEqShown() {
        return "eq".equals(panel);
    }

    private void setPanel(String p) {
        panel = p;
        eqView.setVisibility("eq".equals(p) ? View.VISIBLE : View.GONE);
        lyricsView.setVisibility("lyrics".equals(p) ? View.VISIBLE : View.GONE);
        analyzerView.setVisibility("analyzer".equals(p) ? View.VISIBLE : View.GONE);
        analyzerView.update();
        // el analizador es un modo oculto: al volver a abrir la app se ve la carátula y letra
        Library.prefs(this).edit().putString("panel", "analyzer".equals(p) ? "lyrics" : p).remove("eq_shown").apply();
        skinView.invalidate();
    }

    @Override
    public void onAnalyzer() {
        // modo oculto: mantener presionado el visualizador cambia carátula y letra ↔ analizador
        setPanel("analyzer".equals(panel) ? "lyrics" : "analyzer");
    }

    @Override
    public void onLyricsClose() {
        setPanel("none");
    }

    @Override
    public void onBalanceChanged() {
        EqProcessor.save(this);
    }

    // ------------------------------------------------------------------ EqView.Host

    @Override
    public void onEqClose() {
        setPanel("lyrics");
    }

    @Override
    public void onEqChanged() {
        EqProcessor.save(this);
        eqView.invalidate();
    }

    // Valores en dB (60 Hz … 16 kHz), aproximados a los del reproductor clásico
    private static String[] presetNames() {
        return Tr.s("Plano|Bajos|Bajos y agudos|Agudos|Clásica|Club|Dance|Fiesta|Pop|Reggae|Rock|Ska|Suave|Techno",
                "Flat|Bass|Bass and treble|Treble|Classical|Club|Dance|Party|Pop|Reggae|Rock|Ska|Soft|Techno").split("\\|");
    }
    private static final float[][] PRESETS = {
            {0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
            {9.6f, 9.6f, 9.6f, 5.6f, 1.6f, -4, -8, -10.4f, -11.2f, -11.2f},
            {7.2f, 5.6f, 0, -7.2f, -4.8f, 1.6f, 8, 11.2f, 12, 12},
            {-9.6f, -9.6f, -9.6f, -4, 2.4f, 11.2f, 12, 12, 12, 12},
            {0, 0, 0, 0, 0, 0, -7.2f, -7.2f, -7.2f, -9.6f},
            {0, 0, 8, 5.6f, 5.6f, 5.6f, 3.2f, 0, 0, 0},
            {9.6f, 7.2f, 2.4f, 0, 0, -5.6f, -7.2f, -7.2f, 0, 0},
            {7.2f, 7.2f, 0, 0, 0, 0, 0, 0, 7.2f, 7.2f},
            {-1.6f, 4.8f, 7.2f, 8, 5.6f, 0, -2.4f, -2.4f, -1.6f, -1.6f},
            {0, 0, 0, -5.6f, 0, 6.4f, 6.4f, 0, 0, 0},
            {8, 4.8f, -5.6f, -8, -3.2f, 4, 8.8f, 11.2f, 11.2f, 11.2f},
            {-2.4f, -4.8f, -4, 0, 4, 5.6f, 8.8f, 9.6f, 11.2f, 9.6f},
            {4.8f, 1.6f, 0, -2.4f, 0, 4, 8, 9.6f, 11.2f, 12},
            {8, 5.6f, 0, -5.6f, -4.8f, 0, 8, 9.6f, 9.6f, 8.8f}};

    @Override
    public void onEqPresets() {
        String[] presets = presetNames();
        String[] items = new String[presets.length + 1];
        System.arraycopy(presets, 0, items, 0, presets.length);
        items[presets.length] = Tr.s("Ecualizador del sistema…", "System equalizer…");
        dialog("Presets", items, w -> {
            if (w == presets.length) {
                onSystemEqualizer();
                return;
            }
            System.arraycopy(PRESETS[w], 0, EqProcessor.gains, 0, 10);
            EqProcessor.preamp = 0;
            EqProcessor.enabled = true;
            EqProcessor.changed();
            onEqChanged();
        });
    }

    @Override
    public void onSystemEqualizer() {
        Intent i = new Intent(AudioEffect.ACTION_DISPLAY_AUDIO_EFFECT_CONTROL_PANEL)
                .putExtra(AudioEffect.EXTRA_PACKAGE_NAME, getPackageName())
                .putExtra(AudioEffect.EXTRA_CONTENT_TYPE, AudioEffect.CONTENT_TYPE_MUSIC);
        if (PlaybackService.audioSessionId != C.AUDIO_SESSION_ID_UNSET)
            i.putExtra(AudioEffect.EXTRA_AUDIO_SESSION, PlaybackService.audioSessionId);
        try {
            startActivityForResult(i, 99);
        } catch (ActivityNotFoundException | SecurityException e) {
            // No hay, o la ROM no deja abrirlo desde otras apps (p. ej. el Dolby de RisingOS)
            Toast.makeText(this, Tr.s("No se pudo abrir el ecualizador del sistema; usa el de la app", "Couldn't open the system equalizer; use the app's own"), Toast.LENGTH_SHORT).show();
        }
    }

    @Override
    public void onVisModeChanged(int mode) {
        Library.prefs(this).edit().putInt("vis", mode).apply();
        Toast.makeText(this, mode == Vis.SPECTRUM ? Tr.s("Visualizador: espectro", "Visualizer: spectrum")
                : mode == Vis.SCOPE ? Tr.s("Visualizador: osciloscopio", "Visualizer: oscilloscope") : Tr.s("Visualizador apagado", "Visualizer off"), Toast.LENGTH_SHORT).show();
    }

    @Override
    public void onMinimize() {
        moveTaskToBack(true);
    }

    @Override
    public void onClose() {
        if (ctl != null) {
            ctl.stop();
            ctl.clearMediaItems();
        }
        finishAndRemoveTask();
    }

    private String versionName() {
        try {
            return getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
        } catch (Exception e) {
            return "?";
        }
    }

    private long versionCode() {
        try {
            return getPackageManager().getPackageInfo(getPackageName(), 0).getLongVersionCode();
        } catch (Exception e) {
            return 0;
        }
    }

    private void about() {
        new AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                .setTitle("DurAmp Pixel Player " + versionName())
                .setMessage(Tr.s("Reproductor de música con skins clásicos (.wsz).\n", "Pixel-style music player with classic skins (.wsz).\n")
                        + Tr.s("Por Juanito Durán · versión ", "By Juanito Durán · version ") + versionName() + " (" + versionCode() + ")\n\n"
                        + Tr.s("Carpeta: ", "Folder: ") + (Library.root(this) == null ? Tr.s("(ninguna)", "(none)") : Library.root(this))
                        + Tr.s("\nPistas: ", "\nTracks: ") + Library.all().size()
                        + "\nSkin: " + skin.name
                        + Tr.s("\n\nToca el tiempo para ver lo que falta y el visor para cambiar el visualizador. EJECT abre este menú y PL la lista.", "\n\nTap the time to see what's left, and the display to change the visualizer. EJECT opens this menu and PL the playlist.")
                        + Tr.s("\n\nAnalizador de espectro: port de Seven Phases Spectrum Analyzer 1.09, ", "\n\nSpectrum analyzer: port of Seven Phases Spectrum Analyzer 1.09, ")
                        + Tr.s("Copyright (c) 2008-2015 Max Mikhailov, licencia MIT.", "Copyright (c) 2008-2015 Max Mikhailov, MIT License."))
                .setPositiveButton(Tr.s("Aceptar", "OK"), null)
                .show();
    }

    // ------------------------------------------------------------------ botones del marco de la lista

    @Override
    public void onPlaylistButton(String id) {
        switch (id) {
            case "add": addMenu(); break;
            case "rem": removeMenu(); break;
            case "sel": showCurrent(); break;
            case "misc": miscMenu(); break;
            case "list": onMenu(); break;
            default: skinView.action(id); break;
        }
    }

    private void addMenu() {
        if (!Library.isLoaded() || Library.all().isEmpty()) {
            pickFolder();
            return;
        }
        dialog(Tr.s("Añadir a la lista", "Add to playlist"), new String[]{Tr.s("Una carpeta…", "A folder…"), Tr.s("Un artista…", "An artist…"), Tr.s("Un género…", "A genre…"), Tr.s("Toda la biblioteca", "Whole library")}, w -> {
            if (w == 3) {
                enqueue(Library.all(), false);
                return;
            }
            int kind = w == 0 ? Library.FOLDER : w == 1 ? Library.ARTIST : Library.GENRE;
            Map<String, List<Track>> groups = Library.group(this, kind);
            String[] names = groups.keySet().toArray(new String[0]);
            dialog(w == 0 ? tabName("carpetas") : w == 1 ? tabName("artistas") : tabName("generos"), names,
                    k -> enqueue(groups.get(names[k]), false));
        });
    }

    private void removeMenu() {
        if (ctl == null || ctl.getMediaItemCount() == 0) return;
        dialog(Tr.s("Quitar", "Remove"), new String[]{Tr.s("Quitar la canción actual", "Remove the current song"), Tr.s("Dejar solo la canción actual", "Keep only the current song"), Tr.s("Vaciar la lista", "Clear the playlist")}, w -> {
            int cur = ctl.getCurrentMediaItemIndex();
            if (w == 0) {
                ctl.removeMediaItem(cur);
            } else if (w == 1) {
                if (cur + 1 < ctl.getMediaItemCount()) ctl.removeMediaItems(cur + 1, ctl.getMediaItemCount());
                if (cur > 0) ctl.removeMediaItems(0, cur);
            } else {
                ctl.stop();
                ctl.clearMediaItems();
            }
        });
    }

    private void showCurrent() {
        if (ctl == null || ctl.getMediaItemCount() == 0) return;
        if (!tab.equals("lista")) {
            Library.prefs(this).edit().putString("lastTab", tab).apply();
            selectTab("lista");
        }
        int target = Math.max(0, ctl.getCurrentMediaItemIndex() - 2);
        listView.post(() -> listView.setSelection(target));
    }

    private void miscMenu() {
        if (ctl == null || ctl.getMediaItemCount() < 2) return;
        dialog(Tr.s("Ordenar la lista", "Sort the playlist"), new String[]{Tr.s("Por título", "By title"), Tr.s("Por artista", "By artist"), Tr.s("Por carpeta y archivo", "By folder and file"),
                Tr.s("Invertir el orden", "Reverse the order"), Tr.s("Mezclar", "Randomize")}, w -> {
            Comparator<MediaItem> cmp = null;
            if (w == 0) cmp = (a, b) -> Library.COLLATOR.compare(titleOf(a), titleOf(b));
            else if (w == 1) cmp = (a, b) -> {
                int r = Library.COLLATOR.compare(artistOf(a), artistOf(b));
                return r != 0 ? r : Library.COLLATOR.compare(titleOf(a), titleOf(b));
            };
            else if (w == 2) cmp = (a, b) -> Library.COLLATOR.compare(pathOf(a), pathOf(b));
            reorder(cmp, w == 3, w == 4);
        });
    }

    private static String titleOf(MediaItem m) {
        Track t = Library.get(m.mediaId);
        if (t != null) return t.title;
        return m.mediaMetadata.title == null ? "" : m.mediaMetadata.title.toString();
    }

    private static String artistOf(MediaItem m) {
        Track t = Library.get(m.mediaId);
        if (t != null) return t.artist;
        return m.mediaMetadata.artist == null ? "" : m.mediaMetadata.artist.toString();
    }

    private static String pathOf(MediaItem m) {
        Track t = Library.get(m.mediaId);
        return t != null ? t.path : m.mediaId;
    }

    /** Reordena la lista sin cortar la canción que suena. */
    private void reorder(Comparator<MediaItem> cmp, boolean reverse, boolean shuffle) {
        int n = ctl.getMediaItemCount(), cur = ctl.getCurrentMediaItemIndex();
        List<int[]> order = new ArrayList<>();
        List<MediaItem> items = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            items.add(ctl.getMediaItemAt(i));
            order.add(new int[]{i});
        }
        if (cmp != null) {
            final Comparator<MediaItem> c = cmp;
            Collections.sort(order, (a, b) -> c.compare(items.get(a[0]), items.get(b[0])));
        } else if (reverse) {
            Collections.reverse(order);
        } else if (shuffle) {
            Collections.shuffle(order);
        }
        List<MediaItem> sorted = new ArrayList<>(n);
        int newCur = 0;
        for (int i = 0; i < n; i++) {
            int[] o = order.get(i);
            if (o[0] == cur) newCur = i;
            sorted.add(items.get(o[0]));
        }
        long pos = ctl.getCurrentPosition();
        boolean idle = ctl.getPlaybackState() == Player.STATE_IDLE;
        ctl.setMediaItems(sorted, newCur, pos);
        if (!idle) ctl.prepare();
    }

    // ------------------------------------------------------------------ carpeta de música

    private void pickFolder() {
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
        try {
            startActivityForResult(i, REQ_FOLDER);
        } catch (ActivityNotFoundException e) {
            Toast.makeText(this, Tr.s("No se pudo abrir el selector de carpetas", "Couldn't open the folder picker"), Toast.LENGTH_LONG).show();
        }
    }

    /** "primary:Music/Rock" → /storage/emulated/0/Music/Rock ; "1A2B-3C4D:Musica" → /storage/1A2B-3C4D/Musica */
    private static String treeToPath(Uri tree) {
        String docId = DocumentsContract.getTreeDocumentId(tree);
        int colon = docId.indexOf(':');
        String vol = colon >= 0 ? docId.substring(0, colon) : docId;
        String rel = colon >= 0 ? docId.substring(colon + 1) : "";
        String base = "primary".equalsIgnoreCase(vol)
                ? Environment.getExternalStorageDirectory().getPath()
                : "/storage/" + vol;
        while (rel.endsWith("/")) rel = rel.substring(0, rel.length() - 1);
        return rel.isEmpty() ? base : base + "/" + rel;
    }

    /** "Actualizar biblioteca": Android revisa la carpeta en el disco y luego se relee. */
    private void updateLibrary() {
        String root = Library.root(this);
        if (root == null || !hasAudioPermission()) {
            reloadLibrary(true);
            return;
        }
        Toast.makeText(this, Tr.s("Buscando cambios…", "Looking for changes…"), Toast.LENGTH_SHORT).show();
        Library.rescan(this, root, () -> {
            if (!isDestroyed()) reloadLibrary(true);
        });
    }

    /** @param announce mostrar cuántas pistas hay (solo si la persona lo pidió). */
    private void reloadLibrary(boolean announce) {
        if (!hasAudioPermission()) {
            requestAudioPermission();
            return;
        }
        Library.reload(this, () -> {
            libChanged.run();
            if (announce && Library.root(this) != null)
                Toast.makeText(this, Library.all().size() + Tr.s(" pistas en la biblioteca", " tracks in the library"), Toast.LENGTH_SHORT).show();
        });
        refresh();
    }

    // ------------------------------------------------------------------ skins

    private File skinDir() {
        File d = new File(getFilesDir(), "skins");
        //noinspection ResultOfMethodCallIgnored
        d.mkdirs();
        return d;
    }

    /** Skins que vienen con la app (assets/skins): se copian junto a las importadas y no se borran. */
    private final java.util.Set<String> bundledSkins = new java.util.HashSet<>();

    private void installBundledSkins() {
        android.content.SharedPreferences p = Library.prefs(this);
        java.util.Set<String> ours = new java.util.HashSet<>(p.getStringSet("bundledSkins", new java.util.HashSet<>()));
        boolean updated = p.getInt("bundledVersion", 0) != versionCode();
        try {
            String[] names = getAssets().list("skins");
            if (names == null) return;
            // las que traía una versión anterior con otro nombre se cambian por la actual
            for (String old : new ArrayList<>(ours)) {
                if (java.util.Arrays.asList(names).contains(old)) continue;
                new File(skinDir(), old).delete();
                ours.remove(old);
                if (old.equals(p.getString("skin", null))) {
                    String now = DEFAULT_SKIN;
                    for (String n : names) if (n.equalsIgnoreCase(old)) now = n;
                    p.edit().putString("skin", now).apply();
                }
            }
            for (String n : names) {
                File out = new File(skinDir(), n);
                // si la persona ya tenía una suya con ese nombre, se respeta
                if (out.exists() && !(updated && ours.contains(n))) {
                    if (ours.contains(n)) bundledSkins.add(n);
                    continue;
                }
                File tmp = new File(getCacheDir(), "incluida.wsz");
                try (InputStream in = getAssets().open("skins/" + n); OutputStream os = new FileOutputStream(tmp)) {
                    byte[] buf = new byte[16384];
                    int k;
                    while ((k = in.read(buf)) > 0) os.write(buf, 0, k);
                }
                if (tmp.renameTo(out)) {
                    ours.add(n);
                    bundledSkins.add(n);
                }
            }
            p.edit().putStringSet("bundledSkins", ours).putInt("bundledVersion", (int) versionCode()).apply();
        } catch (java.io.IOException ignored) {
            // quedan las que haya; se intenta de nuevo al abrir
        }
    }

    /** La skin con la que arranca una instalación nueva. */
    private static final String DEFAULT_SKIN = "DurAmp.wsz";

    /** Archivo de la skin elegida; "" = estilo sencillo, sin skin. */
    private String savedSkinFile() {
        return Library.prefs(this).getString("skin", DEFAULT_SKIN);
    }

    private Skin loadSavedSkin() {
        String name = savedSkinFile();
        if (name.isEmpty()) return Skin.builtIn(); // eligió el estilo sencillo
        for (String n : new String[]{name, DEFAULT_SKIN}) {
            try {
                return Skin.load(new File(skinDir(), n));
            } catch (Exception ignored) {
            }
        }
        return Skin.builtIn();
    }

    private void chooseSkin() {
        File[] files = skinDir().listFiles();
        List<String> names = new ArrayList<>();
        if (files != null) for (File f : files) names.add(f.getName());
        Collections.sort(names, Library.COLLATOR);
        List<String> items = new ArrayList<>();
        items.add(Tr.s("Importar skin (.wsz)…", "Import skin (.wsz)…"));
        items.add(skin.builtIn ? Tr.s("● Estilo sencillo", "● Plain style") : Tr.s("Estilo sencillo", "Plain style"));
        String current = savedSkinFile();
        for (String n : names) {
            String shown = n.replaceAll("(?i)\\.(wsz|zip)$", "");
            items.add(n.equals(current) && !skin.builtIn ? "● " + shown : shown);
        }
        if (!skin.builtIn && !bundledSkins.contains(current)) items.add(Tr.s("Borrar el skin actual", "Delete the current skin"));
        dialog("Skins", items.toArray(new String[0]), w -> {
            if (w == 0) {
                Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                i.addCategory(Intent.CATEGORY_OPENABLE);
                i.setType("*/*");
                startActivityForResult(i, REQ_SKIN);
            } else if (w == 1) {
                setSkin(Skin.builtIn(), "");
            } else if (w - 2 < names.size()) {
                String n = names.get(w - 2);
                try {
                    setSkin(Skin.load(new File(skinDir(), n)), n);
                } catch (Exception e) {
                    Toast.makeText(this, Tr.s("No se pudo cargar el skin", "Couldn't load the skin"), Toast.LENGTH_LONG).show();
                }
            } else {
                //noinspection ResultOfMethodCallIgnored
                new File(skinDir(), current).delete();
                Library.prefs(this).edit().putString("skin", DEFAULT_SKIN).apply();
                skin = loadSavedSkin();
                applySkin();
            }
        });
    }

    private void setSkin(Skin s, String file) {
        skin = s;
        Library.prefs(this).edit().putString("skin", file).apply();
        applySkin();
    }

    private static final int MAX_SKIN_BYTES = 30_000_000;

    /**
     * Copia el skin a la app (fuera del hilo principal) y solo lo guarda si es válido.
     * @param ask preguntar si quiere usarlo (vino de otra app); si no, se aplica directo.
     */
    private void importSkin(Uri uri, boolean ask) {
        new Thread(() -> {
            String name = skinFileName(uri);
            File tmp = new File(getCacheDir(), "importar-" + System.nanoTime() + ".wsz");
            int error = 0;
            Skin loaded = null;
            try (InputStream in = getContentResolver().openInputStream(uri); OutputStream os = new FileOutputStream(tmp)) {
                if (in == null) throw new java.io.IOException();
                byte[] buf = new byte[16384];
                int n, total = 0;
                while ((n = in.read(buf)) > 0) {
                    if ((total += n) > MAX_SKIN_BYTES) throw new java.io.IOException();
                    os.write(buf, 0, n);
                }
            } catch (Exception e) {
                error = 1;
            }
            if (error == 0) {
                try {
                    Skin.load(tmp);
                    File out = freeSkinFile(name, tmp);
                    if (!out.exists() && !tmp.renameTo(out)) throw new java.io.IOException();
                    name = out.getName();
                    loaded = Skin.load(out);
                } catch (Exception e) {
                    error = 2;
                }
            }
            //noinspection ResultOfMethodCallIgnored
            tmp.delete();
            final int err = error;
            final Skin sk = loaded;
            final String file = name;
            runOnUiThread(() -> {
                if (isFinishing() || isDestroyed()) return;
                if (err != 0) {
                    Toast.makeText(this, err == 1 ? Tr.s("No se pudo leer el archivo", "Couldn't read the file")
                            : Tr.s("No es un skin válido (.wsz)", "Not a valid skin (.wsz)"), Toast.LENGTH_LONG).show();
                } else if (ask) {
                    askUseSkin(sk, file);
                } else {
                    setSkin(sk, file);
                    Toast.makeText(this, "Skin \"" + sk.name + Tr.s("\" aplicado", "\" applied"), Toast.LENGTH_SHORT).show();
                }
            });
        }).start();
    }

    private String skinFileName(Uri uri) {
        String name = null;
        try (Cursor c = getContentResolver().query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst()) name = c.getString(0);
        } catch (Exception ignored) {
        }
        if (TextUtils.isEmpty(name)) name = uri.getLastPathSegment();
        if (TextUtils.isEmpty(name)) name = "skin";
        name = name.replaceAll("[/\\\\:*?\"<>|\\p{Cntrl}]", "_");
        String ext = name.matches("(?i).*\\.(wsz|zip)") ? name.substring(name.length() - 4) : ".wsz";
        String base = name.endsWith(ext) ? name.substring(0, name.length() - 4) : name;
        return (base.length() > 60 ? base.substring(0, 60) : base) + ext;
    }

    /** Dónde guardarlo: el mismo archivo si ya estaba, o "nombre (2)" si hay otro distinto con ese nombre. */
    private File freeSkinFile(String name, File content) throws java.io.IOException {
        byte[] data = java.nio.file.Files.readAllBytes(content.toPath());
        String base = name.substring(0, name.length() - 4), ext = name.substring(name.length() - 4);
        for (int i = 1; ; i++) {
            File f = new File(skinDir(), i == 1 ? name : base + " (" + i + ")" + ext);
            if (!f.exists() || (f.length() == data.length
                    && java.util.Arrays.equals(data, java.nio.file.Files.readAllBytes(f.toPath())))) return f;
        }
    }

    private AlertDialog skinQuestion;

    private void askUseSkin(Skin s, String file) {
        if (skinQuestion != null) skinQuestion.dismiss(); // abrió otro sin contestar: queda el último
        skinQuestion = new AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                .setTitle("Skin \"" + s.name + "\"")
                .setMessage(Tr.s("Se guardó en tus skins. ¿Quieres usarlo ahora?", "Saved to your skins. Use it now?"))
                .setPositiveButton(Tr.s("Usar", "Use"), (d, w) -> setSkin(s, file))
                .setNegativeButton(Tr.s("Ahora no", "Not now"), null)
                .show();
    }

    /** Abrieron un archivo .wsz desde otra app (archivos, descargas, WhatsApp…). */
    private void openSkinFrom(Intent i) {
        if (i == null || !Intent.ACTION_VIEW.equals(i.getAction()) || i.getData() == null
                || !"content".equals(i.getData().getScheme())
                || (i.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return;
        importSkin(i.getData(), true);
    }

    @Override
    protected void onNewIntent(Intent i) {
        super.onNewIntent(i);
        openSkinFrom(i);
    }

    @Override
    protected void onActivityResult(int req, int res, Intent data) {
        super.onActivityResult(req, res, data);
        if (res != RESULT_OK || data == null || data.getData() == null) return;
        if (req == REQ_FOLDER) {
            String path = treeToPath(data.getData());
            Library.setRoot(this, path);
            group = null;
            reloadLibrary(true);
        } else if (req == REQ_SKIN) {
            importSkin(data.getData(), false);
        }
    }

    // ------------------------------------------------------------------ permisos

    private String audioPermission() {
        return Build.VERSION.SDK_INT >= 33 ? Manifest.permission.READ_MEDIA_AUDIO
                : Manifest.permission.READ_EXTERNAL_STORAGE;
    }

    private boolean hasAudioPermission() {
        return checkSelfPermission(audioPermission()) == PackageManager.PERMISSION_GRANTED;
    }

    private void requestAudioPermission() {
        List<String> perms = new ArrayList<>();
        perms.add(audioPermission());
        if (Build.VERSION.SDK_INT >= 33) perms.add(Manifest.permission.POST_NOTIFICATIONS);
        requestPermissions(perms.toArray(new String[0]), REQ_PERM);
    }

    @Override
    public void onRequestPermissionsResult(int req, @NonNull String[] perms, @NonNull int[] results) {
        if (req != REQ_PERM) return;
        if (hasAudioPermission()) {
            if (Library.root(this) != null) reloadLibrary(false);
            else pickFolder();
        }
        refresh();
    }

    // ------------------------------------------------------------------ ATRÁS

    private void updateBack() {
        if (Build.VERSION.SDK_INT < 33) return;
        OnBackInvokedDispatcher d = getOnBackInvokedDispatcher();
        if (group != null && backCallback == null) {
            OnBackInvokedCallback cb = this::closeGroup;
            d.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, cb);
            backCallback = cb;
        } else if (group == null && backCallback != null) {
            d.unregisterOnBackInvokedCallback((OnBackInvokedCallback) backCallback);
            backCallback = null;
        }
    }

    @SuppressWarnings("deprecation")
    @Override
    public void onBackPressed() {
        if (group != null) closeGroup();
        else super.onBackPressed();
    }
}
