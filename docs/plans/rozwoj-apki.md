# Rozwój apki

Lista pomysłów na dalszy rozwój Tagrove. To backlog, nie plan: każdy punkt wymaga jeszcze rozpoznania i decyzji.

## 1. Grupowanie i rodziny tagów

- Grupowanie tagów (np. kategorie typu „osoby”, „miejsca”, „styl”).
- Rodziny tagów: relacje rodzic–dziecko, hierarchia.
- Wiązanie tagów (tagi powiązane, aliasy, tagi, które dodają się razem).
- Kolorowanie tagów (kolor na tag albo na grupę/rodzinę).

## 2. Błąd: usunięcie taga przy aktywnym filtrze

Kiedy jest aktywny filtr i usuwam z medium tag, po którym filtruję, medium nie znika z wyników, a wyniki filtrowania się nie przebudowują. Oczekiwane: po zmianie tagów wyniki odświeżają się zgodnie z aktywnym filtrem.

## 3. Miniatura dla taga

Możliwość przypisania do taga zdjęcia (miniaturki), które wyświetla się przy tagu na liście tagów.

## 4. Kodek AV1

Obsługa wideo AV1 (odtwarzanie, miniatury, probing przez ffmpeg/ffprobe).

Stan: lokalny build, AppImage i paczka natywna biorą ffmpeg/libmpv z dystrybucji, które mają `libdav1d`. Flatpak budował ffmpeg bez dekodera programowego AV1 (`--disable-autodetect`, bez dav1d), więc AV1 tam nie działało; teraz buduje dav1d i włącza `--enable-libdav1d`, a `check-runtime.sh` sprawdza, że dekoder jest. Nie sprawdzone jeszcze budową Flatpaka w Dockerze.

## 5. Lokalny model AI do pomocy w tagowaniu

Zbadać, czy da się dołączyć mały, open-source'owy model, który na żywo podpowiada tagi podczas tagowania (działający lokalnie, bez wysyłania mediów na zewnątrz).

## 6. Lepszy theme i UI/UX

Dopracowanie wyglądu (theme) oraz ogólnej użyteczności interfejsu.
