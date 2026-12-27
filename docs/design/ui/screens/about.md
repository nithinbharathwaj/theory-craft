# Screen: About

Route `/about`. M1-26 ships the first version (disclaimer and support link); M4-09 completes it.
It carries the legal credit and the one place the project asks for support.

## Purpose

- **User:** anyone checking who made this, what data it uses, whether it is official, and how to help.
- **Question it answers:** "What is theory-craft, is it affiliated with GGG, and what versions am I running?"
- **Leads to:** trusting the numbers (versions, parity), reporting a bug, or supporting the project.

## Hierarchy

1. What it is, plus the disclaimer (the first thing on the page, in full, never collapsed).
2. Versions and data: what the numbers are based on.
3. Credits and licences.
4. Support the project (one small link) and links out.

## Layout (all widths: one column, at most 68ch, centred)

```
About theory-craft                                         title-screen

theory-craft is a free, source-available build planner for Path of Exile 2.   body
theory-craft is a fan-made tool, not affiliated with or endorsed by           body, text.primary
Grinding Gear Games.

Version                                                    title-small
App        1.4.0 (a1b2c3d)                                 definition list, code for hashes
Data       Path of Building PoE2 0ed218c5 · tree 0_5
Game art   Class art pob-0ed218c5 · loaded  /  Not loaded (simplified graphics)
Engine     WASM · ready

Credits                                                    title-small
Grinding Gear Games ……
Path of Building Community ……
Fonts ……
Icons ……

[ Report a problem ↗ ]   [ Source code ↗ ]                 secondary buttons
Support the project ↗                                      Link, caption size, text.muted
```

There is no hero art and no logo of any kind except our own wordmark, which is already in the top bar.
The Start page and the class and ascendancy steps carry a one-line art credit of their own (see
[class-art.md](../class-art.md#credit-and-disclaimer)); About holds the full credit.

## Content and copy

**Intro**
- "theory-craft is a free, source-available build planner for Path of Exile 2."
- "theory-craft is a fan-made tool, not affiliated with or endorsed by Grinding Gear Games." This
  exact sentence also appears in the README, NOTICE and `NOTICE-ASSETS.md`.
- "Everything runs in your browser. There are no accounts, no ads and no tracking, and your builds
  never leave this device unless you export them."

**Version** (a `<dl>`)

| Term | Value |
|---|---|
| App | Semver plus a short commit hash (`code`) |
| Data | "Path of Building PoE2 {sha8} · tree {version}" |
| Game art | "Class art pob-{sha8} · loaded" (M1; "Package pob-{sha8} · loaded" once the M4-01 package also loads) / "Not loaded (simplified graphics)", with a Switch "Use game art" |
| Engine | "WASM · ready" / "· restarted {n} times this session" |

Plus a "Copy version info" icon button, which copies these lines for bug reports.

**Credits**
- **Grinding Gear Games.** "Path of Exile 2 and its game art are the property of Grinding Gear Games.
  Game art shown in theory-craft (class and ascendancy art, passive tree, gem and slot images) comes
  from the files published by Path of Building and is used in a free fan tool. theory-craft is not
  affiliated with or endorsed by Grinding Gear Games." Where the class art comes from is in
  [class-art.md](../class-art.md).
- **Path of Building Community.** "Calculations follow Path of Building Community (PoE2), MIT
  licence, and are checked against it continuously." The link goes to its repository.
- **Fonts.** "Cinzel, Source Sans 3, Cormorant Garamond and Source Code Pro, under the SIL Open Font
  Licence 1.1." Each name links to its licence (see [typography.md](../typography.md)).
- **Icons.** "Lucide, ISC licence."
- **Licence.** "theory-craft's code is licensed under the Elastic License 2.0. Game art is not
  covered by that licence."

**Support.** One link: "Support the project" with an external icon, at `caption` size in
`text.muted`. It points to the external page chosen by the maintainer. There is no amount, no
progress bar, no nag, and nothing is gated on it.

## States

| State | What shows |
|---|---|
| **Loading** | Static content renders immediately. Version rows that depend on the engine show "Checking…". |
| **Engine unavailable** | Engine: "Unavailable". Everything else is unaffected. |
| **Assets missing** | Game art: "Not loaded (simplified graphics)". The GGG credit stays, since the data and names still come from the game. |
| **Support link not configured** (build-time env var unset) | The link is not rendered anywhere (About, footer, menu). It is never shown as a broken or placeholder link. |
| **Offline** | External links show their normal state; following them is up to the browser. |
| **Error, empty, partial engine support** | Not applicable: the page is static apart from the version rows. |

## Keyboard

Standard document order: headings (`h1` "About theory-craft", then an `h2` per section), links and
buttons in reading order, and the Switch. No custom shortcuts. Shortcut `g a` reaches the page.

## Playwright screenshots

| Name | Viewport | State |
|---|---|---|
| `about` | 1440×900 | Engine ready, assets suite: "loaded" |
| `about-fallback` | 1440×900 | Fallback suite: "Not loaded" (M1 acceptance baseline) |
| `about-narrow` | 390×844 | |
| `about-no-support-link` | 1440×900 | Env var unset → no link |

**Assertions** (e2e, not visual):
- the disclaimer sentence is present verbatim on `/about`;
- exactly one "Support the project" link exists on `/about` and one in the footer or the More sheet,
  each with `rel="noopener noreferrer"`;
- no element contains "Path of Exile 2" next to the wordmark in the top bar;
- axe reports no serious or critical issues.
