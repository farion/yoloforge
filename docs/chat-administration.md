# Schreibende Chat-Verwaltung

Native Werkzeuge `factory_admin_context` und `factory_admin_manage` verwenden
die bestehende Factory-Verbindung, **kein MCP**. MCP-Ausfälle ändern weder
Werkzeugzugriff noch Chat-Zustellung. Die Werkzeuge sind nur in direkten Chats
verfügbar, nicht in Unteragenten oder Factory-Rollen.

## Intent-Erstellung und Voraussetzungen

Nur auf ausdrücklichen Nutzerauftrag im laufenden Chat. Vorschläge weiterhin über das bearbeitbare Folgeformular. Ein Sammelauftrag genügt: in Abhängigkeitsreihenfolge je Intent einen Aufruf mit eigener stabiler `request_id` ausführen. Bei erneuter Zustellung identisch wiederholen. Die UUID aus `result.id` als Voraussetzung der nächsten Aufrufe verwenden. `factory_list_intents` liefert bestehende UUIDs, `factory_list_runners` die Runner, `factory_admin_context` liefert `project`, `model_accesses` mit `details[model_id].variants` und `project_mcps`. Bei gesetztem Grant braucht die Anlage `intents` für `*`.

`factory_admin_manage` erhält `request: {reason, operation}`. Beispiel für `operation` (UUIDs ersetzen):

```json
{"action":"create_intent","body":{"title":"Titel","description":"Aufgabe","acceptance_criteria":"Kriterien","settings":{
  "depends_on":[],"implementer":{"access_id":"Zugang","model_id":"Modell"},"reasoning":{"mode":"variant","id":"Variante"},"local_mcps":[],
  "submission":{"draft":false,"runner_selection":{"runner_id":null},"include_project_knowledge":true,"grill_me":false,"files":[],
    "task":{"project_id":"Projekt-UUID","request_id":"neue UUID","expected_revision":0,"id":null,"prompt":"","images":[]}}}}}
```

`draft:true` speichert einen Entwurf. Auto Runner = null, sonst Runner-UUID. Modellstandard: `implementer:null`, `reasoning:{"mode":"inherit"}`. `prompt` leer lassen, er wird aus den drei Pflichttexten gebildet.
`factory_admin_context(intent)` liefert `intent.dependencies` und `intent.revision`. Zum Hinzufügen/Entfernen vollständige neue Liste mit `operation: {action:"set_dependencies",resource:Intent-UUID,body:{request_id,expected_revision,depends_on:[UUID,...]}}` speichern. Keine fremden Projekte, Selbstbezüge oder Zyklen.

## Freigabe

Bestehende und neue Chats dürfen auf ausdrücklichen Nutzerauftrag im eigenen Projekt
`create_intent`, `set_dependencies`, `message_intent`, `control_intent`, `edit_intent`, `cancel_intent`, `delete_intent`, `retry_intent`
und `intent_action` mit `requeue` oder `implement` verwenden (`default_intent_access`).
Ein explizit konfigurierter Grant ersetzt diesen Standard, auch bei Widerruf.
Für zusätzliche Rechte oder Einschränkungen gilt: Ein Factory-Admin
liest `GET /v1/projects/{project}/chat-admin/{root}` und setzt ausdrücklich
`PUT` auf derselben URL (reguläre Geräteauthentifizierung, Protokollheader
`x-factory-protocol: 2`). `{root}` ist die Command-ID der Chat-Stammsession,
nicht die OpenCode-Session-ID. Der Body ist:

```json
{
  "request_id": "<neue UUID>",
  "expected_revision": 0,
  "reason": "Betriebsreparaturen in diesem Projekt",
  "permissions": [
    {"capability": "intents", "resource": "<Intent-UUID>"},
    {"capability": "transitions", "resource": "<Stream-UUID>"},
    {"capability": "sessions", "resource": "<Command-UUID>"}
  ]
}
```

Leere `permissions` widerrufen alle Rechte. `resource: "*"` gilt für alle
Ressourcen **des Chat-Projekts**, niemals für andere Projekte.
`project_settings` erlaubt Projektpause, Sessionlimit und Scheduler-Konfiguration.
`factory_models` mit `resource: "*"` ist eine **gesonderte globale Freigabe**
für Factory-Modellkonfiguration einschließlich Rollen und Modellzugängen.
Diese beiden Einstellungsrechte verwenden ausschließlich `resource: "*"`.
`grants` erlaubt Verwaltung anderer Chat-Freigaben im selben Projekt; nur Rechte
des aufrufenden Chats können weitergegeben werden, niemals `grants` selbst.
Ein Chat kann seine eigene Freigabe nicht verändern. Die Admin-API bleibt der
Weg zur Erstfreigabe, Rechteerweiterung und Selbst-Widerruf.

Berechtigungen werden serverseitig bei jedem Aufruf geprüft, auch vor der
Wiedergabe eines gespeicherten Ergebnisses. Die lokale Werkzeugregistrierung
ist keine Autorisierung. Runner, Registrierung, aktiver Chat-Kontext,
Projekt und konkrete Zielressource werden serverseitig zugeordnet.

## Werkzeugaufrufe

`factory_list_intents` mit `query: {bucket: "active", q: "NOCA-27"}` verwenden,
den Schlüssel exakt abgleichen und die Intent-UUID als `intent` an `factory_admin_context`
geben. `intent.execution` nennt Rolle, `command_id`, `stream_revision` und `control`.
Nur den gewünschten aktiven Lauf adressieren. Für `factory_admin_manage` die Felder
`reason` (konkreter Nutzerauftrag) und `operation` unter `request` senden.

- `message_intent`: `resource` = Intent-UUID, `body` = `{request_id, command_id, prompt}`.
  Die Anweisung erreicht die reguläre Intent-Warteschlange für den nächsten Modellschritt.
  `queued` bestätigt nur die Aufnahme. Danach `factory_admin_context` mit `intent`
  und `message` = Request-UUID lesen. `intent.delivery` nennt den aktuellen Zustand,
  ggf. Fehler, `delivered_ms` (zugestellt) und `processed_ms` (verarbeitet).
  Nur bestätigte Schritte melden. Kein automatischer Wechsel zu einem anderen Lauf.
- `control_intent`: dieselbe `resource`, `body` = `{request_id, command_id, expected_revision, action}`.
  `expected_revision` ist die `stream_revision`, `action` ist `pause` oder `resume`.
  Angeforderte Übergänge sind erst nach Runner-Bestätigung abgeschlossen.
- `edit_intent`: nur editierbare Aufträge. `body` = `{task: {request_id, id, project_id,
  expected_revision, prompt, images}, draft, files}`. Bestehende Anhänge und Entwurfsstatus
  erhalten. Für laufende Implementierungen die Änderung mit `message_intent` übermitteln.

Bei weiteren Verwaltungsaktionen zuerst `factory_admin_context` aufrufen; optional `stream` oder `grant_root` angeben.
`grant_root` liest die Freigabe und Revision eines anderen Chat-Roots nur mit
passender `grants`-Berechtigung und nur im selben Projekt. Das Ergebnis
enthält aktuelle Rechte, Revisionen, Scheduler-Einstellungen sowie gespeicherte
Containerbindungen und Übergangsbelege. Keine Live-Abfrage an Runner oder Provider.
Intent-Inhalt und offene Fragen liefern die bestehenden Lese-Werkzeuge.

`factory_admin_manage` nimmt `reason` und `operation`:

```json
{
  "reason": "Gleichen festhängenden Containerübergang erneut zustellen",
  "operation": {
    "action": "retry_transition",
    "resource": "<Stream-UUID>",
    "body": {
      "request_id": "<neue UUID>",
      "expected_revision": 12,
      "previous_request": "<vorherige Übergangs-UUID>",
      "expected_proof": {
        "container_id": "<identisch aus factory_admin_context>",
        "started_at": "<identisch aus factory_admin_context>",
        "frozen": true,
        "observed_unix_ms": 123456789
      },
      "reason": "Runner ist wieder erreichbar"
    }
  }
}
```

Alle vier Werte von `expected_proof` unverändert aus dem gespeicherten
`proof`-Objekt übernehmen; auch Zeitstempel und `frozen` nicht selbst setzen.

`body` verwendet die regulären Factory-Protokolltypen aus
`crates/factory-protocol/src/lib.rs`, `models.rs` und `chat_admin.rs`:

| action | resource | body / reguläre Geschäftslogik |
|---|---|---|
| `intent_action` | Intent | `RunIntentAction`: `request_id`, `expected_revision`, `action` = `requeue`, `implement`, `validate`, `merge`. `accept` ist gesperrt. |
| `edit_intent` | Intent | `SubmitTask`: vorhandene `task.id`, fixes `task.project_id`, `task.request_id`, `task.expected_revision`; Anhänge und Entwurfsfreigabe wie im normalen Editor. Keine Chat-Konvertierung. |
| `retry_intent` | Intent | `RetryTask`: `request_id`, `expected_revision`, `previous_command`. Tatsächlicher Wiederanlauf über die vorhandene Retry-Logik. |
| `cancel_intent` | Intent | `request_id`, `expected_revision`. Abbruch und reguläre Runner-Stoppanforderung; kein Löschen/Purgen von Eingaben. |
| `delete_intent` | Intent | `DeleteTask`: `request_id`. Nur auf ausdrücklichen Löschauftrag: reguläres Löschen wie in Desktop und Android, einschließlich dauerhafter Eingabenbereinigung und Runner-Stoppanforderung. Abbruch ist kein Ersatz. Wiederholungen mit identischer Eingabe und Request-ID liefern das gespeicherte Ergebnis. |
| `release_orphan` | Intent | `request_id`, `expected_revision`, `stream`, `expected_stream_revision`. Sicheres Lösen einer verwaisten Zuordnung durch reguläres Neu-Einreihen. |
| `retry_transition` | Stream | `RetryControl`: gleicher Eigentümer/Command, vorheriger Request und identischer Containerbeleg. Runner führt den echten Pause-/Resume-Übergang erneut aus. |
| `control_stream` | Stream | `SetControl`: `request_id`, `expected_revision`, `action` = `pause` oder `resume`. Reguläre Einschränkung gegen manuelles Intent-Pausieren bleibt wirksam. |
| `interrupt_session` | Session-Root-Command | `InterruptSession`: `request_id`, `command_id`. Nur der exakt gewählte Turn dieser Session. |
| `terminate_command` | Command | `RequestTermination`: `request_id`, `expected_stream_revision`, `previous_request`, `runtime`, `reason`. Exakte Containeridentität, kein vorzeitiges Freigeben. |
| `prompt_session` | Session-Root-Command | `PromptSession`: `request_id`, `prompt`, `images`, `files`. Regulärer manueller Intent-Folgeprompt, keine Antwort auf Nutzerfragen. |
| `pause_project` | entfällt | `PauseProject`: `request_id`, `expected_revision`, `paused`. |
| `session_limit` | entfällt | `SetSessionLimit`: `request_id`, `expected_revision`, `max_sessions` (1–16). |
| `configure_scheduler` | entfällt | `SetScheduler`: `request_id`, `expected_revision`, `enabled`, `runner_ids`, `max_parallel`. |
| `factory_models` | entfällt | `SetFactoryModels`: `request_id`, `settings` mit aktueller `settings.revision`. Gesondertes globales Recht erforderlich. |
| `set_grant` | anderer Chat-Root | `SetGrant` wie oben. Keine Selbständerung oder Rechteausweitung über eigene Rechte hinaus. |

## Sicherheit und Ablauf

Alle Schreibaktionen laufen unter derselben regulären Writer-Transaktion wie
GUI-Aktionen. Berechtigung und Projektzuordnung, Revisions-/Eigentümerprüfung,
Geschäftsmutation, Audit-Ereignis und Request-Receipt sind atomar. Ein Fehler
hinterlässt weder Teiländerung noch Erfolgs-Receipt. Identische Request-ID und
identischer Inhalt liefern das gespeicherte Ergebnis; andere Eingabe mit derselben
ID ergibt `request_conflict`. Nach einem Verbindungsabbruch **dieselbe** Request-ID
und Eingabe verwenden, keine neue Reparatur auslösen.

`chat.admin.mutated` protokolliert Chat-Root, Turn-Command, Runner, Registrierung,
Request-ID, Begründung und Operation im Projektlog und bei Intent-Aktionen im Intent-Verlauf. Admin-Freigaben protokollieren
zusätzlich das Admin-Gerät (`null` bei Server-Admin-Token). Delegationen erscheinen
ebenfalls als vollständige Operation im Projektlog. Es gelangen keine
Admin-Geräte- oder Provider-Zugangstokens in den Chat-Arbeitsbereich.

Verwaiste Belegungen werden nur ohne pending/accepted Commands, wartende Prompts,
offene Nutzerfragen, aktive Container, laufende Terminierung oder andere
Intent-Eigentümer freigegeben. Ein terminaler Command allein genügt nicht zum
Lösen einer noch vorhandenen Containerbindung: dafür ist ein bestätigter
`stopped`-Terminierungsbeleg erforderlich. Requeue entfernt über die reguläre
Geschäftslogik die alte Zuordnung und weckt den Scheduler. Laufende Arbeit wird
nicht durch Statusumschreibung als beendet dargestellt.

Fortsetzung, Retry, Neu-Einplanung und manuelle Prompts beantworten oder schließen
keine echten offenen Nutzerfragen. Diese müssen im Originaldialog beantwortet
werden. Ein ausdrücklicher Abbruch darf Arbeit stoppen, ist aber keine Antwort.
Ein erfolgreich angeforderter Runner-Übergang ist noch kein bestätigter Abschluss:
anschließend gespeicherte Übergangsdaten lesen, nicht Erfolg erfinden.

## Fehler und Grenzen

- Fehlende Freigabe, fremdes Projekt, Selbst-Eskalation oder geschützte
  Release-Ausführung: HTTP 403 mit konkreter Meldung.
- Veraltete Revision: HTTP 409 `revision_conflict` mit aktueller Revision.
  Ressource neu lesen, Entscheidung erneut prüfen, neue Request-ID verwenden.
- Geänderte Zuordnung, Command oder Containeridentität: HTTP 409
  `work_conflict`; aktuellen Eigentümer und Containerbeleg lesen.
- Ungültige Eingabe oder fachlich unzulässiger Zustand: HTTP 400 mit Ursache.
- Stillgelegter Chat, abgelaufener Run-Grant oder ersetzte Runner-Registrierung:
  kein aktiver Chat-Zugriff. Verbindungsfehler bedeuten nicht, dass die Aktion
  fehlgeschlagen ist; nur identisch wiederholen.
- **Keine Release-/Deployment-Ausführung**, keine Target-Git-Aufträge und keine
  Steuerung von Release-Agent-Streams. Auch globale Modellrechte erlauben das nicht.
- Keine automatische Nutzerabnahme (`accept`), keine Beantwortung von Fragen.
- Keine beliebigen SQL-, Shell- oder Statussetzbefehle; kein Freigeben aktiver
  oder bloß offline vermuteter Arbeit. Scheduler-, WorkConflict- und
  Statistikimport-Ursachenreparaturen gehören nicht zu diesem Adapter.
- Noch nicht angeboten: Runner-Registrierung/Entfernung/Umbenennung,
  Provider-OAuth, Secrets-/Values-Verwaltung, Projektanlage/-löschung,
  Checkpoint-Upload/Failover und native Chat-Prompt-/Delivery-Optionen.
  Diese bleiben an ihren vorhandenen Verwaltungsendpunkten.
- Freigabeverwaltung erfolgt über dieselbe HTTP-API für Desktop und Android;
  kein plattformspezifischer Freigabedialog. Factory-Einstellungen bleiben
  entsprechend dem bestehenden Produktvertrag außerhalb der Android-Einstellungen.
