# Einmalige Brückenversion

## Unterstützter Upgradeweg

Die inklusive Mindest-Ausgangsversion ist **YoloForge 0.2.142**. Entscheidend
ist der zuletzt erfolgreich aktualisierte Datenstand, nicht die Version der
ursprünglichen Installation. Historische Inhalte älterer Installationen
gehören weiterhin zum unterstützten Bestand, wenn diese bereits mindestens
0.2.142 erreicht haben.

0.2.142 verwendet PostgreSQL-Schema **166** und Runner-Journal **36**.
Die Brückenversion führt diese Bestände in die neue Formatgeneration über.
Neuinstallationen legen direkt das aktuelle Schema an; sie durchlaufen
keine historischen Importformate.

| Bestand | Brückenformat |
| --- | --- |
| Factory/PostgreSQL | Schema 188; Übernahme ab Schema 166 |
| Runner-Journal | Schema 38; Übernahme ab Schema 36 |
| Desktop-Einstellungen | `yoloforge-desktop`, Dokumentversion 1 |
| Desktop-Verbindungswahl | `yoloforge-connection`, Dokumentversion 1; alleinige Quelle `last-factory.json` |
| Android-Vault | `yoloforge-vault`, Version 1; bestehender Geräteschlüssel bleibt erhalten |

1. Installationen unter 0.2.142 zuerst mit der bisherigen Release-Linie auf
   mindestens 0.2.142 aktualisieren und die dortige Datenmigration abschließen.
2. Factory, Runner und Clients gemeinsam auf die Brückenversion aktualisieren.
   Gemischte Komponentenversionen und Downgrades werden nicht unterstützt.
   Die Brückenversion verwendet Factory-Protokoll **2** und OpenCode V2 ab
   dem Projektpin **2.4.1**.
3. Die Brückenversion mit den vorhandenen Datenverzeichnissen starten.
   PostgreSQL und lokale Daten werden an ihren jeweiligen Speichergrenzen
   migriert. Bestehende Historien, Anhänge und Identitäten bleiben erhalten.
   Eine Migration ist kein Auftrag, historische Ausführungen erneut zu starten.
4. Erst nach erfolgreicher Übernahme aller tatsächlich verwendeten Bestände
   auf die spätere Bereinigungsversion aktualisieren. Dazu gehören auch
   zeitweise ausgeschaltete Runner und offline verwendete Clients.

Nicht unterstützte und zu neue Datenstände werden mit einer konkreten
Versionsmeldung zurückgewiesen. Nicht durch Umbenennen, Entfernen oder
Zurücksetzen einer Formatkennung umgehen. Eine fehlgeschlagene Übernahme
mit der Brückenversion nach Behebung des gemeldeten Fehlers wiederholen;
keine alte Binärversion auf bereits migrierte Bestände anwenden.

Für laufende Aufträge wird keine Upgrade-Fortsetzung zugesichert. Historische
Ausführungen bleiben Historie. Aktuelle Ausführungssperren, Zustellidentitäten
und bereits gespeicherte Ergebnisse dürfen nicht als neue Arbeit interpretiert
werden.

## Zweite Bereinigungsstufe

**Etwa eine Woche nach Bereitstellung der Brückenversion** erfolgt ein eigener
Quellcode-Änderungssatz. Es gibt weder eine Datumsabfrage noch einen Timer,
der Importcode still deaktiviert.

Dieser Änderungssatz muss:

- ausschließlich für den Brückenimport benötigte Module, SQL und Fixtures
  tatsächlich aus dem Quellcode entfernen;
- bestehende Bestände vor der Brücken-Formatgeneration bereits vor Änderungen
  ablehnen und ausdrücklich auf die verpflichtende Brückenversion verweisen;
- direkte Schema-Neuanlage und aktuelle Leser/Schreiber erhalten;
- weiterhin benötigte aktuelle Historienmodelle behalten: Ein historischer
  Inhalt ist nicht allein wegen seines Alters ein entfernbarer Adapter;
- aktuelle Schnittstellen, Versionsablehnung und Historienerhalt erneut mit
  den datenbankfreien Regressionstests prüfen;
- entfernten Produktivcode und entfernten Testcode getrennt bilanzieren.

Bei Veröffentlichung ist die konkrete Release-Version der Brückenversion
in den Release-Hinweisen und hier als verbindlicher Download-Zwischenschritt
zu ergänzen. Der spätere Upgradeweg lautet dann:

**unter 0.2.142 → mindestens 0.2.142 → Brückenversion → Bereinigungsversion**.

Eine erst später wieder eingeschaltete Installation überspringt die Brücke
nicht. Ihr Alter verlängert keine im Quellcode eingebaute Übergangsfrist.

Lokale Importmodule sind ausdrücklich `persistence/bridge.rs`,
`BridgeVaultMigration.kt` und `BridgeDevicePreferences.kt`; im Runner entfallen
die Übernahmezweige für 36/37. Die gespeicherten inerten Zustellhistorien bleiben
auch nach Entfernung dieser Importer erhalten. PostgreSQL-Übernahmen unter
Schema 188 werden in derselben zweiten Stufe entfernt. Die Versionsprüfungen
und die aktuellen Schema-Neuanlagen bleiben bestehen.
