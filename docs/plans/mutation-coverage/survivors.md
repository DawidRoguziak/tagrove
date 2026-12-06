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

## R3. core: serwisy zapytań, mutacji, CSV i pula

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## R4. core: schemat, katalog tagów, start i blokady

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## R5. core: skan, indeksowanie, nagłówki mediów

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## R6. core: miniatury

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## R7. core: przypadki użycia i drobne moduły

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K1. client: port i wykonawcy

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K2. client: biblioteka

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K3. client: wyszukiwanie

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K4. client: lista tagów, ikony tagów, edytor tagów

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K5. client: galeria

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K6. client: lightbox – model i sesja

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K7. client: lightbox – media, dekodowanie, zoom, wideo

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K8. client: dok zbiorczy

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K9. client: ustawienia

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K10. client: pole tekstowe i warstwy

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K11. client: kontrolki

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K12. client: animacje i motyw

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |

## K13. client: i18n, preferencje, skróty, powłoka, sonda E2E

| Etap | plik:linia | mutacja | klasa | uzasadnienie |
| --- | --- | --- | --- | --- |
