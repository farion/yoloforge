# Projektgedächtnis (Entwicklungsstand nach v0.1.1)

Wissensnotizen sind unveränderliche Aussagen mit Titel, Inhalt, Quelle, optionalem
Quellauftrag, Projekt, optionalem Ticket und optionalem exakten Branchnamen.
Die Factory validiert, dass Ticket und Quellauftrag zum Projekt gehören. Bei
branchgebundenen Notizen muss ein angegebener Quellauftrag ebenfalls von genau
diesem Workstream-Branch stammen. Freie Quellenangaben sind vom Operator
bereitgestellte Referenzen, kein automatisch verifizierter Beweis.

```sh
yoloforge knowledge add --project PROJEKT-UUID --title "Deployment" \
  --content "Installation erfolgt durch das Ansible des Betreibers." \
  --source "Betreiberentscheidung" --priority 9

yoloforge knowledge list --project PROJEKT-UUID
yoloforge knowledge show NOTIZ-UUID
yoloforge knowledge context --project PROJEKT-UUID --ticket TICKET-UUID --budget-bytes 8192
yoloforge knowledge retire NOTIZ-UUID --expected-revision 1

yoloforge knowledge add --project PROJEKT-UUID --branch factory/STREAM-UUID \
  --title 'Lokale Teststrategie' --content 'Tests auf diesem Branch mit ...' \
  --source 'Review des Workstreams'
yoloforge knowledge context --project PROJEKT-UUID --branch factory/STREAM-UUID

yoloforge knowledge add --project PROJEKT-UUID --branch factory/STREAM-UUID \
  --title 'Korrigierte Teststrategie' --content 'Stattdessen ...' \
  --source 'Neuere Review-Entscheidung' \
  --supersedes ALTE-NOTIZ-UUID --supersedes-revision 1
```

`add` akzeptiert optional `--ticket`, `--source-command`, `--branch`,
`--supersedes` mit `--supersedes-revision` und `--request-id`.
`retire` akzeptiert ebenfalls `--request-id`. Ein identischer Request kann sicher
wiederholt werden, ein veränderter Payload mit derselben ID wird abgewiesen.
Retirement erhält Inhalt und Quellen, erhöht die Revision und entfernt die Notiz
aus zukünftiger Kontextauswahl. Mit `--supersedes` erfolgen neue Notiz und
Stilllegung der bisherigen Aussage **atomar**. Projekt, Ticket und Branch-Scope
müssen gleich bleiben. Nur die aktuelle Revision einer aktiven Notiz kann ersetzt
werden; bei konkurrierenden Korrekturen gewinnt genau eine. `supersedes` und
`superseded_by` verknüpfen beide unverändert erhaltenen Inhalte. Automatische
semantische Widerspruchserkennung und -auflösung fehlen noch.

## Projektwissen in Agentensitzungen

Neue Intents erlauben standardmäßig den Zugriff auf Projektwissen. In Desktop
und Android lässt er sich über **Projektwissen hinzufügen** ausschalten; per API
mit `include_project_knowledge: false`. Beim Bearbeiten lässt ein fehlendes Feld
die bisherige Einstellung unverändert. Eine Abwahl gilt nur für den jeweiligen
Intent und bleibt in seinem Entwurf erhalten; der nächste neue Intent startet
wieder mit freigegebenem Tool. Bestehende Intents behalten ihre Einstellung.

Agenten und ihre Subagenten rufen Wissen bei Bedarf mit dem schreibgeschützten
Tool `factory_project_knowledge` ab. Es gibt keinen Auswahlauftrag und keine
automatische Übernahme von Notizen in neue Prompts. Das Tool akzeptiert entweder
`{"query":"Teststrategie"}` (Teilstringsuche in Titel und Inhalt) oder
`{"id":"NOTIZ-UUID"}`. Es liefert höchstens sechs aktive Notizen mit ID, Titel,
Inhalt und Quelle in insgesamt höchstens 8192 UTF-8-Bytes. Gekürzte Inhalte sind
gekennzeichnet. Keine Treffer und technische Fehler werden getrennt gemeldet.

Die Factory bestimmt Projekt, Intent und Branch aus dem laufenden Auftrag.
Bewertungsrollen verwenden den autorisierten Ziel-Workstream statt ihres eigenen
Checkouts. Agenten können den Gültigkeitsbereich nicht selbst angeben. Tickets und
Branches müssen exakt passen; es gibt keine Wildcards und keine Vererbung vom
Basisbranch. Ohne eindeutige Intent-Zuordnung gibt es keine ticketgebundenen
Notizen. Für deaktivierte Intents ist das Tool nicht verfügbar.

Die CLI-Kontextvorschau bleibt unabhängig davon verfügbar. Ohne `--branch`
enthält sie keine branchgebundenen Notizen. Die Kontext-API erlaubt 0–16384 Bytes.

`list` zeigt die neuesten 200 Notizen einschließlich stillgelegter Notizen.
`show` liest eine bestimmte Notiz per ID auch außerhalb dieses Listenfensters;
damit lassen sich die Verweise auf Vorgänger und Nachfolger nachverfolgen.
Alle erfolgreichen Änderungen erzeugen dauerhafte Ereignisse; die Notizen liegen
in einer eigenen Tabelle und sind nicht Teil der regelmäßig geladenen Snapshots.
Branch-Gültigkeit und Ablösung benötigen DB-Schema 12. Alte kuratierte Notizen
ohne Branch bleiben projektweit gültig. Frühere automatische Supervisor-Notizen,
deren Gültigkeit noch nicht auf einen Branch beschränkt war, werden bei der
Migration mit erhöhter Revision stillgelegt: Inhalte, Quellverweise und
Bewertungsprovenienz bleiben erhalten; das Ereignis
`knowledge.retired_for_scope_migration` dokumentiert dies. Bereits gespeicherte
Auftragsprompts bleiben unverändert. Ältere Server verweigern dieses neuere Schema;
ein Downgrade benötigt die passende Sicherung.

API:
- `POST /v1/knowledge`: anlegen (`CreateKnowledge`), optional
  `branch: "factory/..."`, `supersedes: {id, expected_revision}`.
- `GET /v1/knowledge/{id}`: vollständige einzelne Notiz mit Provenienz.
- `POST /v1/knowledge/{id}/retire`: revisionsgeschützt stilllegen.
- `GET /v1/projects/{id}/knowledge`: begrenzte Liste.
- `GET /v1/projects/{id}/context?ticket=UUID&branch=BRANCH&budget_bytes=8192`: Auswahlvorschau.

Admin-/Operator-Credentials dürfen diese Endpunkte verwenden. Das Sitzungstool
verwendet stattdessen eine auf den aktiven Auftrag begrenzte Leseberechtigung.
