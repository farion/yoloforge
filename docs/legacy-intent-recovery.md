# Historische Intent-Abschlüsse nachprüfen

Schema 86 verlangt eine eindeutige fachliche Zustandsquelle. Alte erfolgreiche
Übernahmen besaßen zum Teil nur Runner-Publikationsjournale oder eine typisierte
`publication.reconciled`-Quittung, aber noch keine `project_integrations`-Zuordnung.
Fehlende neue Zuordnungen sind kein Beleg dafür, dass die Arbeit erneut nötig ist.

## Einmalige, ausdrücklich beauftragte Wartung

`factory-state-maintenance` ist ein Betreiberwerkzeug, kein Server-Endpunkt,
Scheduler-Fallback oder allgemeiner „als erledigt markieren“-Schalter.

1. Die betroffenen Metadaten seitenweise lesen, je höchstens 24 Einträge.
2. Für jeden einzelnen Intent die Original-Ausführung, Eigentümerschaft,
   historische Quittung beziehungsweise Runner-Journal und Git-Commits zuordnen.
3. Im registrierten Ziel-Checkout prüfen, dass Snapshot **und** Integrationscommit
   Vorfahren des tatsächlichen Basisbranchs sind. Keine Freitextbehauptung genügt.
   Runner, Pfad, Branch und Revision müssen zur aktuellen Zielregistrierung passen.
4. Pro geprüftem Intent ein `LegacyCompletionProof` als JSON-Transportzeile
   bereitstellen. Dieses Transportformat wird **nicht** als JSON in der Datenbank
   gespeichert. Fehlende oder widersprüchliche Belege zunächst untersuchen.
5. Zuerst ohne `--apply` gegen die vorhandene Factory ausführen. Das Werkzeug
    verlangt `DATABASE_URL` und das bestehende aktuelle Schema (Brückenversion:
    Schema 189). Es migriert keine alten Bestände und startet keine Datenbank,
   keinen Server, keine Runner und keine Startup-Recovery.
6. Nach erfolgreicher Prüfung dieselben Belege mit `--apply` übergeben.

```sh
factory-state-maintenance --database /data/factory.sqlite3 < gepruefte-belege.jsonl
factory-state-maintenance --database /data/factory.sqlite3 --apply < gepruefte-belege.jsonl
```

Je Intent wird eine kurze Transaktion verwendet. Sie prüft Revision, Zuordnung,
Ergebnis, offenen Arbeits-/Fragenzustand und Zielidentität erneut. Teure
Git-Abfragen erfolgen davor ohne Schreibsperre. Geänderte Voraussetzungen stoppen
die Verarbeitung; bereits protokollierte Schritte bleiben nachvollziehbar.

Das Werkzeug stellt ausschließlich die fehlende relationale Integration wieder
her. Die ausdrücklich geprüfte Betreiberübernahme kann im aktuellen Schema
`TargetMainConfirmed` setzen. Der Originalverlauf, native Ergebnisse
und bestehende Ablaufnotizen bleiben erhalten. Die Git-Belege werden im bereits
vorhandenen typisierten Quittungsjournal gespeichert.

Ohne diese ausdrückliche Betreiberübernahme erfolgt die Bestätigung über die
normale, geleaste Ziel-main-Prüfung durch den registrierten Runner.
Das Werkzeug erfindet keine Runner-Quittungen, verschickt keine Prompts und macht keine neue Implementierung.
Bei zusätzlichen lokalen Commits verwendet die normale Ziel-main-Zustellung den
bestehenden Offer-/Integrationspfad; sie setzt keinen Checkout zurück.

Ein neu eingebundener historischer Snapshot muss vor der Zuordnung ebenfalls in
der bestätigten Factory-Historie liegen. Nicht mehr passende Altänderungen werden
nicht blind auf den aktuellen Stand kopiert: ihre Anforderungen werden am heutigen
Code geprüft und gegebenenfalls als eigenständige, getestete Korrektur integriert.

## Vorübergehend belegte Arbeitskopie

Eine Git-Sperre kann vom lokalen GUI-Abgleich oder vom Zielbranch-Abgleich
derselben Factory stammen. Das bedeutet nicht, dass eine zweite Factory läuft.
Der Runner meldet erwartete Sperrkonkurrenz typisiert als `checkout_busy`;
einen erfolgreich eingereihten Abgleich zusätzlicher Commits als
`factory_reconciliation`. Beides bleibt `pending`, also gelb und automatisch
weiterverarbeitet. Eine fehlgeschlagene Übernahme ohne solches Warteergebnis bleibt
`blocked` und rot. Fehlertexte werden dafür nicht ausgewertet.

Diese Unterscheidung erfordert ein gemeinsames Server-/Runner-Update.
Gemischte Versionen werden nicht unterstützt. Die GUI darf Fehlermeldungen
nicht anhand von Freitext als Nutzerinteraktion lila umfärben.
