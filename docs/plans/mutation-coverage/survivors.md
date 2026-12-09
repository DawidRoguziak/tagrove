# Rejestr ocalałych mutantów

Mutanty, które przeżyły przebieg etapu i zostały uznane za **równoważne** albo **szum** (zasady 3 i 4 w [README](README.md)). Każdy wpis ma etap, miejsce, mutację w brzmieniu z `--list`, klasę i jedno zdanie uzasadnienia, żeby kolejny przebieg nie wymagał ponownej oceny. Numery linii odnoszą się do commitu etapu; po zmianie kodu wpis odnajduje się po mutacji i funkcji. Bez prywatnych ścieżek i danych.

Mutanty klas **test** i **błąd** tu nie trafiają: etap je zabija.

## R1. core: zapisy i zapytania SQL

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| R1 | `db/queries.rs:453` | `replace optimize -> anyhow::Result<()> with Ok(())` | szum | `PRAGMA optimize` odświeża tylko statystyki planera; żaden wynik ani stan widoczny dla wywołującego od tego nie zależy. |
| R1 | `db/mutations.rs:1170` | `replace += with *= in merge_asset_tags_bulk_in_tx` | równoważny | `processed` tej funkcji nie czyta żaden wywołujący: `merge_asset_tags_bulk_with_revision` go odrzuca, a `selection_service` czyta liczniki z `merge_tags_into_selection_in_tx`. |
| R1 | `db/mutations.rs:1171` | `replace += with *= in merge_asset_tags_bulk_in_tx` | równoważny | Jak wyżej, dla `updated`. |
| R1 | `db/scan_membership.rs:184` | `replace list_asset_fingerprints_for_root -> anyhow::Result<HashMap<String, ExistingAssetFingerprint>> with Ok(HashMap::new())` | równoważny | Funkcja nie ma żadnego wywołania w workspace (martwy kod); otwarte jako kandydat do usunięcia. |
| R1 | `db/query_sections.rs:76` | `replace % with / in SectionBuilder::month_of` | równoważny | Grudzień dostaje wtedy koniec `rrrr13`, a `month_start` liczy miesiąc 13 jako styczeń następnego roku, więc zakres pamięci podręcznej jest ten sam. |
| R1 | `db/query_sections.rs:76` | `replace % with + in SectionBuilder::month_of` | równoważny | Jak wyżej: warunek grudnia nigdy nie zachodzi, a `key + 1` daje ten sam koniec przez miesiąc 13. |
| R1 | `db/query_sections.rs:76` | `replace + with - in SectionBuilder::month_of` (w `key + 89`) | równoważny | Koniec grudnia wypada przed jego początkiem: zakres jest pusty, każdy wiersz liczy miesiąc od nowa, klucze bez zmian (tylko koszt). |
| R1 | `db/query_sections.rs:76` | `replace + with - in SectionBuilder::month_of` (w `key + 1`) | równoważny | Pusty zakres pamięci podręcznej jak wyżej; wynik bez zmian, tylko koszt. |
| R1 | `db/query_sections.rs:76` | `replace + with * in SectionBuilder::month_of` (w `key + 1`) | równoważny | `key * 1` daje koniec równy początkowi: pusty zakres, wynik bez zmian, tylko koszt. |

## R2. core: kopia zapasowa i eksport

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| R2 | `services/backup_service.rs:137` | `replace > with == in export_db_bundle` | szum | Próg `MAX_ARCHIVE_BYTES` (128 GiB) dla archiwum, które eksport właśnie zapisał; żaden test nie zapisze takiego archiwum. |
| R2 | `services/backup_service.rs:137` | `replace > with >= in export_db_bundle` | szum | Jak wyżej: granica 128 GiB zapisanego archiwum jest nieosiągalna w teście. |
| R2 | `services/backup_service.rs:519` | `delete ! in remove_abandoned_backup_temporaries` | szum | Decyduje tylko o tym, czy po usunięciu plików tymczasowych katalog profilu dostaje `fsync`; nic widocznego od tego nie zależy. |
| R2 | `services/backup_service.rs:928` | `delete ! in rewrite_staged_paths` | równoważny | Zasób bez przypisanego korzenia albo bez mapowania kończy się błędem wcześniej, a z mapowaniami każdy dostaje swoje korzenie, więc licznik zasobów bez korzeni jest zawsze 0. |
| R2 | `services/backup_service.rs:1046` | `replace match guard metadata.file_type().is_symlink() with true in validate_existing_path_within_root` | równoważny | Zwykły składnik ścieżki pod korzeniem po `canonicalize` nadal leży pod kanonicznym korzeniem; mutacja dodaje tylko koszt. |
| R2 | `services/backup_service.rs:1271` | `replace - with + in check_declared_central_directory` | szum | Przy odstępie poniżej 56 bajtów archiwum nadal odrzucają kontrole sygnatury, rozmiaru i pól rekordu ZIP64 albo odczyt poza końcem pliku; zmienia się tylko komunikat. |
| R2 | `services/backup_service.rs:1425` | `replace > with >= in validate_manifest` | równoważny | Różnica tylko dla wersji 2, którą łapie wcześniejsze ramię `BUNDLE_FORMAT_VERSION`. |
| R2 | `services/backup_service.rs:1486` | `delete match arm "media.db-shm" in extract_database_entries` | równoważny | Bez pliku `-shm` SQLite odbudowuje indeks WAL z pliku `-wal` w zapisywalnym katalogu inspekcji, więc inspekcja czyta te same wiersze. |
| R2 | `services/export_target.rs:140` | `replace match guard error.kind() == io::ErrorKind::NotFound with true in resolve_allowing_missing` | szum | Cel za innym błędem (pętla dowiązań, brak uprawnień) jest nadal odrzucany, jako wiszące dowiązanie albo przy tworzeniu folderu; zmienia się tylko komunikat. |
| R2 | `services/export_target.rs:194` | `replace && with \|\| in is_real_path_of_indexed_asset` | równoważny | Urządzenie i i-węzeł to tylko filtr wstępny; o wyniku decyduje porównanie ścieżek po `canonicalize`. |

## R3. core: serwisy zapytań, mutacji, CSV i pula

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| R3 | `services/asset_mutation_service.rs:107` | `replace match guard matches!( summary.status, DuplicateResolutionBatchStatus::RecoveryRequired ) with true in rename_asset` | równoważny | Pozycja dostaje `CleanupPending` tylko razem z `recovery_required`, więc partia ma wtedy zawsze status `RecoveryRequired`. |
| R3 | `services/asset_mutation_service.rs:434` | `replace match guard error.kind() == io::ErrorKind::NotFound with true in validate_and_prepare` | równoważny | Błąd `lstat` celu inny niż „brak” (np. za długa nazwa) powtarza się w `renameat2`, partia wraca do tego samego stanu po wycofaniu. |
| R3 | `services/asset_mutation_service.rs:563` | `replace match guard error.kind() == io::ErrorKind::NotFound with true in rollback_files` | szum | Różnica tylko przy błędzie `lstat` innym niż „brak” dla pliku w katalogu, którego oryginał da się odczytać; nieodtwarzalne na katalogu tymczasowym, a drugie sprawdzenie i tak zgłasza błąd. |
| R3 | `services/asset_mutation_service.rs:570` | `replace match guard metadata.file_type().is_file() with true in rollback_files` | szum | Wymaga podmiany oryginału na nie-plik między przeniesieniem a wycofaniem (zmiana współbieżna) bez szwu w kodzie; zajęty oryginał i tak blokuje `rename_no_replace`. |
| R3 | `services/asset_mutation_service.rs:650` | `replace \|\| with && in clear_restored_journal` | równoważny | Pozycje bez błędu wycofania mają już przywrócony oryginał i brak plików pośrednich (sprawdza to `rollback_files`), więc decyduje tylko usunięcie wiersza dziennika. |
| R3 | `services/asset_mutation_service.rs:651` | `replace \|\| with && in clear_restored_journal` | równoważny | Jak wyżej. |
| R3 | `services/asset_mutation_service.rs:743` | `replace match guard error.kind() == io::ErrorKind::NotFound with true in finish_committed_delete` | równoważny | Błąd `lstat` inny niż „brak” powtarza się w `remove_file`, więc wiersz dziennika zostaje w obu wersjach. |
| R3 | `services/asset_mutation_service.rs:776` | `replace staged_file_verifiably_absent -> bool with true` | równoważny | Wzajemne zabezpieczenie z `remove_file_and_sync_parent`: brak katalogu nadrzędnego kończy się błędem synchronizacji, więc wynik (zostaje wiersz, `CleanupPending`) jest ten sam. |
| R3 | `services/asset_mutation_service.rs:777` | `replace && with \|\| in staged_file_verifiably_absent` | równoważny | Jak wyżej. |
| R3 | `services/asset_mutation_service.rs:811` | `replace \|\| with && in validate_file_name` | równoważny | „.” i „..” odrzuca też reguła kropki na końcu nazwy; zmienia się tylko treść błędu. |
| R3 | `services/asset_mutation_service.rs:883` | `replace <impl std::fmt::Display for MoveError>::fmt -> std::fmt::Result with Ok(Default::default())` | szum | Tylko tekst komunikatu błędu. |
| R3 | `services/asset_mutation_service.rs:903` | `replace match guard error.kind() == io::ErrorKind::NotFound with true in remove_file_and_sync_parent` | równoważny | Plik, którego nie dało się usunąć, wykrywa potem `staged_file_verifiably_absent`; wynik ten sam (zostaje wiersz dziennika). |
| R3 | `services/asset_query_service.rs:21` | `replace * with +` | szum | Stała `MAX_RETAINED_ID_BYTES` (64 MiB); próg budżetu sprawdzają testy względem `max_id_bytes`. |
| R3 | `services/asset_query_service.rs:27` | `replace * with +` | szum | Stała `SESSION_TTL` (5 min); wygasanie sprawdzają testy względem samej stałej. |
| R3 | `services/asset_query_service.rs:393` | `replace += with *= in AssetQueryManager::resolve_selection` | równoważny | `covered` służy tylko do `Vec::with_capacity`. |
| R3 | `services/asset_query_service.rs:393` | `replace + with * in AssetQueryManager::resolve_selection` | równoważny | Jak wyżej. |
| R3 | `services/asset_query_service.rs:393` | `replace - with + in AssetQueryManager::resolve_selection` | równoważny | Jak wyżej. |
| R3 | `services/asset_query_service.rs:612` | `replace perf_log with ()` | szum | Diagnostyka pod `MEDIATAGGER_PERF`. |
| R3 | `services/csv_service.rs:27` | `replace * with + (trzy pozycje w `4 * 1024 * 1024 * 1024`)` | szum | Stała `MAX_CSV_FILE_BYTES`; granicę sprawdza test względem stałej. |
| R3 | `services/csv_service.rs:29` | `replace * with +` | szum | Stała `MAX_CSV_FIELD_BYTES`; granicę pola sprawdzają testy z limitem jako parametrem. |
| R3 | `services/csv_service.rs:126` | `delete - in import_tags_csv` | szum | `cache_size` bazy pośredniej (KiB albo strony): tylko wydajność. |
| R3 | `services/db_pool.rs:106` | `replace < with <= in DatabaseRuntime::checkout` | równoważny | Bez wolnego połączenia `checked_out == total`, a `checked_out < limit <= MAX_CONNECTIONS`, więc `total < MAX_CONNECTIONS` zawsze tam zachodzi. |
| R3 | `services/db_pool.rs:170` | `replace <impl std::fmt::Debug for OperationPermit>::fmt -> std::fmt::Result with Ok(Default::default())` | szum | Tylko `Debug`. |

## R4. core: schemat, katalog tagów, start i blokady

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| R4 | `app/bootstrap.rs:85` | `replace > with < in start_workers` | szum | Odmowa startu wymaga, by system odmówił utworzenia wątku; `start_workers` sam buduje harmonogram, więc test potrzebowałby szwu w kodzie produkcyjnym tylko dla tej gałęzi (koszt testu). |
| R4 | `app/instance_lock.rs:27` | `replace match guard error.kind() == fs2::lock_contended_error().kind() with true in InstanceLock::acquire` | szum | Różnica tylko przy błędzie `flock` innym niż zajęta blokada (EBADF, ENOLCK), nieodtwarzalnym na zwykłym pliku tymczasowym. |
| R4 | `app/instance_lock.rs:37` | `replace <impl Drop for InstanceLock>::drop with ()` | równoważny | Zwolnienie `File` zamyka deskryptor, co i tak zdejmuje blokadę `flock`. |
| R4 | `db/connections.rs:40` | `delete - in open_connection_untracked` | szum | Znak `cache_size` zmienia tylko jednostkę pamięci podręcznej stron (strony zamiast KiB); żaden wynik od tego nie zależy. |
| R4 | `db/connections.rs:53` | `replace \| with ^ in open_connection_read_only_untracked` | równoważny | `SQLITE_OPEN_READ_ONLY` i `SQLITE_OPEN_NO_MUTEX` to rozłączne bity; xor daje to samo co or. |
| R4 | `db/schema.rs:128` | `replace < with <= in init_schema` | równoważny | Przy wersji 1 ponawia idempotentne uzupełnienie v1 (tylko puste i pochodne wartości), a v3 i tak przelicza potem klucze. |
| R4 | `db/schema.rs:165` | `replace < with <= in init_schema` | równoważny | Przy wersji 2 ponawia `INSERT OR IGNORE` przynależności, które już istnieją, i zapisuje znowu 2; v3 i v4 idą jak wcześniej. |
| R4 | `db/schema.rs:172` | `replace < with <= in init_schema` | równoważny | Przy wersji 3 ponawia `migrate_canonical_keys_and_tags`, który zmienia tylko wiersze z innym kluczem (żadnych). |
| R4 | `db/schema.rs:180` | `replace > with >= in init_schema` | równoważny | `backfill_sort_keys` biegnie wtedy przy każdym starcie i przelicza klucze, które utrzymują wyzwalacze: ten sam wynik, tylko koszt. |
| R4 | `db/schema.rs:181` | `replace < with <= in init_schema` | równoważny | Jak wyżej, przy wersji 4. |
| R4 | `db/schema.rs:554` | `replace && with \|\| in has_unique_index (kol. 17)` | równoważny | Każde wywołanie z `tags`/`tag_categories` podaje `["name"]`, a żadne inne nie podaje `["name"]`. |
| R4 | `db/schema.rs:555` | `replace && with \|\| in has_unique_index (kol. 17)` | równoważny | Jak wyżej: `expected[0] == "name"` tylko dla `tags`/`tag_categories` z jedną kolumną. |
| R4 | `db/thumbnails.rs:259` | `replace > with < in thumbnail_cas_execute` | równoważny | Po wykonanym `UPDATE` ponowny odczyt znajduje równą ścieżkę i zgodną wersję, więc odpowiedź to nadal `Applied`. |
| R4 | `db/thumbnails.rs:275` | `replace match guard stored == expected with true in thumbnail_cas_execute` | równoważny | Zero zmienionych wierszy przy innej zapisanej ścieżce znaczy, że wersja się nie zgadza, więc zapytanie o wersję też daje `VersionMismatch`. |
| R4 | `db/tag_definitions.rs:50` | `replace * with +` | szum | Stała limitu `MAX_TAG_ICON_BYTES`; progi są testowane względem stałej (ikona na limicie i powyżej). |

## R5. core: skan, indeksowanie, nagłówki mediów

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| R5 | `media_header.rs:105` | `replace < with <= in webp_loop_count` | równoważny | Dla dokładnie 12 bajtów oryginał też zwraca `None`, bo `get(12..16)` nie ma pierwszego chunka. |
| R5 | `media_header.rs:183` | `replace < with <= in read_up_to` | równoważny | Przy pełnym buforze `read` dostaje pusty wycinek i zwraca `Ok(0)`, więc pętla kończy się z tym samym wynikiem. |
| R5 | `indexer.rs:63` | `replace > with == in ScanWarningLog::finish_root` | szum | Decyduje tylko o linii podsumowania na stderr; liczniki zeruje się zawsze. |
| R5 | `indexer.rs:63` | `replace > with < in ScanWarningLog::finish_root` | szum | Jak wyżej. |
| R5 | `indexer.rs:63` | `replace > with >= in ScanWarningLog::finish_root` | szum | Jak wyżej. |
| R5 | `services/scan_service.rs:29` | `replace + with -` (dwa miejsca) | szum | Pojemność kolejki wyników zmienia tylko backpressure wątków; żaden test nie ma tysięcy wyników w locie. |
| R5 | `services/scan_service.rs:29` | `replace + with *` (dwa miejsca) | szum | Jak wyżej. |
| R5 | `services/scan_service.rs:102` | `delete ! in ScanWriter<'a>::yield_to_user_writes` | szum | Licznik ustąpień czyta tylko linia `[perf]`; samo ustąpienie sprawdza test. |
| R5 | `services/scan_service.rs:103` | `replace += with *= in ScanWriter<'a>::yield_to_user_writes` | szum | Jak wyżej: `yields` służy tylko linii `[perf]`. |
| R5 | `services/scan_service.rs:290` | `replace >= with < in scan_roots_in_batches` | równoważny | Zmienia tylko wielkość partii wysyłanych do wątków skanu; zbiór zadań i wyniki są te same. |
| R5 | `services/scan_service.rs:391` | `replace + with - in scan_roots_in_batches` (`- changed_failed`) | równoważny | `changed_failed` jest zawsze 0 (patrz `accept_scan_result`). |
| R5 | `services/scan_service.rs:406` | `replace > with == in scan_roots_in_batches` | szum | Zmienia tylko stan dławienia rewizji po przycięciu; `finish` i tak podbija rewizję, a różnica wyszłaby tylko przy błędzie po ukończonym korzeniu, którego bez szwu nie da się wywołać. |
| R5 | `services/scan_service.rs:406` | `replace > with < in scan_roots_in_batches` | szum | Jak wyżej. |
| R5 | `services/scan_service.rs:406` | `replace > with >= in scan_roots_in_batches` | szum | Jak wyżej. |
| R5 | `services/scan_service.rs:424` | `replace + with - in scan_roots_in_batches` (`- changed_failed`) | równoważny | `changed_failed` jest zawsze 0, a liczba trafia tylko do komunikatu. |
| R5 | `services/scan_service.rs:424` | `replace + with * in scan_roots_in_batches` (`* changed_failed`) | szum | Liczba ostrzeżeń jest tylko w tekście komunikatu postępu. |
| R5 | `services/scan_service.rs:424` | `replace + with * in scan_roots_in_batches` (`traversal_errors * discovery_failures`) | szum | Jak wyżej. |
| R5 | `services/scan_service.rs:503` | `replace >= with < in dispatch_discovery_batch` | równoważny | Zmienia tylko to, czy niezmienione wiersze są dotykane w partii, czy na końcu korzenia; wiersze i liczniki są te same. |
| R5 | `services/scan_service.rs:580` | `replace += with -= in accept_scan_result` | równoważny | `IndexResult::failed` z wątku jest zawsze 0: `build_asset` zawodzi tylko dla ścieżki spoza UTF-8, a odkrywanie takie ścieżki pomija. |
| R5 | `services/scan_service.rs:580` | `replace += with *= in accept_scan_result` | równoważny | Jak wyżej. |
| R5 | `services/scan_service.rs:587` | `replace >= with < in accept_scan_result` | równoważny | Zmienia tylko wielkość transakcji zapisu (każda pozycja osobno); wiersze i dławienie rewizji są te same. |
| R5 | `services/scan_service.rs:594` | `replace resolve_scan_worker_count -> usize with 1` | szum | Jeden wątek skanu zamiast kilku: ten sam wynik, tylko dłużej. |

## R6. core: miniatury

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| R6 | `thumbs.rs:222` | `replace > with >= in decode_full` | równoważny | Przy szerokości równej żądaniu `thumbnail` zmniejsza do tych samych wymiarów, więc obraz wychodzi ten sam. |
| R6 | `thumbs.rs:222` | `replace > with >= in decode_full` | równoważny | Jak wyżej, dla wysokości. |
| R6 | `thumbs.rs:267` | `replace \|\| with && in top_biased_square_crop_rect` | równoważny | Z pierwszeństwem `&&` powstaje `w == 0 \|\| (h == 0 && h <= w)`, czyli `w == 0 \|\| h == 0`; `h <= w` daje proporcję ≤ 1 i i tak zwraca `None` przy progu 1,6. |
| R6 | `services/thumb_scheduler.rs:328` | `replace == with != in ThumbnailScheduler::enqueue_waiter` | równoważny | Przestawienie zadania w kolejce nie zmienia, które zadania da się uruchomić, a bezczynny wątek wziąłby uruchamialne zadanie już wcześniej, więc pobudka nic nie zmienia. |
| R6 | `services/thumb_scheduler.rs:522` | `replace > with >= in stronger_priority` | równoważny | Przy równej randze `a` i `b` to ten sam priorytet. |
| R6 | `services/thumb_scheduler.rs:633` | `replace && with \|\| in process_thumbnail_task` | równoważny | `create_video_thumb` zwraca `Ok` bez pliku tylko dla nieuruchamialnego ffmpeg (bez żadnego uruchomienia), a `Err` przy istniejącym pliku nie występuje; wynik jest ten sam. |
| R6 | `services/thumb_service.rs:532` | `replace > with >= in wait_next_render_result_with_stall` | równoważny | Różnica jednego tiku zegara przy limicie 180 s; równości czasu ciągłego nie da się zaobserwować. |
| R6 | `services/thumb_service.rs:1202` | `replace BulkRenderMode::start_message -> &'static str with ""` | szum | Tekst komunikatu postępu; klient pokazuje tekst z locale dobrany po fazie. |
| R6 | `services/thumb_service.rs:1202` | `replace BulkRenderMode::start_message -> &'static str with "xyzzy"` | szum | Jak wyżej. |
| R6 | `services/thumb_service.rs:1209` | `replace BulkRenderMode::done_message_prefix -> &'static str with ""` | szum | Jak wyżej, dla komunikatu końcowego. |
| R6 | `services/thumb_service.rs:1209` | `replace BulkRenderMode::done_message_prefix -> &'static str with "xyzzy"` | szum | Jak wyżej. |

## R7. core: przypadki użycia i drobne moduły

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| R7 | `models.rs:205` | `replace <impl std::fmt::Debug for TagIcon>::fmt -> std::fmt::Result with Ok(Default::default())` | szum | Tekst `Debug` (identyfikator, wersja i długość PNG zamiast bajtów); żaden wynik ani stan od niego nie zależy. |
| R7 | `usecases/assets.rs:228` | `replace > with >= in merge_asset_tags_bulk_service` | równoważny | Przepuszcza dodatkowo tylko identyfikator 0, a takiego zasobu nie ma (skan wstawia wiersze bez jawnego id); `merge_asset_tags_bulk_in_tx` pomija id bez wiersza. |
| R7 | `usecases/assets.rs:275` | `replace log_user_write_perf with ()` | szum | Pomiar `MEDIATAGGER_PERF=1` na stderr; nic poza logiem. |
| R7 | `usecases/assets.rs:348` | `replace > with >= in set_assets_media_group_bulk_service` | równoważny | Jak wyżej: id 0 nie istnieje, a `set_assets_media_group_bulk_in_tx` pomija id bez wiersza. |
| R7 | `usecases/tags.rs:240` | `replace \|\| with && in read_icon_source` | szum | Katalog, brakujący plik i FIFO odrzucają dalej `open` z `O_NONBLOCK` albo `metadata.is_file()` tym samym tekstem; różnica zostaje tylko dla pliku o nazwie z samych spacji w katalogu roboczym procesu, którego test nie powinien tworzyć (koszt testu). |
| R7 | `usecases/tags.rs:257` | `replace + with * in read_icon_source` | szum | `take(MAX)` zamiast `take(MAX + 1)` różni się tylko dla pliku, który urósł między `fstat` a odczytem (przycięty zamiast odrzuconego); wyścigu nie da się odtworzyć deterministycznie (koszt testu). |
| R7 | `usecases/tags.rs:314` | `replace > with == in encode_tag_icon` | szum | Próg `MAX_TAG_ICON_BYTES` (256 KiB) dla PNG 32×32 RGBA, który ma najwyżej kilka KiB; progu nie da się osiągnąć. |
| R7 | `usecases/tags.rs:314` | `replace > with >= in encode_tag_icon` | szum | Jak wyżej. |

## K1. client: port i wykonawcy

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K1 | `backend.rs:257` | `replace <impl Debug for ThumbnailResponder>::fmt -> std::fmt::Result with Ok(Default::default())` | szum | `Debug` służy tylko komunikatom asercji i logom; nic widocznego od niego nie zależy. |
| K1 | `backend/core_backend.rs:122` | `replace <impl std::fmt::Display for AttachError>::fmt -> std::fmt::Result with Ok(Default::default())` | szum | Tekst komunikatu błędu dołączenia rdzenia; wariant błędu, który decyduje o zachowaniu, zostaje ten sam. |
| K1 | `backend/core_backend.rs:790` | `replace < with == in publish_rendered` | równoważny | `PUBLISH_BATCH` tylko grupuje gotowe rendery w jedną transakcję; z jednym wynikiem na partię każdy jest tak samo publikowany i odpowiadany, zmienia się tylko liczba transakcji. |
| K1 | `backend/core_backend.rs:790` | `replace < with > in publish_rendered` | równoważny | Jak wyżej: partie po jednym wyniku. |
| K1 | `backend/core_backend.rs:790` | `replace < with <= in publish_rendered` | równoważny | Jak wyżej: partia do 65 zamiast 64 wyników, ten sam wynik dla każdego żądania. |
| K1 | `backend/core_backend.rs:1110` | `replace test_support::<impl Drop for HeldScanLock>::drop with ()` | szum | Kod pomocniczy testów: pola i tak się zwalniają (kanał zamyka się, wątek zwalnia blokadę), ginie tylko `join`, czyli wyścig z następnym wywołaniem testu, którego nie da się odtworzyć deterministycznie. |
| K1 | `runtime.rs:175` | `replace > with >= in next_tile_size_by_wheel` | równoważny | `delta_y == 0.0` wraca już w linii 171, więc porównanie nigdy nie widzi zera. |
| K1 | `thumbs.rs:294` | `replace \|\| with && in ThumbnailPipeline::accept` | równoważny | Token z `awaited` zawsze równa się `entry.token` (zastąpienie usuwa stary token), a token żądania wraca tylko jako `Reply`, token timera tylko jako `RetryDue`; gdy zgadza się token, zgadza się i faza. |
| K1 | `exec/thread.rs:79` | `replace <impl PartialEq for Timer>::eq -> bool with true` | równoważny | `BinaryHeap` porządkuje timery przez `PartialOrd`/`Ord`, nigdy przez `eq`; `PartialEq` istnieje tylko jako wymóg `Ord`. |
| K1 | `exec/thread.rs:79` | `replace <impl PartialEq for Timer>::eq -> bool with false` | równoważny | Jak wyżej. |
| K1 | `exec/thread.rs:79` | `replace && with \|\| in <impl PartialEq for Timer>::eq` | równoważny | Jak wyżej. |
| K1 | `exec/thread.rs:79` | `replace == with != in <impl PartialEq for Timer>::eq` (`due`) | równoważny | Jak wyżej. |
| K1 | `exec/thread.rs:79` | `replace == with != in <impl PartialEq for Timer>::eq` (`sequence`) | równoważny | Jak wyżej. |
| K1 | `exec/thread.rs:214` | `replace += with *= in <impl Executor for ThreadExecutor>::spawn_after` | szum | Numer kolejny rozstrzyga tylko timery o identycznym `Instant`; dwa wywołania `Instant::now()` z tym samym opóźnieniem nie dają w teście równych chwil, więc remisu nie da się wywołać deterministycznie (koszt testu). |
| K1 | `exec/thread.rs:243` | `replace match guard state.threads == 0 with true in Pool::spawn` | szum | Gałąź tylko dla nieudanego `thread::Builder::spawn`, którego nie da się wywołać w teście bez szwu w kodzie produkcyjnym (jak `start_workers` w R4). |
| K1 | `exec/thread.rs:243` | `replace match guard state.threads == 0 with false in Pool::spawn` | szum | Jak wyżej. |
| K1 | `exec/thread.rs:243` | `replace == with != in Pool::spawn` | szum | Jak wyżej. |
| K1 | `exec/thread.rs:268` | `replace && with \|\| in Pool::work` | równoważny | Dodaje tylko zbędne `notify_all` na `quiet`; `wait_until_quiet` po każdym przebudzeniu sprawdza warunek w pętli. |
| K1 | `exec/thread.rs:283` | `replace && with \|\| in Pool::work` | szum | Pracownik kończy się wtedy także po przebudzeniu, w którym zadanie wziął inny (tylko wcześniejsze wygaszenie, `spawn` nadrabia nowym wątkiem); zgubienie zadania wymaga zbiegu przebudzenia z końcem `KEEP_ALIVE`, którego nie da się odtworzyć deterministycznie. |

## K2. client: biblioteka

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K2 | `library/library_model.rs:510` | `replace += with *= in Library::complete_after_refresh` | równoważny | Licznik jest wspólny z `internal_ticket`, który zaraz po każdym `complete_after_refresh` dodaje 1, więc identyfikatory zakończeń dalej rosną i się nie powtarzają. |
| K2 | `library/page_cache.rs:286` | `replace - with + in PageCache::merge` | równoważny | `unwrap_or` jest nieosiągalne: chroniony zakres obejmuje najwyżej `MAX_CACHED_PAGES` różnych stron, a pętla działa tylko przy większej liczbie stron w `lru`, więc zawsze jest strona niechroniona. |
| K2 | `library/page_cache.rs:286` | `replace - with / in PageCache::merge` | równoważny | Jak wyżej. |
| K2 | `library/tag_state.rs:201` | `replace InactiveLru::clear with ()` | równoważny | Po `reset` `clock()` i `pin()` wyjmują każdy ponownie użyty zasób z listy, więc zostają tylko wpisy bez zegara, zawsze najstarsze; przycinanie zdejmuje najpierw je i żaden żywy rekord nie odchodzi wcześniej. |
| K2 | `library/tag_state.rs:425` | `replace \|\| with && in AssetTagState::publish_details` | równoważny | Zostaje odrzucenie przy niezgodnej generacji, a generacje są unikalne między zegarami i epokami (licznik nie wraca przy `reset`), więc prawdziwy token innego zasobu albo innej epoki zawsze ma inną generację; odróżnić to może tylko token sfałszowany przez prywatne pola. |
| K2 | `library/tag_style.rs:138:31` | `replace \| with ^ in pack` | równoważny | Kanały i stała alfa zajmują rozłączne bajty, więc `^` daje to samo co `\|`. |
| K2 | `library/tag_style.rs:138:59` | `replace \| with ^ in pack` | równoważny | Jak wyżej. |
| K2 | `library/tag_style.rs:138:86` | `replace \| with ^ in pack` | równoważny | Jak wyżej. |
| K2 | `library/vocabulary.rs:308` | `replace += with *= in KnownTags::reset` | równoważny | `reset` zabiera bieżący przebieg z jego tokenem, a następne odświeżenie samo podbija generację; po `reset` nie ma przebiegu, z którym wartość generacji byłaby porównana. |
| K2 | `library/mutations.rs:291` | `replace WriteRequest::operation -> &'static str with ""` | szum | Nazwa operacji trafia tylko do komunikatu `WorkerFailed` wykonawcy (etykieta diagnostyczna), nie do zachowania zapisu. |
| K2 | `library/mutations.rs:291` | `replace WriteRequest::operation -> &'static str with "xyzzy"` | szum | Jak wyżej. |
| K2 | `library/tag_state.rs:109` | `replace <impl Display for TagStateError>::fmt -> std::fmt::Result with Ok(Default::default())` | szum | Tekst komunikatu; o zachowaniu decyduje wariant błędu, który modele rozróżniają. |

## K3. client: wyszukiwanie

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K3 | `search/combobox.rs:299` | `replace && with \|\| in Combobox::sync` | równoważny | Różni się tylko, gdy obie listy są puste (różne `Arc`); blok ustawia wtedy `active` na `default_active()`, a taką wartość `active` ma już zawsze przy pustej liście: każda ścieżka, która opróżnia `shown`, ją przywraca, a klawisze bez pozycji nic nie zmieniają. |
| K3 | `search/combobox.rs:388` | `replace \|\| with && in Combobox::set_scope` | równoważny | Wczesny powrót to tylko skrót: bez filtra lista nie jest czytana, a ten sam filtr na tym samym `Arc` daje w `sync` to samo żądanie, więc dalsza ścieżka nie zmienia stanu ani nie wysyła efektu. |
| K3 | `search/combobox.rs:438` | `replace - with + in Combobox::key` | równoważny | `active` jest zawsze mniejsze od liczby pozycji, gdy są pokazane (`sync` przycina je przy każdej zmianie pozycji, a klawisze i wybór ustawiają tylko poprawne indeksy), więc `min(count - 1)` niczego nie przycina. |
| K3 | `search/combobox.rs:438` | `replace - with / in Combobox::key` | równoważny | Jak wyżej. |
| K3 | `search/combobox.rs:449` | `replace < with <= in Combobox::key` | równoważny | Jak wyżej: `active` nigdy nie równa się liczbie pozycji, więc filtr Enter przepuszcza te same indeksy. |
| K3 | `search/grammar.rs:220` | `replace \|\| with && in parse_filter_tags` | równoważny | Wynik błędny (`invalid`) i wynik operatora meta mają puste listy `include` i `exclude`, więc zwracają to samo co gałąź „nic”. |
| K3 | `search/matcher.rs:175` | `replace % with / in TagIndex::search` | szum | Flaga jest wtedy sprawdzana przy pierwszych 1024 tagach zamiast co 1024; klient i tak odrzuca odpowiedź anulowanego wyszukiwania (`is_cancelled` w `handle`), więc zostaje tylko koszt, a anulowania w połowie przebiegu nie da się zgrać w teście (koszt testu). |
| K3 | `search/matcher.rs:186` | `replace > with >= in TagIndex::search` | równoważny | Przy `len == limit` `select_nth_unstable_by` i `truncate` niczego nie usuwają, a `sort_by` i tak porządkuje wynik. |
| K3 | `search/matcher.rs:187` | `replace - with / in TagIndex::search` | równoważny | `select_nth_unstable_by(limit)` też stawia `limit` najlepszych przed pozycją `limit` (gałąź działa tylko przy `len > limit`), więc po `truncate` i `sort_by` wynik jest ten sam. |
| K3 | `search/matcher.rs:230` | `replace < with <= in Cell::better` | równoważny | Przy remisie obie komórki mają te same `errors` i `start`, a `Cell` ma tylko te pola, więc wybór jednej albo drugiej niczego nie zmienia. |
| K3 | `search/matcher.rs:279` | `replace + with * in Scratch::best_score` | równoważny | `start` wiersza 0 trafia tylko do pominięcia pierwszego znaku zapytania w wierszu 1, które ma co najmniej tyle błędów co podstawienie w tej kolumnie; z mutantem ma ten sam początek (`column`), a remis zostawia podstawienie, więc nigdy nie wygrywa. |
| K3 | `search/matcher.rs:303` | `replace < with <= in Scratch::best_score` | równoważny | Przy remisie nowy kandydat ma tę samą wartość wyniku. |
| K3 | `search/matcher.rs:317` | `replace \|\| with && in align` | równoważny | Puste zapytanie daje wynik `NaN` na każdym końcu i pustą ścieżkę (pętla nie rusza z wiersza 0), a pusty tag nie ma końców (`fold` zwraca `None`); oba dają pustą listę jak wczesny powrót. |
| K3 | `search/matcher.rs:329` | `replace + with * in align` | równoważny | Przy kroku wiersza `n` nachodzą na siebie tylko komórki `(r, n)` i `(r + 1, 0)`, a kolumnę 0 czyta wyłącznie kolumna 1, liczona przed kolumną `n` dla `n ≥ 2`; tag jednoznakowy pasuje tylko do jednoznakowego zapytania bez błędu, dla którego wynik jest ten sam. |
| K3 | `search/matcher.rs:348` | `replace - with + in align` | szum | Zmienia tylko `start` podstawienia w wierszu 1, czyli wybór między dopasowaniami o tej samej liczbie błędów; to, który z równie dobrych zestawów znaków jest podświetlony, to czysto wizualna wartość, widoczna tylko przy sztucznych remisach. |
| K3 | `search/matcher.rs:348` | `replace - with / in align` | szum | Jak wyżej. |
| K3 | `search/matcher.rs:355` | `replace - with / in align` | szum | Jak wyżej, dla `start` pominięcia znaku tagu (liczba błędów zostaje prawidłowa). |
| K3 | `search/matcher.rs:359` | `replace - with / in align` | szum | Jak wyżej, dla `start` pominięcia znaku zapytania (liczba błędów zostaje prawidłowa). |
| K3 | `search/matcher.rs:393` | `replace > with >= in align` | równoważny | Pętla idzie wtedy dalej po dojściu do kolumny 0, ale komórki kolumny 0 mają ruch 2 (pominięcie znaku zapytania), który tylko zmniejsza wiersz i nie dodaje pozycji. |
| K3 | `search/suggestions.rs:71` | `replace <impl std::hash::Hash for SuggestionScope>::hash with ()` | równoważny | Stały skrót jest zgodny z `Eq` (równe wartości mają równy skrót); zmienia tylko rozkład w tablicy, nie wynik. |
| K3 | `search/suggestions.rs:269` | `replace > with >= in SuggestionClient::pump` | równoważny | Przy równych wersjach przypisanie zapisuje tę samą wartość. |

## K4. client: lista tagów, ikony tagów, edytor tagów

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K4 | `tag_icons.rs:57` | `replace * with +` (w `4 * 1024`) | szum | `CACHE_BYTES` to stała limitu bajtów pamięci podręcznej; testy sprawdzają granicę względem stałej, a nie jej wartość, która nie ma progu obserwowalnego poza samym limitem. |
| K4 | `tag_icons.rs:57` | `replace * with +` (w `1024 * 1024`) | szum | Jak wyżej. |
| K4 | `tag_icons.rs:239` | `replace == with != in TagIcons::insert` | równoważny | Ikona o innej wersji nie zastaje w pamięci podręcznej wpisu tego tagu (`Sync` usuwa nieaktualne, a `loaded` wpuszcza tylko chcianą wersję), a ta sama wersja przez drugą gałąź daje ten sam stan, tylko z jednym dodatkowym podbiciem `revision`. |
| K4 | `tag_icons.rs:278` | `replace += with *= in TagIcons::insert` | równoważny | Wyrzucenie dzieje się tylko w `insert`, który w tym samym wejściu już podbił `revision`, więc licznik i tak się zmienia. |
| K4 | `tagging.rs:159` | `delete field min_height from struct EditorVisuals expression in editor_visuals` | równoważny | `..shared` daje tę samą wartość `0.0`. |
| K4 | `search/tag_list.rs:402` | `replace < with <= in TagList::auto_load` | równoważny | Przy wszystkich wczytanych tagach `load_more` i tak wraca od razu (`items.len() >= total`), więc warunek w `auto_load` niczego nie zmienia. |
| K4 | `search/tag_list/layout.rs:34` | `replace * with +` (w `dialog::INPUT_HEIGHT`) | szum | Wysokość pola filtra to czysto wizualna stała, którą czyta tylko widok adaptera. |
| K4 | `search/tag_list/layout.rs:34` | `replace * with /` (w `dialog::INPUT_HEIGHT`) | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:35` | `replace * with +` (w `dialog::INPUT_HEIGHT`) | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:35` | `replace * with /` (w `dialog::INPUT_HEIGHT`) | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:35` | `replace + with -` (w `dialog::INPUT_HEIGHT`) | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:35` | `replace + with *` (w `dialog::INPUT_HEIGHT`) | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:36` | `replace + with -` (w `dialog::INPUT_HEIGHT`) | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:36` | `replace + with *` (w `dialog::INPUT_HEIGHT`) | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:45` | `replace * with / in content_max_height` | równoważny | `dialog::BORDER` wynosi 1, więc `2.0 / 1.0` to to samo co `2.0 * 1.0`. |
| K4 | `search/tag_list/layout.rs:75` | `replace section::header_height -> f32 with 0.0` | szum | Wysokość wiersza nagłówka sekcji to czysto wizualna wartość; model jej nie czyta, podaje ją do pakowania tylko widok adaptera. |
| K4 | `search/tag_list/layout.rs:75` | `replace section::header_height -> f32 with 1.0` | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:75` | `replace section::header_height -> f32 with -1.0` | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:75` | `replace + with - in section::header_height` | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:75` | `replace + with * in section::header_height` | szum | Jak wyżej. |
| K4 | `search/tag_list/layout.rs:162` | `replace > with >= in reveal_scroll_top` | równoważny | Przycisk dokładnie tak wysoki jak lista dostaje w każdej gałęzi `item_top`: poniżej listy `bottom - viewport_height` to `item_top`, a w pełni widoczny jest tylko przy `item_top == scroll_top`. |
| K4 | `search/tag_list/layout.rs:162` | `replace < with <= in reveal_scroll_top` | równoważny | Przy `item_top == scroll_top` obie gałęzie dają ten sam `scroll_top`. |
| K4 | `search/tag_list/layout.rs:164` | `replace > with >= in reveal_scroll_top` | równoważny | Przy równości `bottom - viewport_height` to dokładnie bieżący `scroll_top`. |

## K5. client: galeria

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K5 | `gallery/layout.rs:89` | `replace < with <= in placeholder_pulse_opacity` | równoważny | Przy `progress == 0.5` obie połowy klatek kluczowych dają `half = 1.0`, więc krycie jest to samo. |
| K5 | `gallery/selection.rs:249` | `replace IdMap::is_empty -> bool with false` | równoważny | Jedyny wywołujący (`on_query_epoch`) przy pustej mapie tylko przypisuje sesję stanowi bez zakresów i zapomina pozycje pustej mapy; sesję czytają `spec` i `add_ranges` wyłącznie przy zakresach, a nic nie jest publikowane. |
| K5 | `gallery/selection_geometry.rs:93` | `replace - with + in intersected_ranges` | równoważny | Granica ostatniego wiersza wypada o wiersz dalej, ale wiersze za ostatnim zasobem i tak pomija warunek `start > end`. |
| K5 | `gallery/selection_geometry.rs:93` | `replace - with / in intersected_ranges` | równoważny | Jak wyżej. |
| K5 | `gallery/selection_geometry.rs:148` | `replace \|\| with && in tile_index_at` (pierwszy, przy `column_count == 0`) | równoważny | Przy zerze kolumn filtr `column < column_count` odrzuca każdą kolumnę, więc wynik to i tak `None`. |
| K5 | `gallery/selection_gesture.rs:246` | `replace += with *= in SelectionGesture::cancel` | równoważny | Generację czyta tylko `CommitSettled` (porównanie z `awaiting_commit`), a każde jej podbicie czyści też `awaiting_commit`, więc jej wartość niczego nie rozstrzyga. |
| K5 | `gallery/selection_gesture.rs:480` | `replace += with *= in <impl Model for SelectionGesture>::handle` | równoważny | Jak wyżej (`LayoutChanged` bez trzymanego prostokąta). |
| K5 | `gallery/selection_gesture.rs:492` | `replace += with *= in <impl Model for SelectionGesture>::handle` | równoważny | Jak wyżej (`Reset`). |
| K5 | `gallery/selection_gesture.rs:521` | `replace += with *= in <impl Model for SelectionGesture>::handle` | równoważny | Jak wyżej (`TileClick`). |
| K5 | `gallery/thumbnail_demand.rs:140` | `replace match guard tile.requested.is_some() with true in ThumbnailDemand::status` | równoważny | Kafel `Pending` bez żądania nie istnieje między wywołaniami: `sync` wysyła żądanie każdemu kaflowi `Pending`, a kafle powstają tylko w `sync`. |
| K5 | `gallery/timeline.rs:141` | `replace + with * in timeline_key_target` | równoważny | `next` zaczyna wtedy od bieżącego miesiąca, a pętla i tak go pomija, bo `year(current) == year(current)`. |
| K5 | `gallery/timeline.rs:521` | `delete -` (w `visuals::TICK_LABEL_TOP`) | szum | Przesunięcie etykiety roku nad znacznikiem; czysto wizualna wartość, czyta ją tylko widok adaptera. |
| K5 | `gallery/virtual_grid.rs:404` | `replace \|\| with && in <impl Model for VirtualGrid>::handle` | równoważny | `idle` i `paused` są ustawiane (`scroll`, `HoldDemand`) i czyszczone (`end_pause`) zawsze razem, więc `\|\|` i `&&` dają to samo. |

## K6. client: lightbox – model i sesja

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K6 | `lightbox/layout.rs:44` | `replace >= with < in shell::size` | równoważny | Limit `MAX_WIDTH_SM` nigdy nie decyduje o wyniku: poniżej `BREAKPOINT_LG` szerokość okna minus 40 px nie przekracza 984 px, czyli zawsze leży pod oboma limitami (1800 i 1860), więc wybór między nimi nie zmienia rozmiaru dialogu. |
| K6 | `lightbox/model.rs:522` | `replace && with \|\| in Lightbox::publish` | równoważny | Zamiar w stanie `Idle` ma zawsze `desired = None`, a zamiar z `desired = None` jest zawsze w stanie `Idle` (`desired` czyści tylko `saved()`, które ustawia `Idle`; edycję w `Idle` od razu wysyła `drain` albo kończy się `Failed`), więc oba operatory dają ten sam wynik. |
| K6 | `lightbox/model.rs:589` | `replace Lightbox::read_is_current -> bool with true` | równoważny | Każde podbicie `selection_request` (`select`, `read_details`, `dispose`) zastępuje albo czyści `details_read`, a zasób zmienia się tylko przez `select`, więc żądanie, zasób i flaga `disposed` zawsze się zgadzają; inna epoka tożsamości zdarza się tylko w turze resetu, którego `Sync` zamyka lightbox i czyści odczyt. |
| K6 | `lightbox/model.rs:590` | `replace && with \|\| in Lightbox::read_is_current` | równoważny | Jak wyżej. |
| K6 | `lightbox/model.rs:591` | `replace && with \|\| in Lightbox::read_is_current` | równoważny | Jak wyżej. |
| K6 | `lightbox/model.rs:592` | `replace && with \|\| in Lightbox::read_is_current` | równoważny | Jak wyżej. |
| K6 | `lightbox/model.rs:603` | `replace % with + in Lightbox::prefetch` | równoważny | `(i + c + c − 1) % c == (i % c + c − 1) % c` dla każdego realnego indeksu, więc sąsiad jest ten sam. |
| K6 | `lightbox/model.rs:604` | `replace % with + in Lightbox::prefetch` | równoważny | `(i + c + 1) % c == (i % c + 1) % c`, jak wyżej. |
| K6 | `lightbox/model.rs:631` | `replace \|\| with && in Lightbox::on_prefetched` | równoważny | Wiersz `Some` wraca zawsze w tej samej epoce zapytania (odświeżenie i reset odpowiadają czekającym odczytom `Ok(None)`), a zbędny `LoadDetails` dla zbuforowanych szczegółów biblioteka obsługuje z pamięci podręcznej bez wywołania backendu. |
| K6 | `lightbox/model.rs:774` | `replace && with \|\| in Lightbox::on_idle` | równoważny | Bilet `Idle` należy tylko do fazy `WaitingIdle`; przestarzały bilet `WaitForIdle` przychodzi w tej samej partii co bieżący i przy tym samym stanie biblioteki, więc odczyt startuje w tej samej turze z tym samym wynikiem. |
| K6 | `lightbox/model.rs:797` | `replace += with *= in Lightbox::resolve_position` | równoważny | `position_read` i `navigation_read` są pojedynczymi `Option`, które każde podbicie licznika zastępuje albo czyści, więc filtr biletu odrzuca każdą starą odpowiedź, a porównanie `request` nigdy nie jest fałszywe. |
| K6 | `lightbox/model.rs:798` | `replace += with *= in Lightbox::resolve_position` | równoważny | Jak wyżej. |
| K6 | `lightbox/model.rs:861` | `replace \|\| with && in Lightbox::on_position_resolved` | równoważny | `position_read` czyści każdy `select`, więc zasób zawsze się zgadza; inna epoka zdarza się tylko przy odpowiedzi `Stale` w turze odświeżenia, a stan `Failed` ustawiony przez mutanta nadpisuje `Sync` tej samej tury (`resolve_position`). |
| K6 | `lightbox/model.rs:888` | `replace += with *= in Lightbox::select` | równoważny | Jak przy `resolve_position:797` (`navigation_request`). |
| K6 | `lightbox/model.rs:889` | `replace += with *= in Lightbox::select` | równoważny | Jak przy `resolve_position:797` (`position_request`). |
| K6 | `lightbox/model.rs:936` | `replace \|\| with && in Lightbox::navigate` | równoważny | Komenda przychodzi zawsze po `Sync`, więc epoka jest zsynchronizowana; w czasie `pending` `resolve_position` zeruje oba indeksy, a `Missing` nie współistnieje z `pending`, więc `navigate` i tak wraca bez odczytu. |
| K6 | `lightbox/model.rs:958` | `replace % with + in Lightbox::navigate` | równoważny | `((p % t) + 1) % t` i `((p % t) + t − 1) % t` dają to samo co bez pierwszego `%`, więc cel jest ten sam. |
| K6 | `lightbox/model.rs:980` | `replace += with *= in Lightbox::load_target` | równoważny | Jak przy `resolve_position:797` (`navigation_read` zastępuje każde wywołanie). |
| K6 | `lightbox/model.rs:1016` | `replace \|\| with && in Lightbox::on_asset_read` | równoważny | `navigation_read` zastępuje każde podbicie `navigation_request`, więc żądanie zawsze się zgadza; inna epoka zdarza się tylko przy `Ok(None)` w turze odświeżenia albo resetu, a stan ustawiony przez mutanta nadpisuje `Sync` tej samej tury. |
| K6 | `lightbox/model.rs:1041` | `replace && with \|\| in Lightbox::retry_navigation` | równoważny | Epoka jest przy komendzie zawsze zsynchronizowana, a `failed_target` powstaje tylko z odczytu od znanego indeksu albo `lost_index` (i znika przy `select` i `resolve_position`), więc jeden z nich jest wtedy zawsze `Some`. |
| K6 | `lightbox/model.rs:1518` | `replace += with *= in Lightbox::dispose` | równoważny | Po `dispose` `handle` wraca od razu, a wszystkie odczyty są wyczyszczone, więc liczników nic już nie porównuje (warianty `-=` z tych linii są zabite: przepełnienie). |
| K6 | `lightbox/model.rs:1519` | `replace += with *= in Lightbox::dispose` | równoważny | Jak wyżej. |
| K6 | `lightbox/model.rs:1520` | `replace += with *= in Lightbox::dispose` | równoważny | Jak wyżej. |

## K7. client: lightbox – media, dekodowanie, zoom, wideo

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K7 | `lightbox/media.rs:272` | `replace * with +` (dwie pozycje, `:39` i `:46`, w `512 * 1024 * 1024`) | szum | Stała limitu `MAX_SOURCE_BYTES`; granicę sprawdzają testy względem stałej (`source_refusal`, `file_plan`). |
| K7 | `lightbox/media.rs:316` | `replace + with * in with_edge_border` (dwie pozycje) | równoważny | Liczba bajtów służy tylko do `try_reserve_exact`; wektor i tak rośnie przy `extend_from_slice`, więc wynik jest ten sam (zmienia się tylko rezerwacja). |
| K7 | `lightbox/media.rs:426` | `replace > with == in gif_skip_sub_blocks` | równoważny | Indeks za końcem danych i tak kończy pętlę: następne `bytes.get(at)?` zwraca `None`. |
| K7 | `lightbox/media.rs:426` | `replace > with >= in gif_skip_sub_blocks` | równoważny | Jak wyżej: dla `at == bytes.len()` następne `bytes.get(at)?` zwraca `None`, tak jak wczesny powrót. |
| K7 | `lightbox/reduce.rs:31` | `replace * with +` (jedna pozycja, `:39`, w `4 * 1024 * 1024 * 1024`; pozostałe wychodzą `caught`) | szum | Stała limitu `MAX_STREAMED_BYTES`; granicę sprawdzają testy `file_plan` względem stałej. |
| K7 | `lightbox/reduce.rs:37` | `replace * with +` (w `64 * 1024`, `HEAD_BYTES`) | szum | `HEAD_BYTES` czyta tylko adapter (ile bajtów pliku czytać przed decyzją); w kliencie nie ma progu do sprawdzenia. |
| K7 | `lightbox/reduce.rs:37` | `replace * with /` (w `64 * 1024`, `HEAD_BYTES`) | szum | Jak wyżej. |
| K7 | `lightbox/reduce.rs:68:60` | `replace \|\| with && in DecodeBudget::reduced_size` | równoważny | Budżet z jednym zerowym polem nie mieści żadnego piksela, więc pętla zmniejszania i tak kończy się `None`, tak jak wczesny powrót. |
| K7 | `lightbox/reduce.rs:85:48` | `replace && with \|\| in DecodeBudget::reduced_size` | równoważny | Pętla rusza tylko, gdy krótszy bok przytrzymano na 1 px (pierwiastek gwarantuje iloczyn w budżecie, gdy oba boki ≥ 2; przeszukanie małych budżetów nie znalazło wyjątku z zaokrąglenia), a wtedy `w >= h` i `w > 1` są prawdziwe albo fałszywe razem albo dają ten sam `None`. |
| K7 | `lightbox/reduce.rs:85:65` | `replace > with >= in DecodeBudget::reduced_size` | równoważny | Różni się tylko dla 1×1: mutant ustawia szerokość na 0 i wraca `None` w linii 96, oryginał wraca `None` w gałęzi `else`. |
| K7 | `lightbox/reduce.rs:86` | `replace / with * in DecodeBudget::reduced_size` | równoważny | W tej gałęzi wysokość jest przytrzymana na 1 px, a `max_pixels * 1 == max_pixels / 1`. |
| K7 | `lightbox/reduce.rs:87` | `replace - with + in DecodeBudget::reduced_size` | równoważny | `max_pixels / h` jest zawsze ≤ `w - 1`, bo pętla rusza tylko przy `w * h > max_pixels`, więc `.min(w - 1)` (ani `.min(w + 1)`) nigdy nie decyduje. |
| K7 | `lightbox/reduce.rs:87` | `replace - with / in DecodeBudget::reduced_size` | równoważny | Jak wyżej (`w / 1 == w`). |
| K7 | `lightbox/reduce.rs:89` | `replace > with >= in DecodeBudget::reduced_size` | równoważny | Różni się tylko dla 1×1: mutant ustawia wysokość na 0 i wraca `None` w linii 96, oryginał wraca `None` w gałęzi `else`. |
| K7 | `lightbox/reduce.rs:90` | `replace / with * in DecodeBudget::reduced_size` | równoważny | W tej gałęzi szerokość jest przytrzymana na 1 px, a `max_pixels * 1 == max_pixels / 1`. |
| K7 | `lightbox/reduce.rs:91` | `replace - with + in DecodeBudget::reduced_size` | równoważny | Jak przy linii 87, dla wysokości. |
| K7 | `lightbox/reduce.rs:91` | `replace - with / in DecodeBudget::reduced_size` | równoważny | Jak przy linii 87, dla wysokości. |
| K7 | `lightbox/reduce.rs:96:35` | `replace \|\| with && in DecodeBudget::reduced_size` | równoważny | Żaden bok nie spada w pętli do zera (`max_pixels / 1 ≥ 1`, `w - 1 ≥ 1`, `max_side ≥ 1`), więc warunek nigdy nie zachodzi. |
| K7 | `lightbox/reduce.rs:180` | `replace > with >= in decode_plan` | równoważny | Dla `frames <= 1` wcześniejsze `holds(w, h, frames)` jest tym samym co `holds(w, h, 1)` (`frames.max(1)`), więc i tak jest fałszywe. |
| K7 | `lightbox/reduce.rs:489` | `replace > with >= in AreaReducer::push_row` | równoważny | Dla `rest == 0` mutant zeruje sumy, które `fill_row` właśnie wyzerował, i odejmuje 0 od `room`. |
| K7 | `lightbox/reduce.rs:525` | `replace && with \|\| in AreaReducer::finish` | równoważny | Wiersz wyniku zamyka się dopiero, gdy wpłynie cały wkład wierszy źródła, więc `filled == target.1` zachodzi dokładnie wtedy, gdy `pushed == source.1`. |
| K7 | `lightbox/video/controls.rs:235` | `replace < with == in format_rate` | równoważny | Gałąź ułamkowa (`{:.2}` bez końcowych zer i kropki) daje dla wartości w odległości < 0,001 od całkowitej ten sam tekst co gałąź całkowita. |
| K7 | `lightbox/video/controls.rs:235` | `replace < with <= in format_rate` | równoważny | Jak wyżej. |
| K7 | `lightbox/video/controls.rs:235` | `replace - with + in format_rate` | równoważny | Jak wyżej: każda wartość trafia wtedy do gałęzi ułamkowej, która daje ten sam tekst. |
| K7 | `lightbox/video/controls.rs:235` | `replace - with / in format_rate` | równoważny | Jak wyżej. |
| K7 | `lightbox/video/controls.rs:353` | `replace \|\| with && in video_rect` | równoważny | Wymiary podaje `display_dimensions`, który przepuszcza tylko dodatnie boki, więc oba boki dopasowanego rozmiaru mają ten sam znak i są zerowe albo niezerowe razem. |
| K7 | `lightbox/video/frames.rs:73` | `replace <impl Debug for VideoFrame>::fmt -> std::fmt::Result with Ok(Default::default())` | szum | Tekst `Debug` (do logu), bez wpływu na zachowanie. |
| K7 | `lightbox/video/port.rs:187` | `replace <impl VideoPlayer for UnavailablePlayer>::begin_open -> u64 with 1` | równoważny | Numer żądania tylko wraca w `OpenFailed` tego samego `open`, które zawodzi zawsze; jego wartość niczego nie rozstrzyga. |
| K7 | `lightbox/video/port.rs:206` | `replace <impl VideoPlayer for UnavailablePlayer>::frames -> FrameSlot with Default::default()` | równoważny | Do gniazda klatek tego odtwarzacza nikt nie pisze, więc pusty nowy slot i klon własnego są nie do odróżnienia. |

## K8. client: dok zbiorczy

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K8 | `bulk/board.rs:82` | `replace * with / in BoardLayout::tile_height` | równoważny | `BORDER` ma 1 px, a `2.0 * 1.0 == 2.0 / 1.0`. |
| K8 | `bulk/board.rs:151` | `replace < with <= in BoardLayout::insertion_line` | równoważny | Równe `dragged` i `target` odrzuca już pierwszy warunek funkcji. |
| K8 | `bulk/board.rs:196` | `replace > with >= in BoardLayout::reveal_row` | szum | Przy dokładnej równości `end == scroll_top + viewport_height` wynik `end - viewport_height` jest równy `scroll_top` z gałęzi `else`; różnią się tylko wtedy, gdy suma w f32 zaokrągli się do `end`, a wtedy pozycja przewinięcia różni się o ułamek ulp (poniżej piksela). Test takiego zaokrąglenia sprawdzałby arytmetykę f32, nie zachowanie. |
| K8 | `bulk/board.rs:212` | `replace > with >= in edge_scroll_speed` | równoważny | Przy `y == bottom - EDGE` mutant liczy `speed * (1 - 1) = 0`, tyle samo co gałąź `else` (dla współrzędnych okna poniżej 2^24 odejmowanie `bottom - y` jest dokładne). |
| K8 | `bulk/dock.rs:518` | `replace - with + in Dock::tab_key` | równoważny | Przy dwóch zakładkach `(i + 3) % 2 == (i + 1) % 2`. |
| K8 | `bulk/dock.rs:593:56` | `replace \| with ^ in uuid_v4` | równoważny | Bity wersji i wariantu maska przed chwilą wyzerowała, więc OR i XOR dają to samo. |
| K8 | `bulk/dock.rs:593:70` | `replace \| with ^ in uuid_v4` | równoważny | Jak wyżej. |
| K8 | `bulk/dock.rs:621` | `replace \| with ^ in random_bits` | równoważny | Połówki nie zachodzą na siebie: `half(2) < 2^64`, a `half(1) << 64` ma zerowe niskie 64 bity. |
| K8 | `bulk/model.rs:649` | `replace && with \|\| in Bulk::on_idle` | równoważny | Bilet `Idle` powstaje tylko w fazie `WaitingIdle`, a każda zmiana fazy bierze nowy; nieaktualny bilet spotyka czekający odczyt tylko wtedy, gdy oba odpowiadają na tę samą bezczynność, i mutant zaczyna tę samą jedną próbę o odpowiedź wcześniej. |
| K8 | `bulk/model.rs:873` | `replace \|\| with && in Bulk::apply_group` | równoważny | `&&` wiąże mocniej, więc mutant zmienia tylko `ids.len() != selected.len() \|\| unique.len() != ids.len()`; tam, gdzie wynik się różni, i tak zachodzi `unique != selected` (bez powtórzeń i przy `unique == selected` długości są równe). |
| K8 | `bulk/selected_summaries.rs:55` | `replace is_empty_patch -> bool with false` | równoważny | Pusta łatka scalona z wpisem i nałożona na rekord niczego nie zmienia. |
| K8 | `bulk/selected_summaries.rs:114` | `replace < with <= in SelectedSummaries::restart` | równoważny | Gdy każdy zaznaczony zasób ma rekord, pętla niczego nie dokłada (tylko koszt). |
| K8 | `bulk/selected_summaries.rs:242` | `replace += with *= in SelectedSummaries::dispose` | równoważny | Po `dispose` funkcje `restart`, `loaded` i `pump` sprawdzają `disposed`, więc podbicie generacji niczego nie rozstrzyga. |

## K9. client: ustawienia

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K9 | `settings/duplicates.rs:588` | `replace \| with ^ in uuid_v4_from` | równoważny | Maska `& 0x0f` przed chwilą wyzerowała bity wersji, więc OR i XOR z `0x40` dają to samo. |
| K9 | `settings/duplicates.rs:589` | `replace \| with ^ in uuid_v4_from` | równoważny | Jak wyżej dla bitów wariantu (`& 0x3f`, potem `0x80`). |
| K9 | `settings/layout.rs:518` | `replace * with +` (w `tags::LIST_OVERDRAW`) | szum | Zapas wierszy rysowanych poza widocznym fragmentem listy tagów to czysto wizualna stała, którą czyta tylko `ListState` widoku adaptera. |
| K9 | `settings/layout.rs:518` | `replace * with /` (w `tags::LIST_OVERDRAW`) | szum | Jak wyżej. |
| K9 | `settings/scan.rs:61` | `replace > with >= in folder_add_message` | równoważny | Warunki różnią się tylko przy `n == 1`, a `(1, 0)` łapie już wcześniejsze ramię. |
| K9 | `settings/scan.rs:65` | `replace > with >= in folder_add_message` | równoważny | Warunki różnią się tylko przy `n == 1`, a `(1, skipped)` łapie już wcześniejsze ramię. |
| K9 | `settings/scan.rs:82` | `replace > with >= in folder_add_key` | równoważny | Jak w `folder_add_message`: `(1, 0)` łapie wcześniejsze ramię. |
| K9 | `settings/scan.rs:83` | `replace > with >= in folder_add_key` | równoważny | Jak wyżej dla `(1, _)`. |
| K9 | `settings/tags/list.rs:91` | `replace <impl Hash for ListKey>::hash with ()` | równoważny | Stały skrót jest zgodny z `Eq` (równe klucze mają równy skrót); zmienia tylko rozkład w tablicy, nie wynik. |
| K9 | `settings/tags/list.rs:365` | `replace < with <= in TagRows::evict` | równoważny | Zmienia tylko przypadek `page == wanted.start`, w którym obie gałęzie dają odległość 0 (`wanted.end >= wanted.start`). |
| K9 | `settings/tags/list.rs:370` | `replace - with / in TagRows::evict` | równoważny | `used` każdej strony to zegar `demand` (co najmniej 1), a `u64::MAX / used` maleje ściśle tak jak `u64::MAX - used` dla tak małych wartości, więc kolejność ofiar się nie zmienia. |

## K10. client: pole tekstowe i warstwy

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K10 | `overlay/layers.rs:183` | `replace + with * in LayerStack::release` (w `registered_from: self.next_id + 1`) | równoważny | Mutant liczy do „nowszych” też warstwę o id `next_id` z chwili zwolnienia, a ta, jako ostatnio zarejestrowana, leży na szczycie: jeśli jest modalna i nie jest zwalniana, zwolnienie kończy się `Release::Covered` bez `PendingRestore`, a jeśli jest zwalniana, nie ma jej już na stosie. |
| K10 | `text/blink.rs:51` | `delete ! in CaretBlink::set_active` | równoważny | Mutant zeruje `held` przy włączeniu zamiast przy wyłączeniu; nieaktywne pole i tak nie czyta `held` (`visible` i `deadline` wymagają `since`, `set_held` wraca od razu), a po włączeniu oba warianty mają `held == false`. Różni się tylko pochodne `Eq`, którego kod produkcyjny nie używa. |
| K10 | `text/editor.rs:592` | `replace && with \|\| in LineEditor::ime_unmark` | równoważny | `composition_base` i `marked` są zawsze oba ustawione albo oba puste (`ime_compose` ustawia je razem, a `finish_composition`, `ime_commit`, `restore` i `set_text` czyszczą `marked` tam, gdzie znika `composition_base`), więc `&&` i `\|\|` dają to samo. |
| K10 | `text/scroll.rs:24` | `replace > with >= in scroll_to_reveal` | szum | Przy równości `caret_x + caret_width == scroll + viewport_width` nowa pozycja `caret_x + caret_width - viewport_width` jest równa `scroll`; różni się tylko wtedy, gdy suma w f32 zaokrągli się do tej samej wartości, a wtedy o ułamek ulp (poniżej piksela), jak w K8 `board.rs:196`. |

## K11. client: kontrolki

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K11 | `controls/color_picker.rs:173` | `replace \| with ^ in parse_hex` | równoważny | `value << 8` ma zerowy najniższy bajt, więc OR i XOR z `0xff` dają to samo. |
| K11 | `controls/scrollbar.rs:291` | `replace < with <= in OverlayScrollbar::opacity` | szum | Różni się tylko przy nieprzezroczystości równej dokładnie progowi `INVISIBLE` (0,004) w f32, a wtedy pasek o niewidocznej nieprzezroczystości jest rysowany albo nie. |
| K11 | `controls/scrollbar.rs:383` | `replace * with / in overlay_bar_layout` | równoważny | `OVERLAY_BORDER` wynosi 1,0, więc `2.0 * OVERLAY_BORDER` i `2.0 / OVERLAY_BORDER` są równe. |
| K11 | `controls/scrollbar.rs:393` | `replace * with / in overlay_bar_layout` | równoważny | Jak wyżej dla wąskiego kciuka. |

## K12. client: animacje i motyw

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K12 | `animation.rs:215` | `replace < with > in Track::advance` | równoważny | Mutant nigdy nie pomija klatki, a pominięcie (klatka nie jest ostatnia, następna jest zdekodowana i przypada w horyzoncie) zostawia ten sam stan co pokazanie jej i przejście dalej: pętla zawsze dochodzi do następnej klatki, a raportowana jest tylko ostatnia zmiana. Różnicę dałoby tylko brakujące opóźnienie zdekodowanej klatki, a tego nie ma: przed końcem pierwszego odtworzenia `push_frame` dopisuje opóźnienie każdej klatce, po nim indeks się zawija. |
| K12 | `animation.rs:421` | `replace \|\| with && in Schedule::wants_frame` (pierwszy `\|\|`, przy `finished`) | równoważny | Zakończona animacja pokazała ostatnią klatkę ostatniego odtworzenia, więc `available >= count * total` i warunek `within` już zwraca `false`; `drop_cycle` adaptera (`shrink_cycles`) ustawia `available` na `(play + 1) * count`, czyli też na `count * total`. Trzymany cykl (`available == u64::MAX`), który mutant przepuszcza dalej, i tak nie spełnia `wanted`. |
| K12 | `animation.rs:637` | `replace > with >= in FrameBudget::charge` | równoważny | Przy `bytes == free` mutant liczy jeszcze `idle`, ale `bytes > free + idle` jest wtedy fałszywe, więc wynik ten sam. |
| K12 | `animation.rs:659` | `replace += with *= in FrameBudget::charge` | równoważny | `used` obciążenia czyta tylko wybór ofiary spośród niezatrzymanych (`!held`), a `charge` zawsze ustawia `held = true`; zanim obciążenie stanie się ofiarą, `hold(id, false)` nadpisuje `used` własnym, rosnącym znacznikiem. |
| K12 | `theme.rs:97` | `replace \| with ^ in Rgba::to_rgb_u32` (kolumna 33) | równoważny | Kanały po przesunięciu zajmują rozłączne bity, więc OR i XOR dają to samo. |
| K12 | `theme.rs:97` | `replace \| with ^ in Rgba::to_rgb_u32` (kolumna 58) | równoważny | Jak wyżej. |
| K12 | `theme.rs:102` | `replace \| with ^ in Rgba::to_rgba_u32` | równoważny | `to_rgb_u32() << 8` ma zerowy najniższy bajt, więc OR i XOR z alfą dają to samo. |
| K12 | `theme.rs:586` | `replace \|\| with && in CubicBezier::sample` | równoważny | Bez wczesnego powrotu bisekcja dla x = 0 i x = 1 trafia od razu (krzywa daje w f32 dokładnie 0 dla t = 0 i 1 dla t = 1) i zwraca te same końce. |
| K12 | `theme.rs:599` | `replace < with == in CubicBezier::sample` | szum | Bisekcja nie kończy się przy tolerancji 1e-6, tylko po 32 krokach; wynik różni się poniżej tolerancji, bez widocznej różnicy krzywej przejścia. |
| K12 | `theme.rs:599` | `replace < with <= in CubicBezier::sample` | szum | Różni się tylko przy odchyleniu równym dokładnie 1e-6, a wtedy wynik zmienia się poniżej tej tolerancji. |
| K12 | `theme.rs:599` | `replace - with + in CubicBezier::sample` | szum | `\|at + x\|` nigdy nie spada poniżej 1e-6 dla x > 0, więc bisekcja idzie 32 kroki; wynik różni się poniżej tolerancji. |
| K12 | `theme.rs:599` | `replace - with / in CubicBezier::sample` | szum | Jak wyżej: `\|at / x\|` jest bliskie 1, więc nigdy nie spada poniżej 1e-6, bisekcja idzie 32 kroki, a wynik różni się poniżej tolerancji. |
| K12 | `theme.rs:602` | `replace < with <= in CubicBezier::sample` | równoważny | Przy `at == x` odchylenie wynosi 0 i pętla kończy się już na sprawdzeniu tolerancji, więc porównanie nigdy nie dostaje równych wartości. |

## K13. client: i18n, preferencje, skróty, powłoka, sonda E2E

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
| K13 | `i18n.rs:279` | `replace <impl std::fmt::Debug for I18n<'_>>::fmt -> std::fmt::Result with Ok(Default::default())` | szum | Tekst `Debug` tłumacza czyta tylko diagnostyka; żadne zachowanie od niego nie zależy. |
| K13 | `shell.rs:47` | `replace * with /` (w `2.0 * BORDER` stałej `island::ESTIMATED_HEIGHT`) | równoważny | `BORDER` wynosi 1,0, więc `2.0 * BORDER` i `2.0 / BORDER` są równe. |
| K13 | `shell.rs:166` | `replace * with /` (w `2.0 * BORDER` stałej `settings_header::HEIGHT`) | równoważny | Jak wyżej: `BORDER` nagłówka ustawień wynosi 1,0. |
