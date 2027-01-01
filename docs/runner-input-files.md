# Eingabedateien auf entfernten Runnern

Factory überträgt die **Dateiinhalte**, nicht den Pfad auf dem Gerät des Nutzers.
Der Runner legt Dateien vor dem Prompt unter
`<worktree>/.factory-inputs/<command-id>/<payload-sha256>/` ab. Nummerierte
Dateinamen behalten eine sichere Erweiterung; ursprünglicher Name, MIME-Typ,
Größe und absoluter Runner-Pfad stehen als JSON-Zeilen im Agentenprompt.
Gleichnamige Anhänge überschreiben sich nicht. Auch nachträglich eingereihte
Session-Prompts verwenden diese Ablage.

Die Bereitstellung ist atomar pro Dateisatz. Vor der Prompt-Zustellung prüft
der Runner die vollständigen Bytes gegen das übertragene Original. Veränderte
Kopien und Symlinks werden nicht überschrieben; ein Fehler nennt Speicher-
und Zugriffsrechte als konkrete Prüfschritte. Verlorene Zustellbestätigungen
werden über die unveränderte Message-ID, den gespeicherten Prompt und
Dateidigests abgeglichen, nicht durch einen zweiten Prompt ersetzt.

## Verarbeitung

Binärdateien wie MKV gehen nicht als undurchsichtige native Modellanhänge an
den Provider. Der Agent kann sie mit seinen vorhandenen Werkzeugen öffnen.
Der Prompt erklärt die Verwendung von `ffprobe`/`ffmpeg` für Videobildfolgen;
diese Programme werden **nicht** automatisch installiert. Ohne passende
Werkzeuge muss der Agent die fehlende Voraussetzung benennen. Rollen ohne
Werkzeugzugriff sollen die Untersuchung an einen ausführenden Worker routen.
Kleine Textdateien und PDFs werden zusätzlich wie bisher nativ angehängt.
Bilder behalten ihren bisherigen nativen Übertragungsweg.

Dateien: höchstens 16, zusammen **64 MiB**; Bilder höchstens vier,
zusammen **32 MiB** auf Desktop und Android. Die betroffenen HTTP-Eingänge
(einschließlich Frageantworten und Model-Gateway) erlauben die Base64-Daten
beider Budgets zusammen (128 MiB plus Padding) und 8 MiB für JSON und Prompt.
Strengere Modellanbieter-Grenzen gelten separat vom YoloForge-Bildlimit.
Der Transport benutzt weiterhin
die vorhandenen dauerhaften JSON-Auftragspayloads, kein Streaming.
Die Android-Dateiauswahl begrenzt neue Dateien weiterhin auf 4 MiB.

Server und Runner müssen gemeinsam aktualisiert werden: `task-files-v2`
kennzeichnet die lokale Dateibereitstellung und das größere Dateilimit.
Alte Runner dürfen solche Aufträge nicht übernehmen.

## Aufbewahrung

- **Originale:** bleiben in Factorys dauerhaften Intent-, Auftrags- und
  Auditdaten bis zur ausdrücklichen Löschung des Intents. Ein abgeschlossener
  Runner-Lauf löscht sie nicht.
- **Runner-Kopien:** bleiben während Bearbeitung, Rückfragen, Blockaden und
  Review verfügbar.
- **Abgeschlossene/abgebrochene Intents:** der Runner prüft regelmäßig
  bereinigbare Aufträge. Factory muss bestätigen, dass alle verbundenen
  Intents `done`/`cancelled` sind und kein Auftrag im Stream läuft. Zusätzlich
  müssen Ergebnis und Sessionarchiv bestätigt sowie die native Session ohne
  laufende Aktivität oder offene Eingaben sein. Ohne eindeutige Bestätigung
  wird nichts gelöscht. Eine zurückgestellte Prüfung wird frühestens nach
  60 Sekunden wiederholt.
- **Runnerwechsel:** alte, terminale Ausführungen können ihre eigenen Kopien
  nach derselben lokalen Ruheprüfung freigeben. Aktive lokale Ausführungen
  im selben Worktree sperren die Bereinigung.
- **Bestätigter Runtime-Stopp:** räumt die Kopien dieses Auftrags ebenfalls
  auf. Die Entfernung eines bestätigten Merge-Worktrees entfernt dessen
  Eingabecache mit.
- **Erneut geöffnete Session:** frühere Pfade werden aus den dauerhaften
  Originalen im Runner-Journal wiederhergestellt, einschließlich nachträglich
  übertragener Dateien. Fehlende Einzeldateien werden ohne Überschreiben
  vorhandener Kopien ergänzt. Fehler bei früheren Chat-Anhängen werden pro
  Dateisatz protokolliert und blockieren neue Nachrichten nicht. Für die
  aktuelle Nachricht müssen die mitgesendeten Dateien vollständig vorliegen.
- **Absturz:** die nächste Runner-Schleife setzt die bestätigte Bereinigung
  fort. Es gibt keinen pauschalen Alters-Timer, der aktive Dateien entfernt.

Der Checkout-Sync schließt `.factory-inputs` bei Änderungserkennung und
Einreichung per Git-Pathspec aus. Intent-Worktrees verwenden zusätzlich
Git-Ausschlussregeln. Fremde Verzeichnisse ohne Factory-Markierung werden
weder übernommen noch bereinigt. Fehlt im Chat die Markierung des gemeinsamen
Ordners, erstellt der Runner nur eigene, separat markierte Auftragsordner.

## Endgültiges Löschen der Originale

„Intent löschen“ legt zusätzlich zur bisherigen Löschmarkierung einen
dauerhaften Löschauftrag an. Migration 66 berücksichtigt auch bereits
gelöschte Intents. Der Scheduler bearbeitet diese Aufträge unabhängig von
aktivierten Projekt-Scheduler-Regeln.

1. Factory ermittelt zugehörige Ausführungen, historische Fortsetzungen,
   Routing-/Review-Referenzen und Supervisor-Kopien. Die append-only
   Zuordnung überlebt Routing-Retries; die Migration rekonstruiert alte
   Worker-Zuordnungen aus den Stream-Ereignissen zum Zeitpunkt der Anlage.
2. Laufende Aufträge und angeforderte Runtime-Entfernungen müssen sicher
   beendet sein. Nicht gelöschte Intents behalten ihre historischen
   Session-Referenzen. Eine gemeinsame Session oder unabhängige Direct-Session
   wird nicht stellvertretend für einen gelöschten Intent entfernt.
3. Eindeutig freigegebene Sessions werden gegen neue Factory-Fortsetzungen
   gesperrt. Jeder betroffene Runner erhält einen authentifizierten,
   unveränderlichen Löschauftrag mit Command-IDs und Ownership-Epochen.
4. Der Runner prüft seine protokollierte Ausführungsidentität, die native
   Session, Aktivität und offene Eingaben. OpenCodes Session-Löschung entfernt
   auch Kind-Sessions: vorhandene Kind-Sessions sperren deshalb die automatische
   Löschung. Nach bestätigter Entfernung der eigenen nativen Session entfernt
   der Runner die zugehörigen Eingabe- und Archivcache-Kopien.
5. Dateibytes werden auch aus dem Runner-Journal und nachträglichen
   Prompt-Payloads entfernt. `secure_delete`, `VACUUM` und ein bestätigtes
   `wal_checkpoint(TRUNCATE)` beseitigen die alten SQLite-Seiten und den WAL.
   Erst danach wird der Löschauftrag bestätigt.
6. Nach allen Runner-Bestätigungen entfernt Factory die typisierten
   Anhangbytes aus Intent, historischen Aufträgen, Ereignissen,
   Anforderungsantworten, Session-Warteschlangen und Nachrichtenarchiven.
   Zugehörige binäre Archivchunks werden gelöscht. Nichtbinäre Metadaten,
   Dateinamen, SHA256-Prüfsummen und der Textverlauf bleiben für die Diagnose
   erhalten. Unabhängige Intents behalten auch identische Dateien.

Späte Runner-Schreibversuche und wiederholte alte Client-Anforderungen dürfen
keine gelöschten Anhangbytes wiederherstellen. Der Runner kann einen als
gelöscht bestätigten Auftrag weder erneut ausführen noch dessen Dateipfade
aus alten Payloads rekonstruieren.

Der Status ist über `GET /v1/tasks/{id}/input-purge` lesbar:
`complete`, `blocker`, `solution`. Konkrete Blockaden und die erfolgreiche
Löschung bleiben in den Factory-Ereignissen sichtbar. Offline-Runner behalten
ihren Auftrag serverseitig; nach Wiederverbindung wird er fortgesetzt.
Fehlgeschlagene Runner-Versuche werden frühestens nach 15 Sekunden erneut
angeboten und verdrängen andere Löschaufträge nicht.

Findet Factory bei historischen Aufträgen identische Anhangbytes ohne
eindeutige Eigentumszuordnung, meldet sie den betreffenden Command als
Blocker, statt dessen Session zu löschen oder die Löschung als vollständig
auszugeben. Nach Prüfung des Archivs kann die Zuordnung ausdrücklich über
`PUT /v1/tasks/{id}/input-purge/scope` mit `request_id` und `commands`
(Liste geprüfter Command-IDs) bestätigt werden. Projektgrenzen sowie fremde
weiterhin aufbewahrte Session-Referenzen bleiben dabei gesperrt.

Fehlt ein ursprünglich verwendetes Runner-Journal oder ist der ursprüngliche
OpenCode-Endpunkt nicht mehr zugänglich, gibt es **keine erfundene
Löschbestätigung**: Zuordnung aus einer Sicherung wiederherstellen bzw. den
betroffenen persistenten Runtime-Speicher gezielt prüfen und entfernen.
Dasselbe gilt für eine bereits entfernte Container-Runtime, deren persistenter
OpenCode-Speicher nicht über die ursprüngliche API überprüft werden kann.

### Grenzen der Löschbestätigung

Die Bestätigung bezieht sich auf die verwalteten, zugeordneten Anhangpayloads
und die bestätigte native Session-Entfernung. Sie ist **kein kryptografischer
oder forensischer Secure-Erase-Nachweis** für PostgreSQL-MVCC-Seiten, Server-WAL,
Snapshots, Backups oder OpenCodes interne Datenträgeraufbewahrung.
Manuelle Exporte, ursprüngliche Dateien auf dem Gerät des Nutzers, Provider-
Kopien und vom Agenten in Quellcode oder gewöhnliche Textausgaben kopierte
Inhalte werden nicht pauschal gelöscht. Ein fremdes Repository oder eine
unabhängige Session wird nie allein wegen gleicher Dateibytes entfernt.
