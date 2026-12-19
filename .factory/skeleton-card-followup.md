# Skeleton-Karten: Follow-up

## Änderungen

- Desktop und Android unterscheiden jetzt Intent- und Chat-Platzhalter.
- Intents: abgerundete Pill oben links, zwei dünne Textzeilen und fünf gleich große, gleichmäßig verteilte Kreise unten rechts.
- Chats: je eine Pill oben links und rechts, zwei dünne Textzeilen; kein dicker Statusplatzhalter unten.
- Desktop verwendet dieselben Varianten beim ersten Laden, bei Archiv-/Suchwechseln und beim Nachladen am Listenende. Andere Karten-Platzhalter bleiben unverändert.
- Neue Geometrietests in `crates/factory-gui/src/skeleton.rs` und Pixeltests in `android/app/src/androidTest/java/dev/yoloforge/mobile/ContentSkeletonTest.java` prüfen schmale und breite Karten.

## AgentNavigationTest

Die aktuelle Datei verwendet bereits öffentliche Android-APIs: `ImageView.getColorFilter()` wird auf einen `Paint` angewendet und die tatsächliche Farbe über ein gerendertes Bitmap geprüft. Die referenzierten FactoryStyle-Methoden existieren. Java-17-Kompilierung und beide Testfälle sind erfolgreich. Es waren keine weiteren Änderungen an dieser Datei oder ihren Erwartungen notwendig.

## Prüfung

- Rust-Syntaxprüfung mit `rustfmt --edition 2021 --emit stdout` erfolgreich. Native Rust-Testausführung benötigt auf diesem Runner weiterhin den fehlenden MSVC-Linker `link.exe`.
- Java-Quellen und die beiden betroffenen Testklassen wurden mit Temurin 17.0.21.1+2, UTF-8, `--release 17`, `-Xlint:deprecation` und `-Werror` erfolgreich kompiliert.
- Gezielter JVM-Lauf mit Robolectric 4.16, Android API 29 und nativer Grafik: **4 Tests erfolgreich, 0 fehlgeschlagen**:
  - `AgentNavigationTest.agentButtonsAreNeutralWhileAddActionsRemainPrimary`
  - `AgentNavigationTest.workingIconFadesWithoutRestartingOnEveryRefreshAndStopsWhenIdle`
  - `ContentSkeletonTest.chatCardsHaveTwoTopPillsAndNoBottomStatusElement`
  - `ContentSkeletonTest.intentCardsHaveOneTopPillAndFiveBottomRightIcons`
- Das isolierte Prüfprojekt liegt unter dem ignorierten `.test-toolchain/agent-navigation`. Es nutzt die Original-Java-Quellen und Testdateien. Ohne APK-Ressourcenaufbereitung dienen generierte R-Symbole zur Kompilierung; ausschließlich der Ladehinweis wird für diesen Geometrie-Testlauf auf `android.R.string.untitled` abgebildet.
- Wegen des knappen Speicherplatzes enthält das lokale native Runtime-Archiv nur die unveränderte Windows-Bibliothek und die benötigten Ressourcen; zusätzliche CJK-Schriftgewichte und Bibliotheken anderer Plattformen wurden aus diesem Testarchiv weggelassen. Die Tests zeichnen Formen, keine Schrift.
- Abschlusskommando im isolierten Projekt: `test -x compileJava -x compileTestJava --tests dev.yoloforge.mobile.AgentNavigationTest --tests dev.yoloforge.mobile.ContentSkeletonTest`. Die bereits erfolgreiche Kompilierung wurde dabei nicht wiederholt.
- Abschlussausgabe: `BUILD SUCCESSFUL in 10s`.
- Abschlusslog: `.factory/skeleton-card-java17.log`. Temporäre JDK-/SDK-Downloads und native Runtime-Dateien dieses Prüflaufs wurden anschließend entfernt, um den Speicherplatz wieder freizugeben.
- Keine Factory-Dienste, Benutzer-GUIs, Datenbanken oder Emulatoren gestartet.

Kein Commit erstellt, nichts gepusht oder gemergt.
