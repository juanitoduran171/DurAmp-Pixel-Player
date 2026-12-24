package com.skinplay;

/** Una canción de la biblioteca (datos de MediaStore). */
public final class Track {
    public final long id;
    public final String uri;
    public final String title;
    public final String artist;
    public final String album;
    public final long albumId;
    public final long durationMs;
    public final long dateAdded; // segundos
    public final int trackNo;
    public final String path;
    /** Carpeta relativa a la carpeta de música ("" = la raíz). */
    public final String folder;
    public String genre;

    // Textos para buscar (minúsculas, sin tildes), calculados una vez al cargar la biblioteca
    public String nArtist = "", nAlbum = "", nTitleArtist = "", nAlbumArtist = "";

    void prepareSearch() {
        nArtist = Library.norm(artist);
        nAlbum = Library.norm(album);
        nTitleArtist = Library.norm(title) + " " + nArtist;
        nAlbumArtist = nAlbum + " " + nArtist;
    }

    public Track(long id, String uri, String title, String artist, String album, long albumId,
                 long durationMs, long dateAdded, int trackNo, String path, String folder, String genre) {
        this.id = id;
        this.uri = uri;
        this.title = title;
        this.artist = artist;
        this.album = album;
        this.albumId = albumId;
        this.durationMs = durationMs;
        this.dateAdded = dateAdded;
        this.trackNo = trackNo;
        this.path = path;
        this.folder = folder;
        this.genre = genre;
    }

    /** Los mismos datos (para saber si la biblioteca cambió). */
    boolean same(Track o) {
        return o != null && id == o.id && albumId == o.albumId && durationMs == o.durationMs
                && dateAdded == o.dateAdded && trackNo == o.trackNo && uri.equals(o.uri) && path.equals(o.path)
                && title.equals(o.title) && artist.equals(o.artist) && album.equals(o.album)
                && java.util.Objects.equals(genre, o.genre);
    }

    public String fileName() {
        int i = path.lastIndexOf('/');
        return i >= 0 ? path.substring(i + 1) : path;
    }

    public static String time(long ms) {
        if (ms <= 0) return "";
        long s = ms / 1000, sec = s % 60; // sin String.format: se llama miles de veces al armar listas
        return (s / 60) + (sec < 10 ? ":0" : ":") + sec;
    }
}
