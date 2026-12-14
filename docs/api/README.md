# HTTP-APIs und Swagger UI

## Öffnen

Vom Repository-Stamm:

```sh
python3 -m http.server 8090 --bind 127.0.0.1 --directory docs/api
```

Dann **http://127.0.0.1:8090/** öffnen. Nicht per `file://`: Browser blockieren
das Laden der JSON-Dateien. Es werden ausschließlich die Dateien in `docs/api`
bereitgestellt, keine Factory-Daten. Der Dokumentationsserver startet keine
Factory-Dienste. Swagger UI und Spezifikationen funktionieren ohne Internet.

Im Auswahlfeld oben stehen:

| Spezifikation | Anbieter / Umfang |
| --- | --- |
| [factoryd.openapi.json](factoryd.openapi.json) | Factory-Verwaltung, Desktop-/Android-Clients, Runner-Protokoll, SSE, MCP-OAuth und MCP-HTTP-Relay |
| [model-gateway.openapi.json](model-gateway.openapi.json) | Separat authentifizierter Modellkatalog und Provider-kompatible Modell-Proxys desselben `factoryd` |
| [factory-gui.openapi.json](factory-gui.openapi.json) | Temporärer lokaler HTTP-OAuth-Callback der Desktop-GUI |
| [opencode.openapi.json](opencode.openapi.json) | OpenCode-Service: Upstream-HTTP-Vertrag, siehe Versionshinweis unten |

`factory-runner`, `factory`/`yoloforge` und die Android-App sind
HTTP-Clients, keine eigenen REST-Server. Die GUI ist ebenfalls HTTP-Client,
öffnet aber während einer MCP-OAuth-Anmeldung den HTTP-Callback
`http://127.0.0.1:52818/mcp-oauth/callback` für höchstens zehn Minuten.
Dieser ist separat dokumentiert und kein dauerhaft verfügbarer REST-Dienst.
Die optionale Runner-Steuerung
(`crates/factory-runner/src/control.rs`) spricht ein authentifiziertes
TCP-Zeilenprotokoll (`ping`/`stop`), **kein HTTP**. SQLite/PostgreSQL und
SSH-/Git-Transport sind ebenfalls keine REST-APIs. Lokales und zentrales
OpenCode verwenden dieselbe HTTP-API; kein zweites Duplikat nötig.

## Sicherheit und Ausprobieren

- Factory-Verwaltungsrouten: `Authorization: Bearer …` und
  **`x-factory-protocol: 1`**, auch für `/v1/health`.
  `/healthz`, `/mcp-oauth/callback` und `/mcp-oauth/client.json` sind öffentlich.
- Runner-Routen prüfen zusätzlich Gerätebindung, Ownership und gegebenenfalls
  `x-factory-runner-registration` aus der aktuellen Registrierung.
- Modell-Gateway: Modellschlüssel bzw. freigegebener Runner-Gerätetoken;
  kein Protokollheader. Ein Operator-/Admin-Verwaltungstoken ist kein Modellschlüssel.
- `/mcp-runtime/…`: auf Runner, Command und Registrierung begrenzter MCP-Lease-
  Bearer aus dem Lease-Endpunkt, nicht der Factory-Verwaltungstoken.
- `/project-knowledge-runtime/…`: auf den aktiven Auftrag begrenzte
  Leseberechtigung für das verwaltete Projektwissen-Tool; kein Protokollheader.
- OpenCode verwendet eigene Zugangsdaten (bei verwalteten Instanzen HTTP Basic,
  Benutzer `opencode`). Keine persönlichen Tokens in diese Dateien schreiben.

„Try it out“ ist absichtlich deaktiviert: `factoryd` bietet keine CORS-
Freigabe für einen separaten Dokumentations-Origin. Außerdem können Aufrufe
Aufgaben starten, Daten löschen oder Kosten verursachen. Für bewusstes
Ausprobieren einen vertrauenswürdigen **Same-Origin-Proxy** für Dokumentation
und Ziel-API einrichten, die `servers`-URL anpassen und in
`swagger-initializer.js` gezielt `supportedSubmitMethods` freigeben. Keine
pauschale CORS-Freigabe an Produktivdiensten aktivieren.
Swagger UI persistiert keine Zugangsdaten und verwendet keinen externen Validator.
SSE-Verbindungen bleiben offen; für Live-Streams besser einen HTTP-Client verwenden.

Beispiel für einen ausdrücklich lesenden Aufruf:

```sh
curl -H "Authorization: Bearer $FACTORY_TOKEN" \
  -H 'x-factory-protocol: 1' http://127.0.0.1:8080/v1/health
```

## Stand, Generierung und Grenzen

Die beiden Factory-Spezifikationen werden aus den registrierten Axum-Routen,
Handler-Extractors und Rust-Wire-Typen erzeugt. Die GUI-Spezifikation beschreibt
den manuell geprüften Callback-Vertrag und übernimmt seine URL aus dem Rust-Code:

```sh
python3 docs/api/generate.py
python3 docs/api/generate.py --check
python3 -m unittest discover -s docs/api -p 'test_*.py'
```

Vollständige OpenAPI-3.1-Validierung zusätzlich mit `openapi-spec-validator`:

```sh
uv run --with openapi-spec-validator python -m openapi_spec_validator docs/api/factoryd.openapi.json
uv run --with openapi-spec-validator python -m openapi_spec_validator docs/api/model-gateway.openapi.json
uv run --with openapi-spec-validator python -m openapi_spec_validator docs/api/factory-gui.openapi.json
uv run --with openapi-spec-validator python -m openapi_spec_validator docs/api/opencode.openapi.json
```

Der Generator erfasst Pfade/Methoden, JSON-Requests, Query-Parameter,
Protokoll-/Registrierungsheader, Serde-Strukturen und -Enums sowie direkt
typisierte Store-Antworten. `x-rust-source` und `x-rust-handler` verweisen auf
die Implementierung. Dynamische bzw. speziell zusammengesetzte JSON-Antworten
bleiben bewusst offen, statt einen erfundenen Vertrag zu versprechen.
Eigene Serializer und fachliche Validierungen sind weiterhin in Rust
verbindlich; dies ist keine automatisch generierte Client-Kompatibilitätsgarantie.
Axum-Extractor-Fehler können Klartext liefern, Factory-Fachfehler `ApiError`.
Der MCP-Relay reicht auch leere Upstream-Fehlerantworten durch.

OpenCode ist eine externe Komponente. Die mitgelieferte Spezifikation ist ein
Snapshot der [offiziellen Upstream-Spezifikation](https://opencode.ai/docs/openapi.json),
abgerufen am **2026-12-04**; deren interne Vertragsversion ist `0.0.1`.
Sie ist **nicht als exakter Export der im Repository gepinnten OpenCode-Version
2.4.1 verifiziert**. Insbesondere experimentelle Endpunkte können abweichen.
Der verbindliche Vertrag einer konkreten Installation ist deren `/openapi.json`.
Bei einem Upgrade diesen Export aktualisieren und die Abweichungen prüfen.
Der Snapshot wird nicht durch `generate.py` überschrieben.
Importieren eines bereits gespeicherten Exports:

```sh
python3 docs/api/import-opencode.py /tmp/opencode/export.json \
  --source 'OpenCode 2.4.1 instance export' --date 2026-12-04
```

Der Import ergänzt die konfigurierbare Loopback-URL und HTTP-Basic-Authentifizierung
verwalteter Instanzen und entfernt doppelte Top-Level-Tag-Deklarationen des
Upstreams (sonst ungültiges OpenAPI). Routen und Schemas bleiben erhalten.

Swagger UI **5.31.0** liegt unter `vendor/` (Apache-2.0; LICENSE und NOTICE
liegen bei). Reproduzierbar mit Prüfung der npm-Archiv-SHA-512 erneuern:

```sh
python3 docs/api/fetch-swagger.py
```
