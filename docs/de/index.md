---
title: Spielstände auf Linux-PCs und dem Steam Deck abgleichen
description: >-
  Spielstand hält die Spielstände aller Spiele auf deinen Linux-PCs und dem Steam Deck gleich. Jede
  Version bleibt, nichts wird überschrieben. Selbst gehostet, mit Web-Oberfläche.
hide:
  - navigation
  - toc
---

<!-- Die deutsche Fassung von ../index.md: gleiche Anker, dieselben Bilder. Seiten, die es nur auf
     Englisch gibt, sind mit ../ verlinkt. -->

<div class="showcase-hero" markdown>

<p class="showcase-kicker">Spielstände abgleichen, selbst gehostet</p>

# Deine Spielstände, auf jedem PC. { #your-saves-on-every-pc }

<p class="showcase-claim">Spiel am Wohnzimmer-PC, dann auf dem Steam Deck, dann im Büro und mach dort weiter,
wo du aufgehört hast. Jede Version bleibt, nichts wird je überschrieben, eine Web-Oberfläche für alle deine Rechner.</p>

[Loslegen](../installation.md){ .md-button .md-button--primary } [Quellcode auf GitHub](https://github.com/firsttris/spielstand){ .md-button }

<p class="showcase-hinweis" markdown>Linux und Steam Deck, Ludusavi-Manifest, Open Source. [Alle Seiten auf einen Blick](overview.md)</p>

</div>

<div class="showcase-shot showcase-shot--hero" markdown>
![Spielstand: Stardew Valley wurde auf zwei PCs gespielt; beide Stände nebeneinander zum Weiterspielen, die Versionen von jedem Gerät und was sich beim Laden ändert](../screenshots/hero.png#only-light){ width="1440" height="900" }
![Spielstand: Stardew Valley wurde auf zwei PCs gespielt; beide Stände nebeneinander zum Weiterspielen, die Versionen von jedem Gerät und was sich beim Laden ändert](../screenshots/hero-dark.png#only-dark){ width="1440" height="900" }
</div>

<div class="showcase-feature" markdown>
<div markdown>
<span class="showcase-kicker">Übersicht</span>

## Jedes Spiel, auf jedem PC, auf einen Blick { #every-game-on-every-pc-at-a-glance }

Wo jedes Spiel zuletzt gespielt wurde und ob jeder PC aktuell ist; eine Karte mit allem, was dich braucht
(eine Wahl zwischen zwei Ständen, ein älterer Stand, der über einen neueren gelegt wurde, ein Agent zum
Aktualisieren), eine Live-Ansicht, welcher PC gerade was spielt und welche hinterherhinken.

[So funktioniert der Abgleich](../how-it-works.md)
</div>
<div class="showcase-shot" markdown>
![Übersicht aller Spiele mit dem PC, auf dem sie zuletzt liefen, und ihrem Stand](../screenshots/overview.png#only-light){ width="1440" height="900" loading="lazy" }
![Übersicht aller Spiele mit dem PC, auf dem sie zuletzt liefen, und ihrem Stand](../screenshots/overview-dark.png#only-dark){ width="1440" height="900" loading="lazy" }
</div>
</div>

<div class="showcase-feature showcase-feature--flip" markdown>
<div markdown>
<span class="showcase-kicker">Versionen</span>

## Jeder Spielstand, den du je hattest { #every-save-you-ever-had }

Eine Zeitleiste je Spiel mit PC, Spielzeit und Anlass, als Graph gezeichnet: Ein Konflikt ist eine Gabelung beim
gemeinsamen Vorgänger. Benenne, behalte und lade Versionen herunter, und lade jede davon auf jedem PC, mit einer
Vorschau der Dateien, die sich ändern.

[Versionen](../how-it-works.md#versions)
</div>
<div class="showcase-shot" markdown>
![Zeitleiste der Versionen eines Spiels mit den Dateien, die sich beim Laden auf einem PC ändern](../screenshots/versions.png){ width="1440" height="1161" loading="lazy" }
</div>
</div>

<div class="showcase-feature" markdown>
<div markdown>
<span class="showcase-kicker">Sicherheit</span>

## Ein älterer Stand über einem neueren, rückgängig gemacht { #an-older-save-over-a-newer-one-undone }

Bevor etwas auf eine Festplatte geschrieben wird, wird zu einer eigenen Version, was dort lag. Ersetzt auf einem PC
ein älterer Stand einen neueren, merkt Spielstand das und holt den neueren mit einem Klick zurück.

[Ältere Stände über neueren](../how-it-works.md#older-saves-over-newer-ones)
</div>
<div class="showcase-shot" markdown>
![Ein Hinweis: Auf einem PC hat ein älterer Stand einen neueren ersetzt, mit einem Knopf, der den neueren zurückholt](../screenshots/overwritten.png){ width="1440" height="900" loading="lazy" }
</div>
</div>

<div class="showcase-feature showcase-feature--flip" markdown>
<div markdown>
<span class="showcase-kicker">Spielstände finden</span>

## Wo jeder PC den Spielstand ablegt { #where-every-pc-keeps-the-save }

Das Ludusavi-Manifest für Tausende Spiele: Steam, Heroic, Lutris, Faugus und Wine-Prefixe, auch einer je Spiel.
Die Seite jedes Spiels zeigt, wo jeder PC seinen Spielstand hat und warum einer nicht auf dem Stand ist.

[Wo nach Spielständen gesucht wird](../agent.md#where-it-looks-for-saves)
</div>
<div class="showcase-shot showcase-shot--unten" markdown>
![Wo jeder PC den Spielstand eines Spiels ablegt, im eigenen Wine-Prefix, und ob er aktuell ist](../screenshots/locations.png){ width="1440" height="1553" loading="lazy" }
</div>
</div>

<div class="showcase-feature" markdown>
<div markdown>
<span class="showcase-kicker">Geräte</span>

## Ein neuer PC mit einem Befehl { #a-new-pc-in-one-command }

**Geräte → Gerät hinzufügen** zeigt einen Befehl mit Kopplungscode; führe ihn auf dem PC als normaler Benutzer aus.
Die Geräteseite zeigt, welcher PC online ist, was er spielt, und aktualisiert seinen Agenten. Ein PC, der etwa fünf
Minuten lang nichts gesendet hat, gilt als offline.

[Installation](../installation.md)
</div>
<div class="showcase-shot" markdown>
![Einen neuen PC mit einem einzeiligen Installationsbefehl koppeln](../screenshots/pairing.png){ width="1440" height="900" loading="lazy" }
</div>
</div>

<div class="showcase-center" markdown>

<span class="showcase-kicker">Spiele</span>

## Mehr als Steam { #more-than-steam }

</div>

<div class="showcase-cards" markdown>
<div markdown>
**Steam-Startoption**

`spielstand-agent launch %command%` lädt direkt vor dem Spielstart den neuesten Stand.
[Der Agent](../agent.md#the-steam-launch-option)
</div>
<div markdown>
**Switch-Emulatoren**

Eden, Citron, yuzu, Suyu, Sudachi und Ryujinx: ein Spiel je Titel über Emulatoren und Profile hinweg.
[Switch-Emulatoren](../emulators.md)
</div>
<div markdown>
**Eigene Spiele**

Was dem Manifest fehlt, fügst du in der Web-Oberfläche oder auf der Kommandozeile hinzu, oder Claude Code findet es.
[Eigene Spiele](../custom-games.md)
</div>
<div markdown>
**Umstieg von Ludusavi**

Einfache und differenzielle Backups, Ordner und ZIPs, auch aus Google Drive, werden zu Versionen.
[Umstieg von Ludusavi](../ludusavi.md)
</div>
</div>

<div class="showcase-center" markdown>

## Und warum Spielstand? { #and-why-spielstand }

<p class="showcase-claim">Ein Server mit allen Versionen in der Mitte, statt dass jeder PC für sich einen gemeinsamen Ordner abgleicht.</p>

</div>

<div class="showcase-cards showcase-cards--sechs" markdown>
<div markdown>
**Eine verlässliche Quelle**

PCs schreiben nie in einen gemeinsamen Ordner und überschreiben sich nie gegenseitig.
</div>
<div markdown>
**Nichts zu merken**

Der Agent sichert nach jeder Sitzung und bringt die anderen PCs auf den Stand.
</div>
<div markdown>
**Konflikte statt Raten**

Ohne Abgleich auf zwei PCs gespielt? Beide Stände bleiben und du wählst. [Konflikte](../how-it-works.md#conflicts)
</div>
<div markdown>
**Kopie außer Haus**

Jede Version wird zu Google Drive oder einem anderen rclone-Ziel gespiegelt. [Sicherung und Wiederherstellung](../recovery.md)
</div>
<div markdown>
**Hart getestet**

Eine eigenschaftsbasierte Simulation spielt Tausende zufällige Verläufe durch und prüft, dass nie ein Spielstand verloren geht.
</div>
<div markdown>
**Open Source**

AGPL-3.0, Deutsch und Englisch, hell und dunkel. [Entwicklung](../development.md)
</div>
</div>

<div class="showcase-hero" markdown>

## Deine Spielstände. <span class="showcase-akzent">Jeder PC.</span> { #your-saves-every-pc }

<p class="showcase-claim">Der Server ist ein Container für amd64 und arm64; probier ihn aus und füge dann unter
Geräte deine PCs hinzu:</p>

```bash
docker run -d -p 8467:8467 -v spielstand:/data tristanteu/spielstand
```

[Installieren](../installation.md){ .md-button .md-button--primary } [Quellcode auf GitHub](https://github.com/firsttris/spielstand){ .md-button }

</div>
