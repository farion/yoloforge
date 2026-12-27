# Android-App-Logs

- Die lokalen GUI-Diagnosen liegen dauerhaft in `app-logs.db` im privaten
  App-Speicher. Factory- und Runner-Verläufe werden dort nicht gespeichert.
- Androids SQLite-Implementierung schreibt Einträge und entfernt ältere Einträge
  in derselben Transaktion. Erhalten bleiben die letzten 2.000 Meldungen mit
  jeweils höchstens 4.096 Zeichen.
- Lesen und Schreiben laufen über eine eigene prozessweite FIFO-Warteschlange
  außerhalb des UI-Threads, unabhängig von Factory-Verbindung und Activity-Lebensdauer.
  Ausnahme: Der prozessweite Android-Exception-Handler schreibt einen Absturzbericht
  synchron vor dem Beenden, da eine Warteschlange beim Prozessende verloren gehen kann.
- Bekannte aktive Anmeldetokens sowie erkennbare Zugangsdaten, Authentifizierungs-
  und Cookie-Header werden vor Anzeige und Speicherung entfernt.
- Download: **Log → GUI → ⋯ → Log exportieren → Speichern …**. Im Android-
  Dateidialog beispielsweise **Downloads** auswählen. Der bestehende Export
  berücksichtigt die aktuelle Quellenauswahl und bietet optional Anonymisierung.
- Der Export wartet auf das anfängliche Einlesen der gespeicherten App-Logs.
  Entwicklermodus, ADB und zusätzliche Speicherberechtigungen sind nicht nötig.
- Die Speicherung beginnt mit der entsprechend aktualisierten App. Frühere,
  nur im Speicher gehaltene Meldungen sind nach einem Prozessende verloren.
  System-Logcat und Android-System-Absturzberichte sind nicht Teil dieses Logs.
- Nicht abgefangene Java-/Kotlin-Fehler aller App-Threads erscheinen nach dem
  Neustart als **[App-Absturz]** im GUI-Log. Der Bericht enthält App-Version,
  Android-Version/SDK, Hersteller/Modell, Exception-Klassen und begrenzte Stacktraces
  mit der tiefsten Ursache zuerst. Exception-Nachrichten und frei benannte Threads
  werden wegen möglicher Zugangsdaten oder Prompt-Inhalte nicht übernommen.
  Für die technischen Details beim Export **Anonymisieren ausschalten**; der
  anonymisierte Export enthält weiterhin ausschließlich technische Kategorien.
- Es gibt keinen automatischen Upload. Der bisherige Android-Exception-Handler
  erhält immer den ursprünglichen Fehler, auch wenn die Speicherung fehlschlägt.
  Ein voller Datenträger oder erschöpfter Speicher kann den Bericht verhindern.
  Native Abstürze, ANRs und vom Betriebssystem beendete Prozesse ohne Java-Exception
  werden von diesem Handler nicht erfasst.
- App-Daten löschen oder Deinstallieren entfernt die privaten Logs; die App
  erlaubt keine Android-Backups ihrer Daten. Bereits exportierte Dateien bleiben
  am gewählten Speicherort.
