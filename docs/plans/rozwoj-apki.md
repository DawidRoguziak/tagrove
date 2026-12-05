# Rozwój apki

Lista pomysłów na dalszy rozwój Tagrove. To backlog, nie plan: każdy punkt wymaga jeszcze rozpoznania i decyzji.


## 2. Błąd: usunięcie taga przy aktywnym filtrze

Kiedy jest aktywny filtr i usuwam z medium tag, po którym filtruję, medium nie znika z wyników, a wyniki filtrowania się nie przebudowują. Oczekiwane: po zmianie tagów wyniki odświeżają się zgodnie z aktywnym filtrem.

Stan (2026-12-05, etap 0 planu tags-v2): nie odtworzony. Testy na prawdziwym rdzeniu i sesja `gpui:control` (lightbox, dock, okno listy tagów, 1500 mediów) pokazują, że wyniki się przebudowują. Naprawiony został błąd obok: gdy otwarte medium wypadło z wyników, strzałki w lightboxie przestawały działać. Jeśli błąd wróci, potrzebne są dokładne kroki.


Stan: lokalny build, AppImage i paczka natywna biorą ffmpeg/libmpv z dystrybucji, które mają `libdav1d`. Flatpak budował ffmpeg bez dekodera programowego AV1 (`--disable-autodetect`, bez dav1d), więc AV1 tam nie działało; teraz buduje dav1d i włącza `--enable-libdav1d`, a `check-runtime.sh` sprawdza, że dekoder jest. Nie sprawdzone jeszcze budową Flatpaka w Dockerze.

## 5. Lokalny model AI do pomocy w tagowaniu

Zbadać, czy da się dołączyć mały, open-source'owy model, który na żywo podpowiada tagi podczas tagowania (działający lokalnie, bez wysyłania mediów na zewnątrz).

## Tututorial na poczatek apki
