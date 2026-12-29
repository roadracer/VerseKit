# Datenschutz

**Deutsch** · [English](PRIVACY.en.md)

HoboKit ist die Hobo-Security-Ausgabe von VerseKit. Für die lokalen Funktionen brauchst du kein Konto. HoboKit übermittelt keine Nutzungsstatistiken.

## Lokale Daten

HoboKit liest die Logs, Steuerungsdateien und Spieldaten von Star Citizen für Funktionen wie Baupläne, Aufträge und Statistiken. Das RSI-Handle und die Kontonummer aus den Logs dienen dazu, lokale Daten dem richtigen Spieler zuzuordnen. Die jeweiligen Funktionen können auch Spieldateien wie die Steuerungsdateien und `user.cfg` bearbeiten.

Der Datenordner heißt standardmäßig `VerseKit` und liegt in deinen Dokumenten. Den Speicherort kannst du unter Einstellungen › Spiel & Daten › Installation & Pfade ändern. Dort liegen deine Einstellungen, Sammlung, Aufträge, Statistiken, Lager, Hangar, lokale Diagnosedaten und gespeicherte Scannerbilder. Testkanäle haben ihren eigenen Datenbereich. Sicherungen und Dateien zur Vorbereitung von Updates bleiben lokal. Außerhalb des Datenordners verwendet HoboKit kleine Zeiger- und Sperrdateien. Wenn du Autostart einschaltest, kommt ein Eintrag in den Starteinstellungen deines Systems hinzu.

Das Windows-Overlay gleicht Tastendrücke per Raw Input mit seinen Tastenkürzeln ab. Es hält die gerade gedrückten Tasten im Arbeitsspeicher und zeichnet keine Texteingaben auf. Bildschirmfunktionen wie der Signaturscanner und das Auslesen der Raffinerie lesen das Spielfenster, wenn die Funktion aktiv ist und das Spiel im Vordergrund steht. Gespeicherte Bilder bleiben im Datenordner.

Wenn die Spieltelemetrie eingeschaltet ist, liest HoboKit sie vom Spiel auf demselben Rechner. Gespeicherte Flug- und Kontodaten liegen lokal in `telemetriebuch.json`. Eine Passphrase für die Spieltelemetrie liegt im Anmeldedatenspeicher des Systems. Die Plugins für Stream Deck und Touch Portal kommunizieren mit HoboKit über die Loopback-Schnittstelle desselben Rechners.

## Downloads und Organisation

HoboKit prüft über die GitHub Releases des Forks, ob ein Update verfügbar ist. Nach deiner Bestätigung lädt es den signierten Release vom Download-Dienst von GitHub. Bei diesen Anfragen fallen die üblichen Verbindungsdaten an, darunter deine IP-Adresse.

Die optionale Verbindung zu Hobo Security nutzt den HTTPS-Server der Organisation. Der Server stellt den Zugang aus, nachdem du die Verbindung bestätigt hast. Wenn du eine Organisationsfunktion nutzt, kann HoboKit geteilte Lagerbestände, Baupläne und Aufträge abrufen. Beim Teilen deines Lagerbestands oder deiner Baupläne gehen die dafür angezeigten Daten an die Organisation. Die Zugangsdaten liegen in deinem Benutzerprofil und sind von Sicherungen und Fehlerberichten ausgeschlossen.

Bei aktiver Gruppentelemetrie wird ein laufender Quantumflug ohne Ziel oder Koordinaten gemeldet. Die Freigabe des aktuellen Ortsnamens ist separat einstellbar.

In einer Gruppe sendet HoboKit die Klassen der getragenen Ausrüstung aus Game.log nur zu Fuß, bei aktiver Telemetrieübertragung und mit gesonderter Zustimmung an den Gruppenserver. Die Zustimmung gilt nur für die aktuelle Sitzung. Protokollzeilen und Gegenstandsnummern werden dabei nicht übertragen.

## Öffentliche Fehlerberichte

Das Formular zeigt alles, was gesendet wird: Titel, Beschreibung und erwartetes Ergebnis, HoboKit-Version, Plattform und App-Sprache sowie Diagnosedaten. Diese umfassen System- und Spielumgebung, Zustand der Installation, vom Standard abweichende Einstellungen, angeschlossene Geräte, letzte Programmschritte, Fehler und Abstürze. HoboKit schwärzt bekannte Namen, Pfade und Zugangsdaten und lässt deinen Meldernamen weg. Dateien und Bildschirmfotos werden nicht beigefügt. HoboKit sendet den Bericht erst an das Hobo-Security-Relay, wenn du „Senden“ wählst. Der veröffentlichte Bericht ist für alle sichtbar. Prüfe ihn deshalb vorher auf personenbezogene Angaben.

Das optionale Sitzungsprotokoll hält bis zu 8.192 Ereignisgruppen der letzten 30 Minuten im Arbeitsspeicher. Eine Gruppe umfasst bis zu 20 identische aufeinanderfolgende Abfragen. Die separate Vorschau verfällt 30 Minuten nach ihrer Erstellung. Es erfasst Fehlercodes, vorläufige Teilnehmernummern, Verbindungsstatus, Datenablauf und ob FPS, Gesundheit und Ort vorliegen. Namen, genaue Orte, Gesundheitswerte, Chat, Pfade und Zugangsdaten bleiben außen vor. Prüfe den Zeitraum in der Vorschau und setze das Häkchen, um diesen Stand in die öffentlichen Diagnosedaten aufzunehmen. Entferne das Häkchen, um das Protokoll vor dem Senden wegzulassen. Beim Beenden wird das Protokoll im Arbeitsspeicher verworfen.

Das Relay unter `https://orga.hobosec.space/api/hobokit/v1/issues` veröffentlicht den Bericht über eine GitHub App in den öffentlichen [Issues von roadracer/VerseKit](https://github.com/roadracer/VerseKit/issues). Es gibt die Issue-Nummer an HoboKit zurück. Du kannst einen Bericht direkt in HoboKit abschicken, ohne dich bei GitHub anzumelden.

Zur Begrenzung von Missbrauch verwendet das Relay deine IPv4-Adresse oder dein IPv6-/64-Netz. Die Datenbank speichert mit einem geheimen Schlüssel erzeugte Prüfsummen der Adresse beziehungsweise des Netzes und des Berichtsinhalts, den Zeitpunkt der Einreichung und den Veröffentlichungsstatus sowie gegebenenfalls die Issue-Nummer. Rohe Adressen und Beschreibungen werden in dieser Datenbank nicht gespeichert. Einträge, die mindestens 24 Stunden alt sind, werden beim Verarbeiten eines weiteren Berichts gelöscht. Diese Frist gilt für die Datenbank des Relays. Das Issue bleibt öffentlich auf GitHub, bis es dort entfernt wird.

## Kontakt

Hilfe und Fragen zum Datenschutz über den [Hobo-Security-Discord](https://discord.gg/K8ECyhf4). Sicherheitsprobleme kannst du vertraulich über das [Formular für Sicherheitshinweise des Repositorys](https://github.com/roadracer/VerseKit/security/advisories/new) melden.
