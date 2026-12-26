# Direkte API-Ansichten

`Api.view` liefert `ApiView`: die originale View-Antwort und eine flache,
textserialisierungsfreie Kopie der skalaren Anfrageparameter. Die Activity hält
genau diese geladene Ansicht; `snapshot` ist nur ein Zugriff auf deren Kontext.

- `rows` bleiben unveränderte API-Listenmetadaten, auch in der ausgewählten
  Intent-Ansicht. Kein JSON-Text-Roundtrip, keine künstlichen Tickets, keine
  Übertragung von `preview` nach `description`/`prompt`, keine `_metadata`-Marker.
- Paging, Zähler, Navigation, Projekt-Picker und Runner-Erreichbarkeit werden aus
  den originalen Antwortfeldern gelesen; die bisherigen `_page`-/`_query`-/
  `_counts`-/`_navigation`-usw. Kopien im Kontext entfallen.
- `IntentFlow` bleibt die gemeinsame Status-/Aktions-/Overview-Projektion. Sein
  historischer Tabellenname `tickets` bezeichnet bei geladenen Ansichten direkt
  die API-Zeilen, nicht nachgebaute Volltexte. `IntentText` unterscheidet Vorschau,
  Prompt-Präsenz (`has_prompt`) und vollständigen Prompt.
- `fullIntent` enthält ausschließlich das Ergebnis des schon bestehenden
  expliziten Detail- oder Edit-Aufrufs. Ein neuer View-Read verwirft diesen
  alten Detailstand. Die ursprünglichen API-Zeilen werden dabei nicht verändert.
- Erhalten bleiben die notwendige Overview-Seitenzusammenführung,
  Shared-Metadata-Wiederverwendung, revisionsgebundene Logo-/Modellkatalog-Caches
  und die Zusammenführung historischer Intent-Kontexte. Rückfrage-Header werden
  anhand ihrer Herkunft, nicht anhand künstlicher Marker, unterschieden.
  Projekte aus dem View-Kontext sind Metadaten; der vorhandene Editor-Detailread
  liefert weiterhin das vollständige Projekt.
- Historische Kontextaktualisierungen ersetzen native Zeilen revisionsgebunden;
  die bisherige zusätzliche Rückschreibung in eine Snapshot-Tickettabelle entfällt.

Es wurden keine Routen, API-Verträge oder Request-Abläufe ergänzt.
