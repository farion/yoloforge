# Direct-Start messen

Das Warmstart-Ziel ist **2–3 Sekunden vom Klick auf „Senden“ bis zur Zustellung des eigenen Prompts in OpenCode**. Ein HTTP-Receipt für die Inbox ist noch keine Zustellung. Die Messung endet erst an der nativen Nachricht mit der erwarteten ID und dem überprüften Inhalt.

Für eine vergleichbare Messung: einen verbundenen Runner mit vorbereitetem Repository-Cache und warmem OpenCode verwenden, mehrere neue Chats ohne Anhänge starten und zuerst ohne MCPs messen. Eine zweite Serie mit den üblichen MCPs getrennt auswerten. Kaltstarts, pausierte Projekte und bereits belegte Sessions nicht in die Warmstart-Serie mischen.

Die Logzeilen `direct_start` enthalten IDs und Zeitpunkte, aber keinen Prompt, keine Dateinamen und keine MCP-Zugangsdaten. Auf Android stehen sie unter dem Logcat-Tag `YoloForge`, auf Desktop und Runner in der Prozessausgabe. `command` verbindet `sent`, `delivered` und `visible`; über `stream` lässt sich der vorbereitende Git-Auftrag dem Agent-Auftrag zuordnen.

| Anteil | Messpunkte |
| --- | --- |
| Runner-Wartezeit | Je Auftrag `pickup_ms − queued_ms` (`pickup`). Bei einem neuen Chat fallen Git-Auftrag und Agent-Auftrag getrennt an; für Wiederholungen die erste Aufnahme je Auftrag verwenden. |
| Bearbeitung | Aufnahme bis Bestätigung (`ack_ms − pickup_ms`) getrennt von Git- und Agent-Pass (`pass_ms` bei `workspace_result` und `running`, monotone Uhr, einschließlich der Bestätigung). Bei Wiederholungen markieren, dass der Agent-Pass nicht die gesamte Startdauer umfasst. |
| Native Zustellung | `native_ms − sent.at_ms`; fehlt der native Zeitstempel, ist `delivered.observed_ms` der spätere Eingang der Bestätigung beim Runner und damit eine Obergrenze. |
| Anzeigeverzögerung | `visible.at_ms − delivered.observed_ms`: Zeit ab bestätigter Nachricht bis zum Status in der UI-Datenansicht. Dies umfasst Factory-Rückmeldung und Client-Aktualisierung, nicht das Zeichnen des nächsten Frames. |

Für die Übergabe vom Git-Auftrag an den Agent-Auftrag zusätzlich `pickup.pickup_ms` des Agent-Auftrags minus `workspace_result.at_ms` vergleichen (gleicher `stream`). Das schließt die Ergebnismeldung an die Factory ein. Sobald sie bestätigt ist, fragt der Runner einmal sofort nach dem passenden Agent-Auftrag, noch vor Archivpflege und anderen Hintergrundarbeiten. Ist kein passender Auftrag freigegeben, läuft die normale Planung weiter.

Für Differenzen zwischen Geräten müssen deren Uhren synchronisiert sein. Die Logpunkte lassen sich unabhängig von den sichtbaren Startschritten auswerten: Kurze Schritte dürfen ausfallen, weil Statusmeldungen zusammengefasst werden und die Arbeit nicht auf die Anzeige wartet.
